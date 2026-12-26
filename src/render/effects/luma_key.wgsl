fn cut_out(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let y = select(1.0 - luma(pure(c)), luma(pure(c)), v.which == 0u);
    // at 0 nothing goes, at 100 % all of it
    let to = v.level * (1.0 + v.soft);
    let m = select(1.0, smoothstep(to - v.soft - 1e-4, to, y), v.level > 0.0);
    if v.view == 1u {
        return vec4f(vec3f(m * c.a), 1.0);
    }
    return c * m;
}
