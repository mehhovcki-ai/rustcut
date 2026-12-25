// only makes it smaller, so that few samples see a whole block
fn small(uv: vec2f) -> vec4f {
    return src_at(uv);
}
fn block(centre: vec2f, wide: f32) -> vec4f {
    var sum = vec4f(0.0);
    for (var y = 0; y < 6; y++) {
        for (var x = 0; x < 6; x++) {
            sum += src_at(centre + to_uv(((vec2f(f32(x), f32(y)) + 0.5) / 6.0 - 0.5) * wide));
        }
    }
    return sum / 36.0;
}
fn blocks(uv: vec2f) -> vec4f {
    let s = px(v.size);
    if s < 1.0 {
        return orig_at(uv);
    }
    let zero = point(vec2f(0.0));
    let p = (uv - zero) * e.size / s;
    if v.shape == 1u {
        // two grids of rectangles, the closer middle is that of the hexagon
        let step = vec2f(1.0, 1.7320508);
        let a = (floor(p / step) + 0.5) * step;
        let b = round(p / step) * step;
        let at = select(b, a, length(p - a) < length(p - b));
        return block(zero + to_uv(at * s), s * 0.9);
    }
    let at = floor(p) + 0.5;
    let c = block(zero + to_uv(at * s), s);
    if v.shape == 2u {
        let k = clamp((0.45 - length(p - at)) * s + 0.5, 0.0, 1.0);
        return vec4f(c.rgb * mix(0.12, 1.0, k), c.a);
    }
    return c;
}
