fn warp(uv: vec2f) -> vec4f {
    let p = seen_from(uv, vec2f(0.0)) / (0.08 + v.size * 0.9);
    let t = e.time * v.speed;
    let one = vec2f(clouds(p + vec2f(t * 0.35, 3.0), 111u), clouds(p + vec2f(8.0, -t * 0.3), 112u)) - 0.5;
    let two = vec2f(clouds(p + one * 1.6 + 20.0, 113u), clouds(p + one * 1.6 + 31.0, 114u)) - 0.5;
    return src_at(fold(uv + to_uv(two * px(v.amount) * 4.0)));
}
