fn split(uv: vec2f) -> vec4f {
    let far = px(v.distance);
    // a lens does nothing in the middle and most in the corners
    let half = (e.rect.zw - e.rect.xy) * e.size * 0.5;
    let out = (uv - (e.rect.xy + e.rect.zw) * 0.5) * e.size / max(length(half), 1.0);
    let d = to_uv(mix(towards(v.angle), out * length(out), v.lens) * far);
    let red = src_at(uv - d);
    let mid = src_at(uv);
    let blue = src_at(uv + d);
    return vec4f(red.r, mid.g, blue.b, max(mid.a, max(red.a, blue.a)));
}
