// Float LUTs can contain negative values and values above white. Interpolate
// first and clamp once. Filtering of 32 bit textures is optional on some cards.
struct Domain {
    low: vec4f,
    high: vec4f,
}
@group(2) @binding(0) var table: texture_3d<f32>;
@group(2) @binding(1) var<uniform> domain: Domain;

fn row_at(p: vec3i, x: f32) -> vec3f {
    let a = textureLoad(table, p, 0).rgb;
    let b = textureLoad(table, p + vec3i(1, 0, 0), 0).rgb;
    return mix(a, b, x);
}
fn slice_at(p: vec3i, xy: vec2f) -> vec3f {
    let a = row_at(p, xy.x);
    let b = row_at(p + vec3i(0, 1, 0), xy.x);
    return mix(a, b, xy.y);
}
fn lookup(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let x = (pure(c) - domain.low.rgb) / (domain.high.rgb - domain.low.rgb);
    let last = vec3i(textureDimensions(table)) - 1;
    let pos = clamp(x, vec3f(0.0), vec3f(1.0)) * vec3f(last);
    let low = min(vec3i(pos), last - 1);
    let part = pos - vec3f(low);
    let a = slice_at(low, part.xy);
    let b = slice_at(low + vec3i(0, 0, 1), part.xy);
    let rgb = clamp(mix(a, b, part.z), vec3f(0.0), vec3f(1.0));
    return vec4f(rgb * c.a, c.a);
}
