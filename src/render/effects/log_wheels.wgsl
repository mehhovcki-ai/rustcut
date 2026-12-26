// Logarithmic working range with a finite black point and overlapping bands.
// The splits are in this same 0..1 range. This does not assume a camera log format.
fn wheels(uv: vec2f) -> vec4f {
    let src = src_at(uv);
    let c = clamp(pure(src), vec3f(0.0), vec3f(1.0));
    let y = log2(1.0 + 7.0 * luma(c)) / 3.0;
    let lo = 1.0 - smoothstep(v.low - 0.12, v.low + 0.12, y);
    let hi = smoothstep(v.high - 0.12, v.high + 0.12, y);
    let mid = 1.0 - lo - hi;
    let move_by = (wheel_tint(v.shadows_xy) + v.shadows) * lo
        + (wheel_tint(v.midtones_xy) + v.midtones) * mid
        + (wheel_tint(v.highlights_xy) + v.highlights) * hi;
    if all(move_by == vec3f(0.0)) {
        return src;
    }
    let out = ((1.0 + 7.0 * c) * exp2(0.5 * move_by) - 1.0) / 7.0;
    return vec4f(clamp(out, vec3f(0.0), vec3f(1.0)) * src.a, src.a);
}
