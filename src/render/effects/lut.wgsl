// The colour between the entries of a table is mixed from the four corners of the tetrahedron around it. From all eight
// corners of the cube a grey would get a little of the colours next to it. Cards may round between pixels of such a
// texture to 1/256, so this is done here.
struct Ends {
    low: vec4f,
    high: vec4f,
}
@group(2) @binding(0) var table: texture_3d<f32>;
@group(2) @binding(1) var<uniform> ends: Ends;

fn look_up(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let last = vec3f(textureDimensions(table)) - 1.0;
    let at = clamp((pure(c) - ends.low.rgb) / (ends.high.rgb - ends.low.rgb), vec3f(0.0), vec3f(1.0)) * last;
    let low = min(floor(at), last - 1.0);
    let f = at - low;
    // first along the longest way, last along the shortest
    let first = select(select(vec3f(0.0, 0.0, 1.0), vec3f(0.0, 1.0, 0.0), f.g >= f.b), vec3f(1.0, 0.0, 0.0), f.r >= f.g && f.r >= f.b);
    let left = select(select(vec3f(0.0, 0.0, 1.0), vec3f(0.0, 1.0, 0.0), f.g < f.b), vec3f(1.0, 0.0, 0.0), f.r < f.g && f.r < f.b);
    let most = max(f.r, max(f.g, f.b));
    let least = min(f.r, min(f.g, f.b));
    let middle = f.r + f.g + f.b - most - least;
    let rgb = entry(low) * (1.0 - most) + entry(low + first) * (most - middle)
        + entry(low + 1.0 - left) * (middle - least) + entry(low + 1.0) * least;
    return vec4f(clamp(rgb, vec3f(0.0), vec3f(1.0)) * c.a, c.a);
}
fn entry(at: vec3f) -> vec3f {
    return textureLoad(table, vec3i(at), 0).rgb;
}
