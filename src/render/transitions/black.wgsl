fn through(uv: vec2f) -> vec4f {
    let x = clamp(now(), 0.0, 1.0);
    return over(new_at(uv) * max(2.0 * x - 1.0, 0.0), old_at(uv) * max(1.0 - 2.0 * x, 0.0));
}
