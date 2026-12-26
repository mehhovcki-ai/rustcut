// The two colours come from the source pictures. A neutral target removes the
// cast of the sample. In match mode it also moves the sample to the target level.
fn balance(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let sample_rgb = v.neutral.rgb;
    if all(sample_rgb == v.goal.rgb) || luma(sample_rgb) < 0.01 {
        return c;
    }
    var goal = v.goal.rgb;
    if v.match_light == 0u {
        goal *= luma(sample_rgb) / max(luma(goal), 0.01);
    }
    let scale = clamp(goal / max(sample_rgb, vec3f(0.01)), vec3f(0.125), vec3f(8.0));
    return vec4f(burnt(pure(c) * scale) * c.a, c.a);
}
