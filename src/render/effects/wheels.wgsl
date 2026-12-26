// Lift moves black and leaves white, gain moves white and leaves black, gamma moves what is between them, offset moves all.
fn wheels(uv: vec2f) -> vec4f {
    let src = src_at(uv);
    var c = clamp(pure(src), vec3f(0.0), vec3f(1.0));
    c += (0.2 * tint(v.lift_tint) + 0.25 * v.lift) * (1.0 - c);
    // cards differ in how exact this is, so without need nobody goes there
    let gain = 0.6 * tint(v.gain_tint) + v.gain;
    if any(gain != vec3f(0.0)) {
        c *= exp2(gain);
    }
    let gamma = 0.6 * tint(v.gamma_tint) + v.gamma;
    if any(gamma != vec3f(0.0)) {
        c = pow(max(c, vec3f(0.0)), exp2(-gamma));
    }
    c += 0.2 * tint(v.offset_tint) + 0.25 * v.offset;
    return vec4f(clamp(c, vec3f(0.0), vec3f(1.0)) * src.a, src.a);
}
