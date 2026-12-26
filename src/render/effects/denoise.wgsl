// Averages with what is alike, first next to it and then further and further away (a-trous wavelets that stop at edges).
fn split(c: vec3f) -> vec3f {
    return vec3f(luma(c), (c.b - luma(c)) * 0.54, (c.r - luma(c)) * 0.64);
}
fn calm(uv: vec2f, far: f32) -> vec4f {
    let c = src_at(uv);
    let here = split(c.rgb);
    let d = max(px(1.0 / 1080.0), 0.5) * far;
    // noise that is left gets less with every pass
    let less = 1.0 / sqrt(far);
    let light = v.amount * 0.11 * less + 1e-4;
    let tint = v.colours * 0.13 * less + 1e-4;
    var sum = vec3f(0.0);
    var all = vec2f(0.0);
    for (var i = 0; i < 25; i++) {
        let o = vec2f(f32(i % 5), f32(i / 5)) - 2.0;
        let q = split(src_at(uv + to_uv(o * d)).rgb);
        let near = exp(-dot(o, o) * 0.35);
        let off = q - here;
        let kl = near * exp(-off.x * off.x / (light * light));
        // colours may mix over a wider range, but not over an edge in the light
        let kc = near * exp(-dot(off.yz, off.yz) / (tint * tint) - off.x * off.x / (0.02 + light * light * 4.0));
        sum += vec3f(q.x * kl, q.yz * kc);
        all += vec2f(kl, kc);
    }
    let y = sum.x / all.x;
    let t = sum.yz / all.y;
    let b = y + t.x / 0.54;
    let r = y + t.y / 0.64;
    return vec4f(r, (y - 0.2126 * r - 0.0722 * b) / 0.7152, b, c.a);
}
fn first(uv: vec2f) -> vec4f {
    return calm(uv, 1.0);
}
fn second(uv: vec2f) -> vec4f {
    return calm(uv, 2.0);
}
fn third(uv: vec2f) -> vec4f {
    return calm(uv, 4.0);
}
fn done(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let was = orig_at(uv);
    // some of the finest detail comes back, or skin looks like wax
    let l = luma(was.rgb) - luma(c.rgb);
    return vec4f(clamp(c.rgb + l * v.detail * 0.6, vec3f(0.0), vec3f(c.a)), c.a);
}
