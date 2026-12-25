// passes the chain itself needs

// half the size, soft enough that nothing flickers
fn halve(uv: vec2f) -> vec4f {
    let d = 0.5 / vec2f(textureDimensions(src));
    return 0.25 * (src_at(uv + d) + src_at(uv - d) + src_at(uv + vec2f(d.x, -d.y)) + src_at(uv + vec2f(-d.x, d.y)));
}
fn cut(uv: vec2f) -> vec4f {
    return textureSampleLevel(src, smp, uv, 0.0) * masked(uv);
}
