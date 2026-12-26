fn twirl(uv: vec2f) -> vec4f {
    let p = seen_from(uv, v.centre);
    let x = clamp(1.0 - length(p) / max(v.radius, 0.001), 0.0, 1.0);
    let a = radians(v.angle) * x * x * (3.0 - 2.0 * x);
    // turned that far the picture gets thin, so four looks
    var sum = vec4f(0.0);
    for (var i = 0; i < 4; i++) {
        let d = (vec2f(f32(i & 1), f32(i >> 1u)) - 0.5) * 0.5 / e.unit;
        sum += src_at(fold(from_there(rotated(p + d, -a), v.centre)));
    }
    return sum / 4.0;
}
