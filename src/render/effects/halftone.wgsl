// only makes it smaller, so that few looks see a whole dot
fn small(uv: vec2f) -> vec4f {
    return src_at(uv);
}
// how much ink of one screen is at a pixel, which: cyan, magenta, yellow, black, or 4 for brightness
fn ink(uv: vec2f, angle: f32, which: u32) -> f32 {
    let s = px(v.size);
    let p = rotated((uv - point(vec2f(0.0))) * e.size / s, -radians(angle));
    var best = 0.0;
    // a large dot reaches over its cell
    for (var i = 0; i < 4; i++) {
        let cell = floor(p - 0.5) + vec2f(f32(i & 1), f32(i >> 1u)) + 0.5;
        let c = src_at(point(vec2f(0.0)) + to_uv(rotated(cell, radians(angle)) * s));
        // a print is seen in good light, and black swallows everything if nobody helps
        let q = pow(clamp(pure(c), vec3f(0.0), vec3f(1.0)), vec3f(0.62));
        // black ink only where it is really dark, or the colours drown in it
        let k = pow(1.0 - max(q.r, max(q.g, q.b)), 1.7);
        var much = 0.0;
        switch which {
            case 0u: { much = (1.0 - q.r - k) / max(1.0 - k, 1e-3); }
            case 1u: { much = (1.0 - q.g - k) / max(1.0 - k, 1e-3); }
            case 2u: { much = (1.0 - q.b - k) / max(1.0 - k, 1e-3); }
            case 3u: { much = k; }
            default: { much = 1.0 - luma(q); }
        }
        // the area of the dot is how much ink there is
        let r = sqrt(clamp(much, 0.0, 1.0) / 3.14159265) * 1.12 * smoothstep(0.02, 0.08, much);
        let wide = max(v.soft * 0.35, 1.0 / s);
        best = max(best, clamp((r - length(p - cell)) / wide + 0.5, 0.0, 1.0));
    }
    return best;
}
fn dots(uv: vec2f) -> vec4f {
    let c = orig_at(uv);
    if px(v.size) < 2.0 {
        return c;
    }
    let paper = v.paper.rgb;
    if v.kind == 1u {
        let k = ink(uv, v.angle, 4u);
        return vec4f(mix(paper, vec3f(0.07, 0.07, 0.08), k) * c.a, c.a);
    }
    var out = paper;
    out *= 1.0 - ink(uv, v.angle - 30.0, 0u) * vec3f(1.0, 0.25, 0.02);
    out *= 1.0 - ink(uv, v.angle + 30.0, 1u) * vec3f(0.08, 1.0, 0.35);
    out *= 1.0 - ink(uv, v.angle - 45.0, 2u) * vec3f(0.0, 0.06, 1.0);
    out *= 1.0 - ink(uv, v.angle, 3u) * 0.92;
    return vec4f(out * c.a, c.a);
}
