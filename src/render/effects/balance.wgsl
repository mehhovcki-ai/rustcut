// What was given as grey becomes grey, at the brightness it has. Light is multiplied, 2.4 is what a screen makes of the numbers.
fn balance(uv: vec2f) -> vec4f {
    let src = src_at(uv);
    let grey = pow(max(v.grey.rgb, vec3f(0.02)), vec3f(2.4));
    let warm = exp2(vec3f(0.5, 0.0, -1.0) * v.temperature + vec3f(0.25, -0.35, 0.25) * v.tint);
    let light = luma(grey) / grey * warm / luma(warm);
    let c = clamp(pure(src), vec3f(0.0), vec3f(1.0)) * pow(clamp(light, vec3f(0.02), vec3f(50.0)), vec3f(1.0 / 2.4));
    return vec4f(burnt(c) * src.a, src.a);
}
