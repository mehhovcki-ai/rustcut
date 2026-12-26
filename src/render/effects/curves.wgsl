// First the brightness, which leaves the colours as far apart as they were, then each colour, then all of them.
fn curves(uv: vec2f) -> vec4f {
    let src = src_at(uv);
    var c = clamp(pure(src), vec3f(0.0), vec3f(1.0));
    let y = luma(c);
    c += curve_light(y) - y;
    c = vec3f(curve_red(c.r), curve_green(c.g), curve_blue(c.b));
    c = vec3f(curve_all(c.r), curve_all(c.g), curve_all(c.b));
    return vec4f(c * src.a, src.a);
}
