// Each knot holds a change from the original, in eighths of the input range.
// The two ends of the hue axis both mean red, so they share the first knot.
fn curve(x: f32, rgb: bool, circular: bool) -> f32 {
    let knots = array<f32, 9>(v.k0, v.k1, v.k2, v.k3, v.k4, v.k5, v.k6, v.k7, select(v.k8, v.k0, circular));
    let u = clamp(x, 0.0, 1.0) * 8.0;
    let i = min(u32(u), 7u);
    var a = knots[i];
    var b = knots[i + 1u];
    if rgb {
        a = clamp(f32(i) / 8.0 + a, 0.0, 1.0);
        b = clamp(f32(i + 1u) / 8.0 + b, 0.0, 1.0);
    }
    return mix(a, b, u - f32(i));
}
fn curves(uv: vec2f) -> vec4f {
    let src = src_at(uv);
    let c = clamp(pure(src), vec3f(0.0), vec3f(1.0));
    if v.channel < 4u {
        let rgb = vec3f(curve(c.r, true, false), curve(c.g, true, false), curve(c.b, true, false));
        let change = vec3u(v.channel) == vec3u(1u, 2u, 3u);
        let out = select(c, rgb, change | vec3<bool>(v.channel == 0u));
        return vec4f(out * src.a, src.a);
    }
    let hsl = to_hsl(c);
    let base = (v.channel - 4u) / 3u;
    let which = (v.channel - 4u) % 3u;
    let by = curve(hsl[base], false, base == 0u);
    if by == 0.0 || (base == 0u && hsl.y == 0.0) {
        return src;
    }
    var adjusted = hsl;
    if which == 0u {
        adjusted.x += 0.5 * by;
    } else {
        adjusted[which] = clamp(hsl[which] * (1.0 + by), 0.0, 1.0);
    }
    return vec4f(from_hsl(adjusted.x, adjusted.y, adjusted.z) * src.a, src.a);
}
