fn far(r: f32, a: f32) -> f32 {
    if v.amount > 0.0 {
        return tan(r * a) / tan(a);
    }
    return atan(r * tan(a)) / a;
}
fn bend(uv: vec2f) -> vec4f {
    let a = abs(v.amount) * 1.2;
    if a < 0.001 {
        return src_at(uv);
    }
    let centre = point(v.centre);
    let half = (e.rect.zw - e.rect.xy) * e.size * 0.5;
    let reach = length(half);
    let p = (uv - centre) * e.size / reach;
    let r = max(length(p), 1e-5);
    var k = far(min(r, 1.25), a) / min(r, 1.25);
    if v.amount > 0.0 && v.fill == 0u {
        // the middle keeps its size, the corners come in
        k *= tan(a) / a;
    }
    if v.amount < 0.0 && v.fill == 1u {
        let near = min(half.x, half.y) / reach;
        k *= near / far(near, a);
    }
    let at = centre + to_uv(p * k * reach);
    if v.fill == 0u && !in_picture(at) {
        return vec4f(0.0);
    }
    return src_at(at);
}
