fn step_of(x: f32, n: f32, soft: f32) -> f32 {
    let y = x * n;
    // the darkest step is not quite black
    return (floor(y) + smoothstep(0.5 - soft, 0.5 + soft, fract(y)) + 0.2 * (1.0 - x)) / (n + 0.2 * (1.0 - x));
}
fn steps_of(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let p = clamp(pure(c), vec3f(0.0), vec3f(1.0));
    let n = round(v.steps) - 1.0;
    let soft = 0.02 + v.soft * 0.48;
    if v.kind == 1u {
        return vec4f(vec3f(step_of(p.r, n, soft), step_of(p.g, n, soft), step_of(p.b, n, soft)) * c.a, c.a);
    }
    // only the brightness gets steps, the colours stay what they are and get a little stronger
    let l = luma(p);
    let to = step_of(l, n, soft);
    let bold = p * to / max(l, 0.02);
    let grey = luma(bold);
    return vec4f(clamp(grey + (bold - grey) * 1.15, vec3f(0.0), vec3f(1.0)) * c.a, c.a);
}
