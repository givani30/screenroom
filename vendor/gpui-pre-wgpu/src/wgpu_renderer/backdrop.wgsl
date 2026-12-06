// Device-pixel geometry and atlas-texel coordinates, including Cover crop.
struct Params {
    extent: vec4<f32>, // clip width and height in NDC, output width and height in pixels
    base_uv: vec4<f32>,
    next_uv: vec4<f32>,
    tint: vec4<f32>,
    fade: vec4<f32>,
    inv_tex_sizes: vec4<f32>, // 1/base.xy, 1/next.xy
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
}

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> Varying {
    let corner = vec2<f32>(f32(i & 1u), f32(i >> 1u));
    let pixel = corner * p.extent.zw;
    var out: Varying;
    out.position = vec4<f32>(vec2<f32>(-1.0, 1.0) + corner * p.extent.xy, 0.0, 1.0);
    out.uv_base = (p.base_uv.xy + pixel * p.base_uv.zw) * p.inv_tex_sizes.xy;
    out.uv_next = (p.next_uv.xy + pixel * p.next_uv.zw) * p.inv_tex_sizes.zw;
    out.tint_alpha = mix(p.tint.a, 1.0, corner.y);
    return out;
}

@fragment
fn fs_single(in: Varying) -> @location(0) vec4<f32> {
    let a = textureSampleLevel(base, base_sampler, in.uv_base, 0.0);
    let color = a.rgb * a.a;
    return vec4<f32>(mix(color, p.tint.rgb, in.tint_alpha), 1.0);
}

@fragment
fn fs_crossfade(in: Varying) -> @location(0) vec4<f32> {
    let a = textureSampleLevel(base, base_sampler, in.uv_base, 0.0);
    let b = textureSampleLevel(next, next_sampler, in.uv_next, 0.0);
    let color = mix(a.rgb * a.a, b.rgb, b.a * p.fade.x);
    return vec4<f32>(mix(color, p.tint.rgb, in.tint_alpha), 1.0);
}
