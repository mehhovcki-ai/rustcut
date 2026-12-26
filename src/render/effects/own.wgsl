// passes the chain itself needs

// half the size, soft enough that nothing flickers
fn halve(uv: vec2f) -> vec4f {
    let d = 0.5 / vec2f(textureDimensions(src));
    return 0.25 * (src_at(uv + d) + src_at(uv - d) + src_at(uv + vec2f(d.x, -d.y)) + src_at(uv + vec2f(-d.x, d.y)));
}
fn cut(uv: vec2f) -> vec4f {
    return textureSampleLevel(src, smp, uv, 0.0) * masked(uv);
}
// the mask is another picture here: its shape, or with 1 its brightness, and with 2 the other way around
fn matte(uv: vec2f) -> vec4f {
    let by = textureSampleLevel(mask, smp, uv, 0.0);
    let how = u32(e.mix);
    let seen = clamp(select(by.a, luma(by.rgb), (how & 1u) == 1u), 0.0, 1.0);
    return textureSampleLevel(src, smp, uv, 0.0) * select(seen, 1.0 - seen, how >= 2u);
}
