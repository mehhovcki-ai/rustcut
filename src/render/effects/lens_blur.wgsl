// Every point becomes the shape of the opening of a lens. First 64 looks spread over the shape, then the gaps are filled.
fn edge(a: f32) -> f32 {
    var blades = 0.0;
    switch v.shape {
        case 1u: { blades = 6.0; }
        case 2u: { blades = 8.0; }
        case 3u: { blades = 5.0; }
        default: { return 1.0; }
    }
    let part = 6.2831853 / blades;
    let b = a - part * floor(a / part) - part * 0.5;
    return cos(part * 0.5) / cos(b);
}
fn gather(uv: vec2f, r: f32, many: i32) -> vec4f {
    var sum = vec4f(0.0);
    var a_sum = 0.0;
    for (var i = 0; i < many && i < 64; i++) {
        let a = f32(i) * 2.3999632;
        let c = src_at(uv + to_uv(vec2f(cos(a), sin(a)) * sqrt((f32(i) + 0.5) / f32(many)) * r * edge(a)));
        // light adds up as light does, and what is bright outshines the rest: that makes the discs
        let l = luma(pure(c));
        let w = 1.0 + v.bright * 24.0 * pow(l, 6.0);
        let q = pure(c);
        sum += vec4f(q * q, 1.0) * w * c.a;
        a_sum += c.a;
    }
    let alpha = a_sum / f32(many);
    return vec4f(sqrt(sum.rgb / max(sum.a, 1e-5)) * alpha, alpha);
}
fn disc(uv: vec2f) -> vec4f {
    let r = px(v.radius);
    if r < 0.3 {
        return src_at(uv);
    }
    return gather(uv, r, 64);
}
fn fill(uv: vec2f) -> vec4f {
    let r = px(v.radius) * 0.15;
    if r < 0.3 {
        return src_at(uv);
    }
    return gather(uv, r, 14);
}
fn done(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    return vec4f(c.rgb + dither(uv) * c.a, c.a);
}
