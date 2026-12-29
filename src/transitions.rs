// SPDX-License-Identifier: MIT

use std::f32::consts::PI;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use bytemuck::{Pod, Zeroable};
use serde::{Deserialize, Serialize};

pub mod shapes;

pub const TRANSITION_WGSL: &str = include_str!("transitions/shader.wgsl");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TransitionGroup {
    Basic,
    Directional,
    Radial,
    Expressive,
    ClassicFx,
    Original,
}

impl TransitionGroup {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Basic => "Basic",
            Self::Directional => "Directional",
            Self::Radial => "Radial",
            Self::Expressive => "Expressive",
            Self::ClassicFx => "Effects",
            Self::Original => "Extra",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[repr(u32)]
pub enum TransitionKind {
    None = 0,
    Fade = 1,
    Left = 2,
    Right = 3,
    Top = 4,
    Bottom = 5,
    Wipe = 6,
    Wave = 7,
    Grow = 8,
    Center = 9,
    Outer = 10,
    CirclePit = 11,
    MaterialShape = 12,
    Magic = 13,
    Doom = 14,
    Peel = 15,
    Pixelate = 16,
    Stripes = 17,
    Crt = 18,
    Dissolve = 19,
    Glitch = 20,
    Ripple = 21,
    Shatter = 22,
    Blinds = 23,
    Checker = 24,
    Swirl = 25,
    Diamond = 26,
    ZoomBlur = 27,
    Kaleidoscope = 28,
    IrisBlur = 29,
}

impl TransitionKind {
    pub const ALL: &'static [TransitionKind] = &[
        Self::Fade,
        Self::Left,
        Self::Right,
        Self::Top,
        Self::Bottom,
        Self::Wipe,
        Self::Wave,
        Self::Grow,
        Self::Center,
        Self::Outer,
        Self::CirclePit,
        Self::MaterialShape,
        Self::Magic,
        Self::Doom,
        Self::Peel,
        Self::Pixelate,
        Self::Stripes,
        Self::Crt,
        Self::Dissolve,
        Self::Glitch,
        Self::Ripple,
        Self::Shatter,
        Self::Blinds,
        Self::Checker,
        Self::Swirl,
        Self::Diamond,
        Self::ZoomBlur,
        Self::Kaleidoscope,
        Self::IrisBlur,
        Self::None,
    ];

    pub const fn shader_id(self) -> u32 {
        self as u32
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Fade => "fade",
            Self::Left => "left",
            Self::Right => "right",
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Wipe => "wipe",
            Self::Wave => "wave",
            Self::Grow => "grow",
            Self::Center => "center",
            Self::Outer => "outer",
            Self::CirclePit => "circle-pit",
            Self::MaterialShape => "material-shape",
            Self::Magic => "magic",
            Self::Doom => "doom",
            Self::Peel => "peel",
            Self::Pixelate => "pixelate",
            Self::Stripes => "stripes",
            Self::Crt => "crt",
            Self::Dissolve => "dissolve",
            Self::Glitch => "glitch",
            Self::Ripple => "ripple",
            Self::Shatter => "shatter",
            Self::Blinds => "blinds",
            Self::Checker => "checker",
            Self::Swirl => "swirl",
            Self::Diamond => "diamond",
            Self::ZoomBlur => "zoom-blur",
            Self::Kaleidoscope => "kaleidoscope",
            Self::IrisBlur => "iris-blur",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Fade => "Fade",
            Self::Left => "Left",
            Self::Right => "Right",
            Self::Top => "Top",
            Self::Bottom => "Bottom",
            Self::Wipe => "Wipe",
            Self::Wave => "Wave",
            Self::Grow => "Grow",
            Self::Center => "Circle",
            Self::Outer => "Outer",
            Self::CirclePit => "Circle pit",
            Self::MaterialShape => "Material shape",
            Self::Magic => "Magic",
            Self::Doom => "Doom melt",
            Self::Peel => "Peel",
            Self::Pixelate => "Pixelate",
            Self::Stripes => "Stripes",
            Self::Crt => "CRT",
            Self::Dissolve => "Dissolve",
            Self::Glitch => "Glitch",
            Self::Ripple => "Ripple",
            Self::Shatter => "Shatter",
            Self::Blinds => "Blinds",
            Self::Checker => "Checker",
            Self::Swirl => "Swirl",
            Self::Diamond => "Diamond",
            Self::ZoomBlur => "Zoom blur",
            Self::Kaleidoscope => "Kaleidoscope",
            Self::IrisBlur => "Iris blur",
        }
    }

    pub const fn group(self) -> TransitionGroup {
        match self {
            Self::None | Self::Fade => TransitionGroup::Basic,
            Self::Left | Self::Right | Self::Top | Self::Bottom | Self::Wipe | Self::Wave => {
                TransitionGroup::Directional
            }
            Self::Grow | Self::Center | Self::Outer | Self::CirclePit => TransitionGroup::Radial,
            Self::MaterialShape | Self::Magic => TransitionGroup::Expressive,
            Self::Doom
            | Self::Peel
            | Self::Pixelate
            | Self::Stripes
            | Self::Crt
            | Self::Dissolve
            | Self::Glitch
            | Self::Ripple
            | Self::Shatter => TransitionGroup::ClassicFx,
            Self::Blinds
            | Self::Checker
            | Self::Swirl
            | Self::Diamond
            | Self::ZoomBlur
            | Self::Kaleidoscope
            | Self::IrisBlur => TransitionGroup::Original,
        }
    }

    pub const fn uses_shape_mask(self) -> bool {
        matches!(self, Self::MaterialShape)
    }

    pub fn from_name(raw: &str) -> Option<Self> {
        let key = raw.trim().to_ascii_lowercase().replace('_', "-");
        match key.as_str() {
            "none" => Some(Self::None),
            "fade" | "simple" | "transition" => Some(Self::Fade),
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "top" => Some(Self::Top),
            "bottom" => Some(Self::Bottom),
            "wipe" | "slide" => Some(Self::Wipe),
            "wave" => Some(Self::Wave),
            "grow" | "circleselect" | "circle-select" => Some(Self::Grow),
            "center" | "circle" => Some(Self::Center),
            "outer" => Some(Self::Outer),
            "circlepit" | "circle-pit" => Some(Self::CirclePit),
            "materialshape" | "material-shape" => Some(Self::MaterialShape),
            "magic" => Some(Self::Magic),
            "doom" => Some(Self::Doom),
            "peel" => Some(Self::Peel),
            "pixelate" => Some(Self::Pixelate),
            "stripes" => Some(Self::Stripes),
            "crt" => Some(Self::Crt),
            "dissolve" => Some(Self::Dissolve),
            "glitch" => Some(Self::Glitch),
            "ripple" => Some(Self::Ripple),
            "shatter" => Some(Self::Shatter),
            "blinds" => Some(Self::Blinds),
            "checker" | "checkerboard" => Some(Self::Checker),
            "swirl" => Some(Self::Swirl),
            "diamond" => Some(Self::Diamond),
            "zoom" | "zoomblur" | "zoom-blur" => Some(Self::ZoomBlur),
            "kaleidoscope" => Some(Self::Kaleidoscope),
            "iris" | "irisblur" | "iris-blur" => Some(Self::IrisBlur),
            _ => None,
        }
    }

    pub fn default_pool() -> Vec<Self> {
        Self::ALL
            .iter()
            .copied()
            .filter(|t| *t != Self::None)
            .collect()
    }
}

/// Checkbox selector semantics:
/// - 1 selected → always forces that transition
/// - 2+ selected → picks randomly from the selected set (avoiding repeat of `last`)
/// - 0 selected → falls back to `Fade`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransitionSelection {
    pub enabled: Vec<TransitionKind>,
}

impl Default for TransitionSelection {
    fn default() -> Self {
        Self {
            enabled: vec![
                TransitionKind::MaterialShape,
                TransitionKind::Magic,
                TransitionKind::Fade,
                TransitionKind::Dissolve,
                TransitionKind::Ripple,
                TransitionKind::Peel,
                TransitionKind::Pixelate,
                TransitionKind::Stripes,
                TransitionKind::Wipe,
                TransitionKind::Grow,
            ],
        }
    }
}

impl TransitionSelection {
    pub fn from_single(kind: TransitionKind) -> Self {
        Self {
            enabled: vec![kind],
        }
    }

    pub fn from_csv(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("random") || trimmed.eq_ignore_ascii_case("any") {
            return Self {
                enabled: TransitionKind::default_pool(),
            };
        }
        let mut enabled = Vec::new();
        for part in trimmed.split(',') {
            let p = part.trim();
            if p.is_empty() {
                continue;
            }
            if let Some(kind) = TransitionKind::from_name(p) {
                if !enabled.contains(&kind) {
                    enabled.push(kind);
                }
            }
        }
        if enabled.is_empty() {
            Self::default()
        } else {
            Self { enabled }
        }
    }

    pub fn from_ids<S: AsRef<str>>(ids: &[S]) -> Self {
        let mut enabled = Vec::new();
        for id in ids {
            if let Some(kind) = TransitionKind::from_name(id.as_ref()) {
                if !enabled.contains(&kind) {
                    enabled.push(kind);
                }
            }
        }
        if enabled.is_empty() {
            Self::default()
        } else {
            Self { enabled }
        }
    }

    pub fn normalized(&self) -> Vec<TransitionKind> {
        let mut out = Vec::with_capacity(self.enabled.len());
        for &kind in &self.enabled {
            if !out.contains(&kind) {
                out.push(kind);
            }
        }
        if out.is_empty() {
            out.push(TransitionKind::Fade);
        }
        out
    }

    pub fn is_forced(&self) -> Option<TransitionKind> {
        let list = self.normalized();
        (list.len() == 1).then_some(list[0])
    }

    pub fn toggle(&mut self, kind: TransitionKind) {
        if let Some(pos) = self.enabled.iter().position(|&k| k == kind) {
            if self.enabled.len() > 1 {
                self.enabled.remove(pos);
            }
        } else {
            self.enabled.push(kind);
        }
    }

    pub fn pick(&self, last: Option<TransitionKind>, seed: u64) -> TransitionKind {
        let list = self.normalized();
        if list.len() == 1 {
            return list[0];
        }
        let filtered: Vec<TransitionKind> = match last {
            Some(prev) => list.iter().copied().filter(|&k| k != prev).collect(),
            None => list.clone(),
        };
        let pool = if filtered.is_empty() { &list } else { &filtered };
        let idx = (mix_u64(seed) as usize) % pool.len();
        pool[idx]
    }

    pub fn to_id_list(&self) -> Vec<String> {
        self.normalized()
            .into_iter()
            .map(|k| k.id().to_owned())
            .collect()
    }
}

pub fn next_seed() -> u64 {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    mix_u64(nanos ^ seq.wrapping_mul(0x9E37_79B9_7F4A_7C15))
}

pub fn mix_u64(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TransitionParams {
    pub kind: TransitionKind,
    pub duration_secs: f32,
    pub angle_deg: f32,
    pub origin: [f32; 2],
    pub wave: [f32; 2],
    pub fps: u32,
    pub shape_seed: u64,
}

impl Default for TransitionParams {
    fn default() -> Self {
        Self {
            kind: TransitionKind::Fade,
            duration_secs: 1.0,
            angle_deg: 30.0,
            origin: [0.5, 0.5],
            wave: [20.0, 20.0],
            fps: 120,
            shape_seed: 0,
        }
    }
}

impl TransitionParams {
    pub fn sanitized(mut self) -> Self {
        self.duration_secs = if self.duration_secs.is_finite() {
            self.duration_secs.clamp(0.05, 10.0)
        } else {
            1.0
        };
        self.angle_deg = if self.angle_deg.is_finite() {
            self.angle_deg.rem_euclid(360.0)
        } else {
            30.0
        };
        self.origin = [
            if self.origin[0].is_finite() {
                self.origin[0].clamp(0.0, 1.0)
            } else {
                0.5
            },
            if self.origin[1].is_finite() {
                self.origin[1].clamp(0.0, 1.0)
            } else {
                0.5
            },
        ];
        self.wave = [
            if self.wave[0].is_finite() {
                self.wave[0].clamp(1.0, 120.0)
            } else {
                20.0
            },
            if self.wave[1].is_finite() {
                self.wave[1].clamp(0.0, 120.0)
            } else {
                20.0
            },
        ];
        self.fps = self.fps.clamp(15, 240);
        self
    }

    pub fn eased_progress(&self, raw_t: f32) -> f32 {
        let t = raw_t.clamp(0.0, 1.0);
        // smooth InOutCubic matching nandoroid's feel while keeping linear for none/doom
        match self.kind {
            TransitionKind::None => 1.0,
            TransitionKind::Doom | TransitionKind::Glitch | TransitionKind::Crt => t,
            _ => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    let f = -2.0 * t + 2.0;
                    1.0 - f * f * f * 0.5
                }
            }
        }
    }
}

/// GPU uniform block matching `shader.wgsl`. Every row is 16-byte aligned.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct TransitionUniforms {
    /// x: progress [0, 1], y: time_secs, z: kind shader_id (as f32), w: angle_rad
    pub core: [f32; 4],
    /// xy: aspect_ratio (w/h, 1.0), zw: origin [0, 1]
    pub geom: [f32; 4],
    /// x: wave_freq, y: wave_amp_px, z: seed_frac, w: from_solid_flag (1.0 when from is black)
    pub wave_misc: [f32; 4],
    /// xy: from cover-crop scale, zw: from cover-crop offset
    pub from_uv: [f32; 4],
    /// xy: to cover-crop scale, zw: to cover-crop offset
    pub to_uv: [f32; 4],
}

impl TransitionUniforms {
    pub fn build(
        params: &TransitionParams,
        raw_progress: f32,
        time_secs: f32,
        out_w: u32,
        out_h: u32,
        from_size: (u32, u32),
        to_size: (u32, u32),
        from_solid_black: bool,
    ) -> Self {
        let w = out_w.max(1) as f32;
        let h = out_h.max(1) as f32;
        let progress = params.eased_progress(raw_progress);
        let (fs, fo) = cover_uv_transform(from_size.0, from_size.1, out_w, out_h);
        let (ts, to) = cover_uv_transform(to_size.0, to_size.1, out_w, out_h);
        let seed_frac = ((mix_u64(params.shape_seed) & 0xFFFF) as f32) / 65535.0;
        Self {
            core: [
                progress,
                time_secs,
                params.kind.shader_id() as f32,
                params.angle_deg * PI / 180.0,
            ],
            geom: [w / h, 1.0, params.origin[0], params.origin[1]],
            wave_misc: [
                params.wave[0],
                params.wave[1],
                seed_frac,
                if from_solid_black { 1.0 } else { 0.0 },
            ],
            from_uv: [fs[0], fs[1], fo[0], fo[1]],
            to_uv: [ts[0], ts[1], to[0], to[1]],
        }
    }
}

pub fn cover_uv_transform(src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> ([f32; 2], [f32; 2]) {
    let sw = src_w.max(1) as f32;
    let sh = src_h.max(1) as f32;
    let dw = dst_w.max(1) as f32;
    let dh = dst_h.max(1) as f32;
    let src_ar = sw / sh;
    let dst_ar = dw / dh;
    if src_ar > dst_ar {
        let sx = dst_ar / src_ar;
        ([sx, 1.0], [(1.0 - sx) * 0.5, 0.0])
    } else {
        let sy = src_ar / dst_ar;
        ([1.0, sy], [0.0, (1.0 - sy) * 0.5])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniform_size_is_80_bytes() {
        assert_eq!(std::mem::size_of::<TransitionUniforms>(), 80);
    }

    #[test]
    fn single_selection_forces_that_transition() {
        let sel = TransitionSelection::from_single(TransitionKind::Doom);
        assert_eq!(sel.is_forced(), Some(TransitionKind::Doom));
        for seed in 0..32 {
            assert_eq!(sel.pick(Some(TransitionKind::Doom), seed), TransitionKind::Doom);
        }
    }

    #[test]
    fn multi_selection_picks_randomly_without_immediate_repeat() {
        let sel = TransitionSelection {
            enabled: vec![TransitionKind::Peel, TransitionKind::Ripple],
        };
        assert_eq!(sel.is_forced(), None);
        assert_eq!(sel.pick(Some(TransitionKind::Peel), 42), TransitionKind::Ripple);
        assert_eq!(sel.pick(Some(TransitionKind::Ripple), 99), TransitionKind::Peel);
    }

    #[test]
    fn aliases_parse_awww_and_nandoroid_names() {
        assert_eq!(TransitionKind::from_name("simple"), Some(TransitionKind::Fade));
        assert_eq!(TransitionKind::from_name("circleSelect"), Some(TransitionKind::Grow));
        assert_eq!(TransitionKind::from_name("circlePit"), Some(TransitionKind::CirclePit));
        assert_eq!(TransitionKind::from_name("materialshape"), Some(TransitionKind::MaterialShape));
        assert_eq!(TransitionKind::from_name("Doom"), Some(TransitionKind::Doom));
        assert_eq!(TransitionKind::from_name("Peel"), Some(TransitionKind::Peel));
        assert_eq!(TransitionKind::from_name("transition"), Some(TransitionKind::Fade));
        assert_eq!(TransitionKind::from_name("zoom"), Some(TransitionKind::ZoomBlur));
    }

    #[test]
    fn cover_uv_centers_wide_and_tall_sources() {
        let (s, o) = cover_uv_transform(3840, 1080, 1920, 1080);
        assert!((s[0] - 0.5).abs() < 1e-4);
        assert!((o[0] - 0.25).abs() < 1e-4);
        assert!((s[1] - 1.0).abs() < 1e-4);

        let (s2, o2) = cover_uv_transform(1080, 2430, 1920, 1080);
        assert!((s2[0] - 1.0).abs() < 1e-4);
        assert!((s2[1] - 0.25).abs() < 1e-4);
        assert!((o2[1] - 0.375).abs() < 1e-4);
    }

    #[test]
    fn wgsl_shader_compiles_on_vulkan() {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            ..Default::default()
        });
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
        })) else {
            return;
        };
        let (device, _queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("wgsl validate"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        }))
        .expect("request device");
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("transitions validate"),
            source: wgpu::ShaderSource::Wgsl(TRANSITION_WGSL.into()),
        });
        let uniform_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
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
            label: None,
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
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&uniform_bgl, &tex_bgl],
            push_constant_ranges: &[],
        });
        let _pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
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
        });
    }
}
