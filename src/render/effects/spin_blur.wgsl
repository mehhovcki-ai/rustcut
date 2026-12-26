// a short arc and then a long one of those
fn arc(uv: vec2f, whole: f32, many: i32) -> vec4f {
    let p = seen_from(uv, v.centre);
    let k = whole * smoothstep(v.clear * 0.4, v.clear * 0.7 + 0.02, length(p));
    var sum = vec4f(0.0);
    for (var i = 0; i < many && i < 32; i++) {
        sum += src_at(from_there(rotated(p, k * ((f32(i) + 0.5) / f32(many) - 0.5)), v.centre));
    }
    return sum / f32(many);
}
fn fine(uv: vec2f) -> vec4f {
    return arc(uv, radians(v.angle) / 24.0, 12);
}
fn wide(uv: vec2f) -> vec4f {
    return arc(uv, radians(v.angle), 24);
}
