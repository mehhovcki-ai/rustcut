// Changes one colour, or all but that one. How far two colours are apart is measured in Oklab, where the same angle looks the
// same everywhere, and turning a colour leaves its brightness alone.
fn selective(uv: vec2f) -> vec4f {
    let src = src_at(uv);
    let c = clamp(pure(src), vec3f(0.0), vec3f(1.0));
    let lab = to_lab(vec4f(c, 1.0));
    let want = to_lab(v.colour);
    let strong = length(lab.yz);
    // 0 to 180 degrees
    let away = degrees(acos(clamp(dot(lab.yz, want.yz) / max(strong * length(want.yz), 1e-6), -1.0, 1.0)));
    var here = 1.0 - smoothstep(v.width * (1.0 - v.soft), v.width * (1.0 + 0.5 * v.soft) + 0.5, away);
    // grey has no colour, what little it seems to have is noise. All of the wheel is every colour, grey too.
    here = select(here * smoothstep(0.01, 0.05, strong), 1.0, v.width >= 180.0);
    let y = luma(c);
    let edge = 0.2 * v.soft + 0.001;
    here *= smoothstep(v.low - edge, v.low, y) * (1.0 - smoothstep(v.high, v.high + edge, y));
    here = select(here, 1.0 - here, v.others == 1u);
    if v.show == 1u {
        return vec4f(mix(vec3f(0.15 + 0.25 * y), c, here) * src.a, src.a);
    }
    if here == 0.0 {
        return src;
    }
    let ab = rotated(lab.yz, radians(v.hue * here)) * (1.0 + v.saturation * here);
    let turned = from_lab(vec4f(lab.x * (1.0 + 0.5 * v.light * here), ab, 1.0));
    return vec4f(turned.rgb * src.a, src.a);
}
