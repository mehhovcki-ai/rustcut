// how high the glass is, the picture moves where it is steep
fn high(p: vec2f) -> f32 {
    let s = 0.012 + v.size * 0.16;
    switch v.kind {
        case 0u: {
            // round bars next to each other
            let x = fract(dot(p, towards(v.angle)) / s) - 0.5;
            return sqrt(max(0.26 - x * x, 0.0)) * s * 1.5;
        }
        case 1u: {
            return clouds(p / s * 1.2, 121u) * s * 0.9 + noise(p / s * 7.0, 122u) * s * 0.12;
        }
        case 2u: {
            // water that moves
            let t = e.time * 0.6;
            let q = p / s * 0.45;
            return (clouds(q + vec2f(t, t * 0.4), 123u) + clouds(q * 1.3 - vec2f(t * 0.7, t) + 11.0, 124u)) * s * 1.1;
        }
        default: {
            // the picture is its own glass
            let r = to_uv(vec2f(px(0.006), 0.0));
            let at = from_there(p, vec2f(0.0));
            let c = src_at(fold(at)) + src_at(fold(at + r)) + src_at(fold(at - r)) + src_at(fold(at + r.yx)) + src_at(fold(at - r.yx));
            return luma(c.rgb / 5.0) * 0.07;
        }
    }
}
fn glass(uv: vec2f) -> vec4f {
    let p = seen_from(uv, vec2f(0.0));
    let d = 0.0015;
    let slope = vec2f(high(p + vec2f(d, 0.0)) - high(p - vec2f(d, 0.0)), high(p + vec2f(0.0, d)) - high(p - vec2f(0.0, d))) / (2.0 * d);
    let far = -slope * v.amount * 0.09;
    let bend = to_uv(px(1.0) * far);
    // glass splits the colours a little
    let r = src_at(fold(uv + bend * 0.97));
    let c = src_at(fold(uv + bend));
    let b = src_at(fold(uv + bend * 1.03));
    let shine = clamp(dot(slope, vec2f(-0.5, -0.6)), -1.0, 1.0) * v.light;
    let rgb = vec3f(r.r, c.g, b.b) * (1.0 + shine * 0.22) + max(shine - 0.45, 0.0) * 0.28 * c.a;
    let a = max(c.a, max(r.a, b.a));
    return vec4f(clamp(rgb, vec3f(0.0), vec3f(a)), a);
}
