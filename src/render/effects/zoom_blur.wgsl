fn ray(uv: vec2f, from_k: f32, many: i32) -> vec4f {
    let p = seen_from(uv, v.centre);
    let k = from_k * smoothstep(v.clear * 0.4, v.clear * 0.8 + 0.02, length(p));
    var sum = vec4f(0.0);
    for (var i = 0; i < many && i < 32; i++) {
        // towards the middle, so there is always something to see
        sum += src_at(from_there(p * exp(-k * (f32(i) + 0.5) / f32(many)), v.centre));
    }
    return sum / f32(many);
}
fn fine(uv: vec2f) -> vec4f {
    return ray(uv, v.amount * 0.8 / 24.0, 12);
}
fn wide(uv: vec2f) -> vec4f {
    return ray(uv, v.amount * 0.8, 24);
}
