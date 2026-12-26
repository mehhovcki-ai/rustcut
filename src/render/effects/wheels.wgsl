fn wheels(uv: vec2f) -> vec4f {
    let src = src_at(uv);
    var c = clamp(pure(src), vec3f(0.0), vec3f(1.0));
    let lift = (wheel_tint(v.lift_xy) + v.lift) * 0.25;
    let gain = wheel_tint(v.gain_xy) + v.gain;
    let gamma = wheel_tint(v.gamma_xy) + v.gamma;
    let offset = (wheel_tint(v.offset_xy) + v.offset) * 0.25;
    c += lift * (1.0 - c);
    if any(gain != vec3f(0.0)) {
        c *= exp2(gain);
    }
    if any(gamma != vec3f(0.0)) {
        c = pow(max(c, vec3f(0.0)), exp2(-gamma));
    }
    return vec4f(clamp(c + offset, vec3f(0.0), vec3f(1.0)) * src.a, src.a);
}
