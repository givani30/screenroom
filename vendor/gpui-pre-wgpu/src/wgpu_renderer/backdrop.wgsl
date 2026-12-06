// Device-pixel geometry and atlas-texel coordinates, including Cover crop.
struct Params {
    extent: vec4<f32>, // clip width and height in NDC, output width and height in pixels
    base_uv: vec4<f32>,
    next_uv: vec4<f32>,
    tint: vec4<f32>,
    fade: vec4<f32>,
}
@group(0) @binding(0) var<uniform> p: Params;
@group(1) @binding(0) var base: texture_2d<f32>;
@group(1) @binding(1) var base_sampler: sampler;
@group(2) @binding(0) var next: texture_2d<f32>;
@group(2) @binding(1) var next_sampler: sampler;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32(i & 1u), f32(i >> 1u));
    return vec4<f32>(vec2<f32>(-1, 1) + corner * p.extent.xy, 0, 1);
}

@fragment
fn fs_main(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = (p.base_uv.xy + pixel.xy * p.base_uv.zw) / vec2<f32>(textureDimensions(base));
    let a = textureSampleLevel(base, base_sampler, uv, 0);
    var color = vec4<f32>(a.rgb * a.a, a.a);
    if p.fade.x > 0 {
        let uv2 = (p.next_uv.xy + pixel.xy * p.next_uv.zw) / vec2<f32>(textureDimensions(next));
        let b = textureSampleLevel(next, next_sampler, uv2, 0);
        color = mix(color, vec4<f32>(b.rgb, 1), b.a * p.fade.x);
    }
    let alpha = mix(p.tint.a, 1.0, clamp(pixel.y / p.extent.w, 0, 1));
    return mix(color, vec4<f32>(p.tint.rgb, 1), alpha);
}
