// SPDX-License-Identifier: MIT
//! Wayland wlr-layer-shell Background daemon rendering GPU transitions via wgpu/Vulkan.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::ptr::NonNull;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use calloop::EventLoop;
use calloop_wayland_source::WaylandSource;
use raw_window_handle::{
    RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle,
};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_registry,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    shell::{
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
        WaylandSurface,
    },
};
use wayland_client::{
    globals::registry_queue_init,
    protocol::{wl_output, wl_surface},
    Connection, Proxy, QueueHandle,
};

use crate::config::{
    load_cached_output_map, load_config, read_current_wallpaper, save_cached_output_map,
    write_current_wallpaper, WallpaperConfig,
};
use crate::image_io::{load_rgba_image, solid_color_image, DecodedImage};
use crate::protocol::{socket_path, IpcRequest, IpcResponse, OutputStatus};
use crate::transitions::{
    next_seed,
    shapes::{pick_material_shape, rasterize_shape_mask, solid_white_mask, SHAPE_MASK_SIZE},
    TransitionKind, TransitionParams, TransitionSelection, TransitionUniforms, TRANSITION_WGSL,
};

struct GpuTex {
    _tex: wgpu::Texture,
    view: wgpu::TextureView,
    size: (u32, u32),
}

struct GpuContext {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    uniform_bgl: wgpu::BindGroupLayout,
    tex_bgl: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    shader: wgpu::ShaderModule,
    sampler: wgpu::Sampler,
    white_mask: GpuTex,
    black_tex: GpuTex,
    pipelines: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
}

impl GpuContext {
    fn new(conn: &Connection, first_surface: &wl_surface::WlSurface) -> Result<Self, String> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            ..Default::default()
        });
        let probe_surface = unsafe {
            let target = wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: raw_display_handle(conn),
                raw_window_handle: raw_window_handle(first_surface),
            };
            instance
                .create_surface_unsafe(target)
                .map_err(|e| format!("create probe surface: {e}"))?
        };
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: Some(&probe_surface),
            force_fallback_adapter: false,
        }))
        .map_err(|e| format!("request vulkan adapter: {e}"))?;
        drop(probe_surface);

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("bwliss-wallpaper"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        }))
        .map_err(|e| format!("request device: {e}"))?;

        let uniform_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("wall uniform bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let tex_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("wall tex bgl"),
            entries: &[
                tex_entry(0),
                tex_entry(1),
                tex_entry(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("wall pipeline layout"),
            bind_group_layouts: &[&uniform_bgl, &tex_bgl],
            push_constant_ranges: &[],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bwliss-wallpaper transitions"),
            source: wgpu::ShaderSource::Wgsl(TRANSITION_WGSL.into()),
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("wall linear sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let (mw, mh, mp) = solid_white_mask();
        let white_mask = upload_rgba_tex(&device, &queue, mw, mh, &mp, "wall white mask");
        let black = solid_color_image([0, 0, 0]);
        let black_tex = upload_rgba_tex(
            &device,
            &queue,
            black.width,
            black.height,
            &black.rgba,
            "wall black",
        );

        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            uniform_bgl,
            tex_bgl,
            pipeline_layout,
            shader,
            sampler,
            white_mask,
            black_tex,
            pipelines: HashMap::new(),
        })
    }

    fn pipeline_for(&mut self, format: wgpu::TextureFormat) -> &wgpu::RenderPipeline {
        self.pipelines.entry(format).or_insert_with(|| {
            self.device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("wall transition pipeline"),
                    layout: Some(&self.pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &self.shader,
                        entry_point: Some("vs_main"),
                        buffers: &[],
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &self.shader,
                        entry_point: Some("fs_main"),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: Default::default(),
                    }),
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    multiview: None,
                    cache: None,
                })
        })
    }

    fn make_tex_bg(&self, from: &GpuTex, to: &GpuTex, mask: &GpuTex) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("wall tex bg"),
            layout: &self.tex_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&from.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&to.view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&mask.view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }

    fn max_dim(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d.min(8192)
    }
}

fn upload_rgba_tex(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    width: u32,
    height: u32,
    rgba: &[u8],
    label: &str,
) -> GpuTex {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    let view = tex.create_view(&Default::default());
    GpuTex {
        _tex: tex,
        view,
        size: (width, height),
    }
}

struct ActiveTransition {
    from_tex: Option<GpuTex>,
    from_solid_black: bool,
    mask_tex: Option<GpuTex>,
    params: TransitionParams,
    started_at: Instant,
    last_frame_at: Instant,
}

struct OutputSurface {
    name: String,
    output: wl_output::WlOutput,
    layer: LayerSurface,
    surface: Option<wgpu::Surface<'static>>,
    config: Option<wgpu::SurfaceConfiguration>,
    uniform_buf: Option<wgpu::Buffer>,
    uniform_bg: Option<wgpu::BindGroup>,
    tex_bg: Option<wgpu::BindGroup>,
    current_tex: Option<GpuTex>,
    current_path: Option<PathBuf>,
    transition: Option<ActiveTransition>,
    last_transition: Option<TransitionKind>,
    logical_w: u32,
    logical_h: u32,
    scale: i32,
    configured: bool,
    dirty: bool,
}

impl OutputSurface {
    fn phys_size(&self) -> (u32, u32) {
        let s = self.scale.max(1) as u32;
        (self.logical_w.max(1) * s, self.logical_h.max(1) * s)
    }

    fn ensure_surface(&mut self, gpu: &mut GpuContext, conn: &Connection) -> Result<(), String> {
        if self.surface.is_none() {
            let surf = unsafe {
                let target = wgpu::SurfaceTargetUnsafe::RawHandle {
                    raw_display_handle: raw_display_handle(conn),
                    raw_window_handle: raw_window_handle(self.layer.wl_surface()),
                };
                gpu.instance
                    .create_surface_unsafe(target)
                    .map_err(|e| format!("create output surface {}: {e}", self.name))?
            };
            let caps = surf.get_capabilities(&gpu.adapter);
            let format = caps
                .formats
                .iter()
                .copied()
                .find(|f| f.is_srgb())
                .unwrap_or(caps.formats[0]);
            let alpha_mode = caps
                .alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Opaque);
            let (pw, ph) = self.phys_size();
            let config = wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format,
                width: pw,
                height: ph,
                present_mode: wgpu::PresentMode::Fifo,
                alpha_mode,
                view_formats: vec![],
                desired_maximum_frame_latency: 2,
            };
            surf.configure(&gpu.device, &config);
            let uniform_buf = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("wall uniform buf"),
                size: std::mem::size_of::<TransitionUniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let uniform_bg = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("wall uniform bg"),
                layout: &gpu.uniform_bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buf.as_entire_binding(),
                }],
            });
            self.surface = Some(surf);
            self.config = Some(config);
            self.uniform_buf = Some(uniform_buf);
            self.uniform_bg = Some(uniform_bg);
            self.dirty = true;
            return Ok(());
        }
        let (pw, ph) = self.phys_size();
        if let (Some(surf), Some(cfg)) = (self.surface.as_ref(), self.config.as_mut()) {
            if cfg.width != pw || cfg.height != ph {
                cfg.width = pw;
                cfg.height = ph;
                surf.configure(&gpu.device, cfg);
                self.dirty = true;
            }
        }
        Ok(())
    }

    fn rebuild_tex_bg(&mut self, gpu: &GpuContext) {
        let to = self.current_tex.as_ref().unwrap_or(&gpu.black_tex);
        let (from, mask) = match self.transition.as_ref() {
            Some(tr) => (
                tr.from_tex.as_ref().unwrap_or(&gpu.black_tex),
                tr.mask_tex.as_ref().unwrap_or(&gpu.white_mask),
            ),
            None => (to, &gpu.white_mask),
        };
        self.tex_bg = Some(gpu.make_tex_bg(from, to, mask));
    }

    fn render(&mut self, gpu: &mut GpuContext, now: Instant) -> bool {
        if !self.configured || self.surface.is_none() || self.config.is_none() {
            return false;
        }
        let (pw, ph) = (
            self.config.as_ref().unwrap().width,
            self.config.as_ref().unwrap().height,
        );
        let format = self.config.as_ref().unwrap().format;

        let mut animating = false;
        let mut finished = false;
        let uniforms = if let Some(tr) = self.transition.as_mut() {
            let elapsed = now.duration_since(tr.started_at).as_secs_f32();
            let raw_t = (elapsed / tr.params.duration_secs.max(0.05)).clamp(0.0, 1.0);
            let from_size = if tr.from_solid_black {
                (1, 1)
            } else {
                tr.from_tex.as_ref().map_or((1, 1), |t| t.size)
            };
            let to_size = self.current_tex.as_ref().map_or((1, 1), |t| t.size);
            let u = TransitionUniforms::build(
                &tr.params,
                raw_t,
                elapsed,
                pw,
                ph,
                from_size,
                to_size,
                tr.from_solid_black,
            );
            tr.last_frame_at = now;
            if raw_t >= 1.0 {
                finished = true;
            } else {
                animating = true;
            }
            u
        } else {
            let to_size = self.current_tex.as_ref().map_or((1, 1), |t| t.size);
            let p = TransitionParams {
                kind: TransitionKind::Fade,
                ..Default::default()
            };
            TransitionUniforms::build(
                &p,
                1.0,
                0.0,
                pw,
                ph,
                to_size,
                to_size,
                self.current_tex.is_none(),
            )
        };

        if self.tex_bg.is_none() {
            self.rebuild_tex_bg(gpu);
        }
        let Some(ubuf) = self.uniform_buf.as_ref() else {
            return false;
        };
        gpu.queue.write_buffer(ubuf, 0, bytemuck::bytes_of(&uniforms));

        let surf = self.surface.as_ref().unwrap();
        let frame = match surf.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                surf.configure(&gpu.device, self.config.as_ref().unwrap());
                match surf.get_current_texture() {
                    Ok(f) => f,
                    Err(_) => return animating,
                }
            }
            Err(_) => return animating,
        };
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("wall frame encoder"),
            });
        {
            let pipeline = gpu.pipeline_for(format);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("wall pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, self.uniform_bg.as_ref().unwrap(), &[]);
            pass.set_bind_group(1, self.tex_bg.as_ref().unwrap(), &[]);
            pass.draw(0..6, 0..1);
        }
        gpu.queue.submit(Some(encoder.finish()));
        frame.present();
        self.dirty = false;

        if finished {
            self.transition = None;
            self.rebuild_tex_bg(gpu);
        }
        animating
    }
}

struct PendingIpc {
    req: IpcRequest,
    reply: mpsc::Sender<IpcResponse>,
}

struct Daemon {
    conn: Connection,
    registry: RegistryState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    output_state: OutputState,
    gpu: Option<GpuContext>,
    outputs: Vec<OutputSurface>,
    cfg: WallpaperConfig,
    saved_map: BTreeMap<String, PathBuf>,
    ipc_rx: mpsc::Receiver<PendingIpc>,
    should_exit: bool,
    initial_restore: Option<PathBuf>,
}

impl Daemon {
    fn sync_outputs(&mut self, qh: &QueueHandle<Self>) {
        let live: Vec<_> = self.output_state.outputs().collect();
        self.outputs
            .retain(|entry| live.iter().any(|o| o.id() == entry.output.id()));
        for out in live {
            if self.outputs.iter().any(|e| e.output.id() == out.id()) {
                continue;
            }
            let info = self.output_state.info(&out);
            let name = info
                .as_ref()
                .and_then(|i| i.name.clone())
                .unwrap_or_else(|| format!("out-{}", out.id().protocol_id()));
            let scale = info.as_ref().map_or(1, |i| i.scale_factor.max(1));
            let wl_surf = self.compositor.create_surface(qh);
            let layer = self.layer_shell.create_layer_surface(
                qh,
                wl_surf,
                Layer::Background,
                Some("bwliss-wallpaper"),
                Some(&out),
            );
            layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            layer.set_size(0, 0);
            layer.commit();
            self.outputs.push(OutputSurface {
                name,
                output: out,
                layer,
                surface: None,
                config: None,
                uniform_buf: None,
                uniform_bg: None,
                tex_bg: None,
                current_tex: None,
                current_path: None,
                transition: None,
                last_transition: None,
                logical_w: 1920,
                logical_h: 1080,
                scale,
                configured: false,
                dirty: true,
            });
        }
    }

    fn ensure_gpu(&mut self) -> Result<(), String> {
        if self.gpu.is_some() {
            return Ok(());
        }
        let Some(first) = self.outputs.first() else {
            return Ok(());
        };
        let gpu = GpuContext::new(&self.conn, first.layer.wl_surface())?;
        self.gpu = Some(gpu);
        Ok(())
    }

    fn apply_initial_restore(&mut self) {
        if self.gpu.is_none() {
            return;
        }
        let fallback = self
            .initial_restore
            .clone()
            .or_else(read_current_wallpaper);
        let mut to_restore: Vec<(usize, PathBuf)> = Vec::new();
        for (idx, out) in self.outputs.iter().enumerate() {
            if out.current_path.is_some() || !out.configured {
                continue;
            }
            if let Some(p) = self
                .saved_map
                .get(&out.name)
                .cloned()
                .or_else(|| fallback.clone())
            {
                if p.is_file() {
                    to_restore.push((idx, p));
                }
            }
        }
        for (idx, path) in to_restore {
            let max_dim = self.gpu.as_ref().map_or(4096, GpuContext::max_dim);
            if let Ok(decoded) = load_rgba_image(&path, max_dim) {
                let params = TransitionParams {
                    kind: TransitionKind::None,
                    ..Default::default()
                };
                self.apply_image_to_output(idx, path, &decoded, params, true);
            }
        }
    }

    fn apply_image_to_output(
        &mut self,
        idx: usize,
        path: PathBuf,
        decoded: &DecodedImage,
        params: TransitionParams,
        from_black: bool,
    ) {
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        let next_tex = upload_rgba_tex(
            &gpu.device,
            &gpu.queue,
            decoded.width,
            decoded.height,
            &decoded.rgba,
            "wall image",
        );
        let mask_tex = if params.kind.uses_shape_mask() {
            let shape = pick_material_shape(params.shape_seed);
            let (mw, mh, mp) = rasterize_shape_mask(shape, SHAPE_MASK_SIZE);
            Some(upload_rgba_tex(
                &gpu.device,
                &gpu.queue,
                mw,
                mh,
                &mp,
                "wall shape mask",
            ))
        } else {
            None
        };
        let out = &mut self.outputs[idx];
        let old_tex = out.current_tex.replace(next_tex);
        out.current_path = Some(path.clone());
        out.last_transition = Some(params.kind);
        if params.kind == TransitionKind::None {
            out.transition = None;
        } else {
            let now = Instant::now();
            out.transition = Some(ActiveTransition {
                from_solid_black: from_black || old_tex.is_none(),
                from_tex: if from_black { None } else { old_tex },
                mask_tex,
                params,
                started_at: now,
                last_frame_at: now,
            });
        }
        out.rebuild_tex_bg(gpu);
        out.dirty = true;
        self.saved_map.insert(out.name.clone(), path);
    }

    fn handle_ipc(&mut self) {
        while let Ok(msg) = self.ipc_rx.try_recv() {
            let resp = match msg.req {
                IpcRequest::Query => {
                    let outputs = self
                        .outputs
                        .iter()
                        .map(|o| {
                            let (w, h) = o.phys_size();
                            OutputStatus {
                                name: o.name.clone(),
                                width: w,
                                height: h,
                                scale: o.scale,
                                image: o.current_path.clone(),
                                transitioning: o.transition.is_some(),
                                last_transition: o.last_transition.map(|t| t.id().to_owned()),
                            }
                        })
                        .collect();
                    IpcResponse::Status { outputs }
                }
                IpcRequest::Stop => {
                    self.should_exit = true;
                    IpcResponse::Ok {
                        message: Some("stopping".to_owned()),
                        transition: None,
                    }
                }
                IpcRequest::Clear { outputs, color } => {
                    let img = solid_color_image(color);
                    let mut count = 0usize;
                    if let Some(gpu) = self.gpu.as_mut() {
                        for out in &mut self.outputs {
                            if !outputs.is_empty() && !outputs.iter().any(|n| n == &out.name) {
                                continue;
                            }
                            let tex = upload_rgba_tex(
                                &gpu.device,
                                &gpu.queue,
                                img.width,
                                img.height,
                                &img.rgba,
                                "wall clear",
                            );
                            out.current_tex = Some(tex);
                            out.current_path = None;
                            out.transition = None;
                            out.rebuild_tex_bg(gpu);
                            out.dirty = true;
                            count += 1;
                        }
                    }
                    IpcResponse::Ok {
                        message: Some(format!("cleared {count} output(s)")),
                        transition: None,
                    }
                }
                IpcRequest::SetImage {
                    path,
                    outputs,
                    transitions,
                    duration_secs,
                    angle_deg,
                    origin,
                    wave,
                    fps,
                    from_black,
                } => {
                    if let Err(err) = self.ensure_gpu() {
                        IpcResponse::Err { error: err }
                    } else {
                        let max_dim = self.gpu.as_ref().map_or(4096, GpuContext::max_dim);
                        match load_rgba_image(&path, max_dim) {
                            Err(err) => IpcResponse::Err { error: err },
                            Ok(decoded) => {
                                let selection = if transitions.is_empty() {
                                    self.cfg.selection()
                                } else {
                                    TransitionSelection::from_ids(&transitions)
                                };
                                let last = self.outputs.first().and_then(|o| o.last_transition);
                                let seed = next_seed();
                                let kind = selection.pick(last, seed);
                                let params = TransitionParams {
                                    kind,
                                    duration_secs: duration_secs
                                        .unwrap_or(self.cfg.duration_secs),
                                    angle_deg: angle_deg.unwrap_or(self.cfg.angle_deg),
                                    origin: origin.unwrap_or(self.cfg.origin),
                                    wave: wave.unwrap_or(self.cfg.wave),
                                    fps: fps.unwrap_or(self.cfg.fps),
                                    shape_seed: seed,
                                }
                                .sanitized();

                                let indices: Vec<usize> = self
                                    .outputs
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, o)| {
                                        outputs.is_empty()
                                            || outputs.iter().any(|n| n == &o.name)
                                    })
                                    .map(|(i, _)| i)
                                    .collect();
                                for idx in indices {
                                    self.apply_image_to_output(
                                        idx,
                                        path.clone(),
                                        &decoded,
                                        params.clone(),
                                        from_black,
                                    );
                                }
                                let _ = write_current_wallpaper(&path);
                                let _ = save_cached_output_map(&self.saved_map);
                                IpcResponse::Ok {
                                    message: None,
                                    transition: Some(kind.id().to_owned()),
                                }
                            }
                        }
                    }
                }
            };
            let _ = msg.reply.send(resp);
        }
    }

    fn render_all(&mut self) -> Option<Duration> {
        if self.gpu.is_none() {
            if self.outputs.iter().any(|o| o.configured) {
                if let Err(err) = self.ensure_gpu() {
                    atomical::log_error!("bwliss-wallpaper: gpu init failed: {err}");
                    return None;
                }
                self.apply_initial_restore();
            } else {
                return None;
            }
        }
        let now = Instant::now();
        let mut next_delay: Option<Duration> = None;
        let gpu = self.gpu.as_mut().unwrap();
        for out in &mut self.outputs {
            if !out.configured {
                continue;
            }
            if let Err(err) = out.ensure_surface(gpu, &self.conn) {
                atomical::log_error!("bwliss-wallpaper: {err}");
                continue;
            }
            if let Some(tr) = out.transition.as_ref() {
                let min_step = Duration::from_secs_f32(1.0 / tr.params.fps.max(15) as f32);
                let elapsed_frame = now.duration_since(tr.last_frame_at);
                if !out.dirty && elapsed_frame < min_step {
                    let wait = min_step - elapsed_frame;
                    next_delay = Some(next_delay.map_or(wait, |d| d.min(wait)));
                    continue;
                }
            } else if !out.dirty {
                continue;
            }
            if out.render(gpu, now) {
                let fps = out
                    .transition
                    .as_ref()
                    .map_or(60, |t| t.params.fps.max(15));
                let wait = Duration::from_secs_f32(1.0 / fps as f32);
                next_delay = Some(next_delay.map_or(wait, |d| d.min(wait)));
            }
        }
        next_delay
    }
}

impl CompositorHandler for Daemon {
    fn scale_factor_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        new_factor: i32,
    ) {
        if let Some(out) = self
            .outputs
            .iter_mut()
            .find(|o| o.layer.wl_surface().id() == surface.id())
        {
            out.scale = new_factor.max(1);
            out.dirty = true;
        }
    }

    fn transform_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _new_transform: wl_output::Transform,
    ) {
    }

    fn frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _time: u32,
    ) {
    }

    fn surface_enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for Daemon {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
        self.sync_outputs(qh);
    }

    fn update_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        if let Some(info) = self.output_state.info(&output) {
            if let Some(out) = self.outputs.iter_mut().find(|o| o.output.id() == output.id()) {
                if let Some(name) = info.name {
                    out.name = name;
                }
                out.scale = info.scale_factor.max(1);
                out.dirty = true;
            }
        }
    }

    fn output_destroyed(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
        self.sync_outputs(qh);
    }
}

impl LayerShellHandler for Daemon {
    fn closed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        layer: &LayerSurface,
    ) {
        self.outputs
            .retain(|o| o.layer.wl_surface().id() != layer.wl_surface().id());
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        if let Some(out) = self
            .outputs
            .iter_mut()
            .find(|o| o.layer.wl_surface().id() == layer.wl_surface().id())
        {
            if configure.new_size.0 > 0 {
                out.logical_w = configure.new_size.0;
            }
            if configure.new_size.1 > 0 {
                out.logical_h = configure.new_size.1;
            }
            out.configured = true;
            out.dirty = true;
        }
    }
}

impl ProvidesRegistryState for Daemon {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState];
}

smithay_client_toolkit::delegate_dispatch2!(Daemon);
delegate_registry!(Daemon);

fn raw_display_handle(conn: &Connection) -> RawDisplayHandle {
    RawDisplayHandle::Wayland(WaylandDisplayHandle::new(
        NonNull::new(conn.backend().display_ptr().cast()).expect("non-null wl_display"),
    ))
}

fn raw_window_handle(surface: &wl_surface::WlSurface) -> RawWindowHandle {
    RawWindowHandle::Wayland(WaylandWindowHandle::new(
        NonNull::new(surface.id().as_ptr().cast()).expect("non-null wl_surface"),
    ))
}

fn spawn_ipc_listener(tx: mpsc::Sender<PendingIpc>) -> Result<PathBuf, String> {
    let sock = socket_path();
    if let Some(parent) = sock.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if sock.exists() {
        if UnixStream::connect(&sock).is_ok() {
            return Err(format!(
                "bwliss-wallpaper daemon already running at {}",
                sock.display()
            ));
        }
        let _ = std::fs::remove_file(&sock);
    }
    let listener = UnixListener::bind(&sock).map_err(|e| format!("bind {}: {e}", sock.display()))?;
    let sock_for_thread = sock.clone();
    std::thread::Builder::new()
        .name("bwliss-wall-ipc".into())
        .spawn(move || {
            for incoming in listener.incoming() {
                let Ok(mut stream) = incoming else {
                    continue;
                };
                let mut line = String::new();
                let read_ok = BufReader::new(&stream).read_line(&mut line).is_ok();
                if !read_ok || line.trim().is_empty() {
                    continue;
                }
                let resp = match serde_json::from_str::<IpcRequest>(&line) {
                    Ok(req) => {
                        let (rtx, rrx) = mpsc::channel();
                        if tx.send(PendingIpc { req, reply: rtx }).is_err() {
                            break;
                        }
                        rrx.recv_timeout(Duration::from_secs(10)).unwrap_or_else(|_| {
                            IpcResponse::Err {
                                error: "daemon timed out".to_owned(),
                            }
                        })
                    }
                    Err(e) => IpcResponse::Err {
                        error: format!("invalid request: {e}"),
                    },
                };
                if let Ok(json) = serde_json::to_string(&resp) {
                    let _ = stream.write_all(json.as_bytes());
                    let _ = stream.write_all(b"\n");
                    let _ = stream.flush();
                }
            }
            let _ = std::fs::remove_file(&sock_for_thread);
        })
        .map_err(|e| format!("spawn ipc thread: {e}"))?;
    Ok(sock)
}

pub fn run_daemon(initial_restore: Option<PathBuf>) -> Result<(), String> {
    let (ipc_tx, ipc_rx) = mpsc::channel();
    let sock = spawn_ipc_listener(ipc_tx)?;

    let conn = Connection::connect_to_env().map_err(|e| format!("wayland connect: {e}"))?;
    let (globals, event_queue) =
        registry_queue_init(&conn).map_err(|e| format!("registry init: {e}"))?;
    let qh = event_queue.handle();

    let mut daemon = Daemon {
        conn: conn.clone(),
        registry: RegistryState::new(&globals),
        compositor: CompositorState::bind(&globals, &qh)
            .map_err(|e| format!("bind wl_compositor: {e}"))?,
        layer_shell: LayerShell::bind(&globals, &qh)
            .map_err(|e| format!("bind zwlr_layer_shell_v1: {e}"))?,
        output_state: OutputState::new(&globals, &qh),
        gpu: None,
        outputs: Vec::new(),
        cfg: load_config(),
        saved_map: load_cached_output_map(),
        ipc_rx,
        should_exit: false,
        initial_restore,
    };

    let mut event_loop: EventLoop<Daemon> =
        EventLoop::try_new().map_err(|e| format!("event loop: {e}"))?;
    WaylandSource::new(conn.clone(), event_queue)
        .insert(event_loop.handle())
        .map_err(|e| format!("insert wayland source: {e}"))?;

    daemon.sync_outputs(&qh);
    let _ = conn.flush();

    atomical::log_prod!("bwliss-wallpaper: daemon listening on {}", sock.display());

    while !daemon.should_exit {
        daemon.handle_ipc();
        let wait = daemon.render_all();
        let _ = conn.flush();
        let timeout = match wait {
            Some(d) => d.min(Duration::from_millis(16)),
            None => Duration::from_millis(50),
        };
        event_loop
            .dispatch(Some(timeout), &mut daemon)
            .map_err(|e| format!("event loop dispatch: {e}"))?;
    }

    let _ = std::fs::remove_file(&sock);
    Ok(())
}
