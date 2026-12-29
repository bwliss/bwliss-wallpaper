// SPDX-License-Identifier: MIT
// Unified WGSL shader for bwliss-wallpaper transitions (awww + nandoroid + extra).

struct Uniforms {
    core: vec4<f32>,      // x: progress, y: time, z: kind_id, w: angle_rad
    geom: vec4<f32>,      // xy: aspect (w/h, 1.0), zw: origin [0..1]
    wave_misc: vec4<f32>, // x: wave_freq, y: wave_amp, z: seed_frac, w: from_solid_black
    from_uv: vec4<f32>,   // xy: scale, zw: offset
    to_uv: vec4<f32>,     // xy: scale, zw: offset
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(1) @binding(0) var t_from: texture_2d<f32>;
@group(1) @binding(1) var t_to: texture_2d<f32>;
@group(1) @binding(2) var t_mask: texture_2d<f32>;
@group(1) @binding(3) var s_lin: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    var positions = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0, -1.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 1.0, -1.0),
        vec2<f32>( 1.0,  1.0),
    );
    let p = positions[idx];
    var out: VsOut;
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

fn sample_from(uv: vec2<f32>) -> vec4<f32> {
    if (u.wave_misc.w > 0.5) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let cuv = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)) * u.from_uv.xy + u.from_uv.zw;
    return textureSampleLevel(t_from, s_lin, cuv, 0.0);
}

fn sample_to(uv: vec2<f32>) -> vec4<f32> {
    let cuv = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)) * u.to_uv.xy + u.to_uv.zw;
    return textureSampleLevel(t_to, s_lin, cuv, 0.0);
}

fn rand21(co: vec2<f32>) -> f32 {
    return fract(sin(dot(co, vec2<f32>(12.9898, 78.233))) * 43758.5453);
}

fn hash22(p_in: vec2<f32>) -> vec2<f32> {
    let p = vec2<f32>(
        dot(p_in, vec2<f32>(127.1, 311.7)),
        dot(p_in, vec2<f32>(269.5, 183.3)),
    );
    return fract(sin(p) * 43758.5453);
}

fn vnoise(uv: vec2<f32>) -> f32 {
    let i = floor(uv);
    let f = fract(uv);
    let a = rand21(i);
    let b = rand21(i + vec2<f32>(1.0, 0.0));
    let c = rand21(i + vec2<f32>(0.0, 1.0));
    let d = rand21(i + vec2<f32>(1.0, 1.0));
    let s = f * f * (vec2<f32>(3.0) - 2.0 * f);
    return mix(a, b, s.x) + (c - a) * s.y * (1.0 - s.x) + (d - b) * s.x * s.y;
}

fn doom_column_offset(x: f32) -> f32 {
    let col = floor(x * 320.0);
    // smooth correlated pseudo-random offsets resembling the classic Doom melt table
    let low = vnoise(vec2<f32>(col * 0.06 + u.wave_misc.z * 31.0, 1.3));
    let fine = vnoise(vec2<f32>(col * 0.24 + u.wave_misc.z * 17.0, 5.7));
    return (low * 0.72 + fine * 0.28) * 0.52;
}

fn angled_proj(uv: vec2<f32>, angle_rad: f32) -> f32 {
    let dir = vec2<f32>(cos(angle_rad), sin(angle_rad));
    let p = dot(uv - vec2<f32>(0.5), dir);
    let span = abs(dir.x) + abs(dir.y);
    return clamp(p / max(span, 0.001) + 0.5, 0.0, 1.0);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let p = clamp(u.core.x, 0.0, 1.0);
    let time = u.core.y;
    let kind = u32(round(u.core.z));
    let angle = u.core.w;
    let aspect = u.geom.xy;
    let origin = u.geom.zw;
    let wave_freq = u.wave_misc.x;
    let wave_amp = u.wave_misc.y;

    if (kind == 0u || p >= 1.0) {
        return sample_to(uv);
    }
    if (p <= 0.0) {
        return sample_from(uv);
    }

    let col_from = sample_from(uv);
    let col_to = sample_to(uv);

    switch kind {
        // 1: fade (simple crossfade)
        case 1u: {
            return mix(col_from, col_to, p);
        }

        // 2: left (wipe left -> right)
        case 2u: {
            let edge = 0.012;
            let m = 1.0 - smoothstep(p * (1.0 + edge * 2.0) - edge * 2.0, p * (1.0 + edge * 2.0), uv.x);
            return mix(col_from, col_to, m);
        }

        // 3: right (wipe right -> left)
        case 3u: {
            let edge = 0.012;
            let m = smoothstep(1.0 - p * (1.0 + edge * 2.0), 1.0 - p * (1.0 + edge * 2.0) + edge * 2.0, uv.x);
            return mix(col_from, col_to, m);
        }

        // 4: top (wipe top -> bottom)
        case 4u: {
            let edge = 0.012;
            let m = 1.0 - smoothstep(p * (1.0 + edge * 2.0) - edge * 2.0, p * (1.0 + edge * 2.0), uv.y);
            return mix(col_from, col_to, m);
        }

        // 5: bottom (wipe bottom -> top)
        case 5u: {
            let edge = 0.012;
            let m = smoothstep(1.0 - p * (1.0 + edge * 2.0), 1.0 - p * (1.0 + edge * 2.0) + edge * 2.0, uv.y);
            return mix(col_from, col_to, m);
        }

        // 6: wipe (angled directional wipe)
        case 6u: {
            let proj = angled_proj(uv, angle);
            let edge = 0.018;
            let t = p * (1.0 + edge * 2.0) - edge;
            let m = 1.0 - smoothstep(t - edge, t + edge, proj);
            return mix(col_from, col_to, m);
        }

        // 7: wave (awww sinusoidal wave wipe)
        case 7u: {
            let dir = vec2<f32>(cos(angle), sin(angle));
            let perp = vec2<f32>(-dir.y, dir.x);
            let along = dot(uv - vec2<f32>(0.5), dir) / max(abs(dir.x) + abs(dir.y), 0.001) + 0.5;
            let across = dot(uv - vec2<f32>(0.5), perp);
            let amp = (wave_amp / 1000.0) * sin(p * 3.14159265);
            let offset = sin(across * wave_freq * 1.4 + time * 2.0) * amp;
            let edge = 0.014;
            let t = p * (1.0 + 0.14) - 0.07;
            let m = 1.0 - smoothstep(t - edge, t + edge, along + offset);
            return mix(col_from, col_to, m);
        }

        // 8: grow (circleSelect from origin, aspect-corrected)
        case 8u: {
            let dist = length((uv - origin) * aspect);
            let max_vec = max(origin, vec2<f32>(1.0) - origin) * aspect;
            let max_d = length(max_vec);
            let thr = p * max_d;
            let m = 1.0 - smoothstep(thr - 0.004, thr + 0.004, dist);
            return mix(col_from, col_to, m);
        }

        // 9: center (circle from screen center, aspect-corrected)
        case 9u: {
            let center = vec2<f32>(0.5, 0.5);
            let dist = length((uv - center) * aspect);
            let max_d = length(center * aspect);
            let thr = p * max_d;
            let m = 1.0 - smoothstep(thr - 0.004, thr + 0.004, dist);
            return mix(col_from, col_to, m);
        }

        // 10: outer (closing inward from edges toward center)
        case 10u: {
            let center = vec2<f32>(0.5, 0.5);
            let dist = length((uv - center) * aspect);
            let max_d = length(center * aspect);
            let thr = (1.0 - p) * max_d;
            let m = smoothstep(thr - 0.004, thr + 0.004, dist);
            return mix(col_from, col_to, m);
        }

        // 11: circle-pit (nandoroid elliptical raw-UV expanding iris)
        case 11u: {
            let dist = length(uv - vec2<f32>(0.5, 0.5));
            let thr = p * 0.72;
            let m = 1.0 - smoothstep(thr - 0.004, thr + 0.004, dist);
            return mix(col_from, col_to, m);
        }

        // 12: material-shape (nandoroid expanding M3 Expressive shape mask)
        case 12u: {
            let max_dim = length(aspect);
            let scale = max(p * 4.2, 0.0005);
            let local = (uv - vec2<f32>(0.5, 0.5)) * aspect / (max_dim * scale) + vec2<f32>(0.5, 0.5);
            var m = 0.0;
            if (local.x >= 0.0 && local.x <= 1.0 && local.y >= 0.0 && local.y <= 1.0) {
                m = textureSampleLevel(t_mask, s_lin, local, 0.0).a;
            }
            return mix(col_from, col_to, m);
        }

        // 13: magic (nandoroid radial reveal with sparkling noise edge)
        case 13u: {
            let dist = length((uv - origin) * aspect);
            let max_vec = max(origin, vec2<f32>(1.0) - origin) * aspect;
            let max_d = length(max_vec);
            let thr = p * (max_d + 0.14) - 0.04;
            let edge_noise = smoothstep(0.0, 1.0, rand21(uv * 150.0 + u.wave_misc.z * 7.0)) * 0.12;
            let blend = smoothstep(thr - 0.05, thr + edge_noise, dist);
            return mix(col_to, col_from, blend);
        }

        // 14: doom (nandoroid classic vertical column melt)
        case 14u: {
            let col_delay = doom_column_offset(uv.x);
            let accel = 1.0 + smoothstep(0.45, 1.0, p) * 0.65;
            let push = max(0.0, (p * 1.55 - col_delay) * accel);
            let uv_old = vec2<f32>(uv.x, uv.y - push);
            if (uv_old.y >= 0.0 && uv_old.y <= 1.0) {
                return sample_from(uv_old);
            }
            return col_to;
        }

        // 15: peel (nandoroid diagonal peel revealing new wallpaper underneath)
        case 15u: {
            let diag = (uv.x + uv.y) * 0.5;
            let edge = 0.008;
            if (diag < p) {
                let shadow = smoothstep(p, p - 0.06, diag) * 0.18 * (1.0 - p);
                return vec4<f32>(col_to.rgb * (1.0 - shadow), col_to.a);
            }
            let peel_uv = uv - vec2<f32>(p * 0.2);
            let edge_hi = (1.0 - smoothstep(p, p + edge * 3.0, diag)) * 0.12;
            let old_c = sample_from(peel_uv);
            return vec4<f32>(clamp(old_c.rgb + vec3<f32>(edge_hi), vec3<f32>(0.0), vec3<f32>(1.0)), old_c.a);
        }

        // 16: pixelate (nandoroid mosaic peak around midpoint)
        case 16u: {
            let intensity = 1.0 - abs(2.0 * p - 1.0);
            var suv = uv;
            if (intensity > 0.001) {
                let block = 0.05 * intensity;
                suv = floor(uv / vec2<f32>(block)) * block + vec2<f32>(block * 0.5);
            }
            let c1 = sample_from(suv);
            let c2 = sample_to(suv);
            let blend = smoothstep(0.4, 0.6, p);
            return mix(c1, c2, blend);
        }

        // 17: stripes (nandoroid 12 alternating angled bands with shadow & vignette)
        case 17u: {
            let stripes = 12.0;
            let a = 0.5235988; // 30 deg
            let edge_s = 0.02;
            let ca = cos(a);
            let sa = sin(a);
            let s_coord = uv.x * ca + uv.y * sa;
            let p_coord = -uv.x * sa + uv.y * ca;
            let min_p = min(min(0.0, -sa), min(ca, ca - sa));
            let max_p = max(max(0.0, -sa), max(ca, ca - sa));
            let s_pos = s_coord * stripes;
            let s_idx = i32(floor(s_pos));
            let is_odd = (abs(s_idx) % 2) != 0;
            let norm_pos = clamp(s_pos / stripes, 0.0, 1.0);
            let max_delay = 0.1;
            let delay = norm_pos * max_delay;
            let sp = clamp((p - delay) / (1.0 - max_delay), 0.0, 1.0);
            let range = max_p - min_p;
            var edge_pos: f32;
            var mask: f32;
            if (is_odd) {
                edge_pos = (max_p + edge_s) - sp * (range + edge_s * 2.0);
                mask = smoothstep(edge_pos - edge_s, edge_pos + edge_s, p_coord);
            } else {
                edge_pos = (min_p - edge_s) + sp * (range + edge_s * 2.0);
                mask = 1.0 - smoothstep(edge_pos - edge_s, edge_pos + edge_s, p_coord);
            }
            var res = mix(col_from, col_to, mask);
            let edge_dist = abs(p_coord - edge_pos);
            let mid_env = 1.0 - abs(sp - 0.5) * 2.0;
            let shadow = (1.0 - smoothstep(0.0, edge_s * 2.5, edge_dist)) * 0.2 * mid_env;
            let vig = 1.0 - p * 0.1 * mid_env;
            res = vec4<f32>(res.rgb * (1.0 - shadow) * vig, 1.0);
            return res;
        }

        // 18: crt (nandoroid phosphor scanline collapse -> glow -> expand)
        case 18u: {
            var rgb = vec3<f32>(0.0);
            let half1 = clamp(p * 2.0, 0.0, 1.0);
            let half2 = clamp(p * 2.0 - 1.0, 0.0, 1.0);
            let dy = abs(uv.y - 0.5);
            if (p < 0.5) {
                let band = mix(0.5, 0.004, half1);
                if (dy < band) {
                    let sy = 0.5 + (uv.y - 0.5) / max(band / 0.5, 0.001);
                    rgb = sample_from(vec2<f32>(uv.x, sy)).rgb;
                    let glow = smoothstep(band, band * 0.7, dy);
                    rgb += vec3<f32>(0.8, 0.9, 1.0) * glow * half1;
                }
            } else {
                let band = mix(0.004, 0.5, half2);
                if (dy < band) {
                    let sy = 0.5 + (uv.y - 0.5) / max(band / 0.5, 0.001);
                    rgb = sample_to(vec2<f32>(uv.x, sy)).rgb;
                    let glow = smoothstep(band, band * 0.7, dy);
                    rgb += vec3<f32>(0.8, 0.9, 1.0) * glow * (1.0 - half2);
                }
            }
            return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
        }

        // 19: dissolve (nandoroid fractal noise burn with golden edge glow)
        case 19u: {
            let n = vnoise(uv * 6.0 + u.wave_misc.z * 9.0) * 0.7
                  + vnoise(uv * 15.0 + u.wave_misc.z * 19.0) * 0.3;
            let rev = step(n, p);
            let edge_glow = 1.0 - smoothstep(0.0, 0.05, abs(n - p));
            var res = mix(col_from, col_to, rev);
            let env = sin(p * 3.14159265);
            res = vec4<f32>(clamp(res.rgb + vec3<f32>(1.0, 0.82, 0.45) * edge_glow * 1.15 * env, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
            return res;
        }

        // 20: glitch (nandoroid horizontal slice tear + RGB split + static)
        case 20u: {
            let strength = sin(p * 3.14159265) * 0.08;
            let block_y = floor(uv.y * 24.0) / 24.0;
            let t_tick = floor(time * 24.0) * 0.37;
            let displace = (rand21(vec2<f32>(block_y, t_tick)) - 0.5) * strength;
            let guv = vec2<f32>(uv.x + displace, uv.y);
            let rs = strength * 0.5;
            let r = mix(sample_from(guv + vec2<f32>(rs, 0.0)).r, sample_to(guv + vec2<f32>(rs, 0.0)).r, p);
            let g = mix(sample_from(guv).g, sample_to(guv).g, p);
            let b = mix(sample_from(guv - vec2<f32>(rs, 0.0)).b, sample_to(guv - vec2<f32>(rs, 0.0)).b, p);
            let grain = (rand21(uv * (1.0 + t_tick)) * strength) * 1.8;
            return vec4<f32>(clamp(vec3<f32>(r, g, b) + vec3<f32>(grain), vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
        }

        // 21: ripple (nandoroid damped concentric shockwave)
        case 21u: {
            let center = origin;
            let dist = length((uv - center) * aspect);
            let max_d = length(max(center, vec2<f32>(1.0) - center) * aspect);
            let front = p * max_d * 1.05;
            let wave = sin((dist - front) * 34.0) * exp(-abs(dist - front) * 9.5);
            let amp = wave * 0.036 * sin(p * 3.14159265);
            let dir = normalize((uv - center) * aspect + vec2<f32>(0.0001));
            let duv = uv + (dir / aspect) * amp;
            let mask = 1.0 - smoothstep(front - 0.01, front + 0.01, dist);
            let res = mix(sample_from(duv), sample_to(duv), mask);
            let crest = max(wave, 0.0) * 0.22 * sin(p * 3.14159265);
            return vec4<f32>(clamp(res.rgb + vec3<f32>(crest), vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
        }

        // 22: shatter (nandoroid 10x10 exploding rotating shards)
        case 22u: {
            let count = 10.0;
            let grid_uv = uv * count;
            let cell = floor(grid_uv);
            let cell_uv = fract(grid_uv);
            let rnd = hash22(cell + u.wave_misc.z * 13.0);
            let delay = rnd.x * 0.58;
            let dir = normalize(rnd - vec2<f32>(0.5) + vec2<f32>(0.0001));
            let lp = clamp((p - delay) / (1.0 - delay), 0.0, 1.0);
            let scale = max(1.0 - lp * 0.35, 0.05);
            let rot = lp * (rnd.y - 0.5) * 3.0;
            let s = sin(rot);
            let c = cos(rot);
            var centered = cell_uv - vec2<f32>(0.5);
            centered = vec2<f32>(c * centered.x - s * centered.y, s * centered.x + c * centered.y) * scale;
            centered += dir * lp * 0.6;
            let duv = (cell + centered + vec2<f32>(0.5)) / count;
            let old_c = sample_from(duv);
            let old_a = 1.0 - smoothstep(0.0, 1.0, lp);
            return mix(col_to, old_c, old_a);
        }

        // 23: blinds (angled venetian slats rotating open)
        case 23u: {
            let slats = 14.0;
            let proj = angled_proj(uv, angle);
            let f = fract(proj * slats);
            let idx = floor(proj * slats) / slats;
            let lp = clamp((p - idx * 0.25) / 0.75, 0.0, 1.0);
            let mask = 1.0 - smoothstep(lp - 0.03, lp + 0.03, f);
            let bevel = (1.0 - smoothstep(0.0, 0.08, abs(f - lp))) * 0.16 * sin(lp * 3.14159265);
            let res = mix(col_from, col_to, mask);
            return vec4<f32>(res.rgb * (1.0 - bevel), 1.0);
        }

        // 24: checker (staggered diagonal checkerboard reveal)
        case 24u: {
            let grid = vec2<f32>(12.0 * aspect.x, 12.0);
            let g = uv * grid;
            let cid = floor(g);
            let cuv = fract(g) - vec2<f32>(0.5);
            let diag = (cid.x + cid.y) / (grid.x + grid.y);
            let alt = f32((i32(cid.x) + i32(cid.y)) % 2) * 0.12;
            let delay = clamp(diag * 0.5 + alt, 0.0, 0.62);
            let lp = clamp((p - delay) / 0.38, 0.0, 1.0);
            let d = max(abs(cuv.x), abs(cuv.y));
            let mask = 1.0 - smoothstep(lp * 0.52 - 0.02, lp * 0.52 + 0.02, d);
            return mix(col_from, col_to, mask);
        }

        // 25: swirl (spiral vortex crossfade)
        case 25u: {
            let rel = (uv - origin) * aspect;
            let dist = length(rel);
            let ang = atan2(rel.y, rel.x);
            let swirl = sin(p * 3.14159265) * exp(-dist * 1.6) * 3.8;
            let new_a = ang + swirl;
            let warped = origin + vec2<f32>(cos(new_a), sin(new_a)) * dist / aspect;
            let from_c = sample_from(warped);
            let to_c = sample_to(warped);
            return mix(from_c, to_c, smoothstep(0.15, 0.85, p));
        }

        // 26: diamond (Manhattan-distance expanding diamond)
        case 26u: {
            let rel = abs((uv - origin) * aspect);
            let d = rel.x + rel.y;
            let mx = max(origin.x, 1.0 - origin.x) * aspect.x + max(origin.y, 1.0 - origin.y) * aspect.y;
            let thr = p * mx;
            let m = 1.0 - smoothstep(thr - 0.012, thr + 0.012, d);
            return mix(col_from, col_to, m);
        }

        // 27: zoom-blur (radial zoom blur punch crossfade)
        case 27u: {
            let strength = sin(p * 3.14159265) * 0.14;
            var acc_from = vec3<f32>(0.0);
            var acc_to = vec3<f32>(0.0);
            let samples = 8;
            for (var i = 0; i < samples; i++) {
                let k = f32(i) / f32(samples - 1);
                let off = (uv - origin) * (k * strength);
                acc_from += sample_from(uv - off).rgb;
                acc_to += sample_to(uv + off).rgb;
            }
            let inv = 1.0 / f32(samples);
            return vec4<f32>(mix(acc_from * inv, acc_to * inv, smoothstep(0.25, 0.75, p)), 1.0);
        }

        // 28: kaleidoscope (rotating polar fold crossfade)
        case 28u: {
            let rel = (uv - vec2<f32>(0.5)) * aspect;
            let dist = length(rel);
            let env = sin(p * 3.14159265);
            let seg = 3.14159265 / 3.0;
            let a = atan2(rel.y, rel.x) + env * 1.1;
            let folded = abs(((a % seg) + seg) % seg - seg * 0.5);
            let k_dir = vec2<f32>(cos(folded), sin(folded));
            let k_uv = mix(uv, vec2<f32>(0.5) + k_dir * dist / aspect, env * 0.85);
            return mix(sample_from(k_uv), sample_to(k_uv), p);
        }

        // 29: iris-blur (soft feathered circular iris with subtle bright rim)
        case 29u: {
            let dist = length((uv - origin) * aspect);
            let max_vec = max(origin, vec2<f32>(1.0) - origin) * aspect;
            let max_d = length(max_vec);
            let feather = 0.16;
            let thr = p * (max_d + feather * 2.0) - feather;
            let m = 1.0 - smoothstep(thr - feather, thr + feather, dist);
            let rim = (1.0 - smoothstep(0.0, feather * 0.9, abs(dist - thr))) * 0.12 * sin(p * 3.14159265);
            let base = mix(col_from.rgb, col_to.rgb, m);
            return vec4<f32>(clamp(base + vec3<f32>(rim), vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
        }

        default: {
            return mix(col_from, col_to, p);
        }
    }
}
