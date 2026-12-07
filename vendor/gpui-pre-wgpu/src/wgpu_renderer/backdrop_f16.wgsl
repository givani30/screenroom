enable f16;

// Device-pixel geometry and atlas-texel coordinates, including Cover crop,
// vertex-interpolated parallax UVs, artwork-adaptive ambient edge glow, and
// left-side editorial readability scrim in a single opaque pass (FP16 color path).
struct Params {
    extent: vec4<f32>,        // clip width and height in NDC, output width and height in pixels
    base_uv: vec4<f32>,
    next_uv: vec4<f32>,
    tint: vec4<f32>,          // canvas color (#0a0d13) + top vertical tint alpha
    fade: vec4<f32>,          // x = crossfade alpha
    inv_tex_sizes: vec4<f32>, // 1/base.xy, 1/next.xy
    ambient_glow: vec4<f32>,  // rgb = extracted ambient glow tint, a = glow strength (0..0.45)
    scrim: vec4<f32>,         // x = left editorial scrim strength (0..0.78), y = falloff width (0.55..0.70)
}
@group(0) @binding(0) var<uniform> p: Params;
@group(1) @binding(0) var base: texture_2d<f32>;
@group(1) @binding(1) var base_sampler: sampler;
@group(2) @binding(0) var next: texture_2d<f32>;
@group(2) @binding(1) var next_sampler: sampler;

struct Varying {
    @builtin(position) position: vec4<f32>,
    @location(0) uv_base: vec2<f32>,
    @location(1) uv_next: vec2<f32>,
    @location(2) tint_alpha: f32,
    // x = unclamped ambient glow factor, y = unclamped left scrim factor
    @location(3) ramps: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> Varying {
    let corner = vec2<f32>(f32(i & 1u), f32(i >> 1u));
    let pixel = corner * p.extent.zw;
    var out: Varying;
    out.position = vec4<f32>(vec2<f32>(-1.0, 1.0) + corner * p.extent.xy, 0.0, 1.0);
    out.uv_base = (p.base_uv.xy + pixel * p.base_uv.zw) * p.inv_tex_sizes.xy;
    out.uv_next = (p.next_uv.xy + pixel * p.next_uv.zw) * p.inv_tex_sizes.zw;
    if (p.scrim.z >= 0.5) {
        out.tint_alpha = (corner.y - 0.30) / 0.70;
        let glow_ramp = ((corner.y - 0.25) / 0.60) * p.ambient_glow.a;
        let scrim_ramp = mix(245.0 / 255.0, 82.0 / 255.0, (corner.x - 0.12) / 0.76);
        out.ramps = vec2<f32>(glow_ramp, scrim_ramp);
    } else {
        out.tint_alpha = mix(p.tint.a, 1.0, corner.y);
        let glow_ramp = (corner.y * 0.72 + (1.0 - corner.x) * 0.28) * p.ambient_glow.a;
        let scrim_w = max(p.scrim.y, 0.001);
        let scrim_ramp = (1.0 - corner.x / scrim_w) * p.scrim.x;
        out.ramps = vec2<f32>(glow_ramp, scrim_ramp);
    }
    return out;
}

fn finish_backdrop(color: vec3<f16>, in: Varying) -> vec4<f32> {
    let tint_rgb = vec3<f16>(p.tint.rgb);
    let glow_rgb = vec3<f16>(p.ambient_glow.rgb);
    let ramps = vec2<f16>(in.ramps);
    let tint_a = f16(in.tint_alpha);
    if (p.scrim.z >= 0.5) {
        let scrimmed = mix(color, tint_rgb, clamp(ramps.y, 82.0h / 255.0h, 245.0h / 255.0h));
        let lit = mix(scrimmed, glow_rgb, clamp(ramps.x, 0.0h, f16(p.ambient_glow.a)));
        let result = mix(lit, tint_rgb, clamp(tint_a, 0.0h, 1.0h));
        return vec4<f32>(vec3<f32>(result), 1.0);
    }
    let lit = mix(color, glow_rgb, clamp(ramps.x, 0.0h, 0.55h));
    let scrimmed = mix(lit, tint_rgb, clamp(ramps.y, 0.0h, 0.78h));
    let result = mix(scrimmed, tint_rgb, tint_a);
    return vec4<f32>(vec3<f32>(result), 1.0);
}

@fragment
fn fs_single(in: Varying) -> @location(0) vec4<f32> {
    let a = vec4<f16>(textureSampleLevel(base, base_sampler, in.uv_base, 0.0));
    let color = a.rgb * a.a;
    return finish_backdrop(color, in);
}

@fragment
fn fs_crossfade(in: Varying) -> @location(0) vec4<f32> {
    let a = vec4<f16>(textureSampleLevel(base, base_sampler, in.uv_base, 0.0));
    let b = vec4<f16>(textureSampleLevel(next, next_sampler, in.uv_next, 0.0));
    let color = mix(a.rgb * a.a, b.rgb, b.a * f16(p.fade.x));
    return finish_backdrop(color, in);
}
