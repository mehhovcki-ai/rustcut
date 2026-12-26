// Light falls into the camera: two soft veils in different colours drift across, and the pictures change below them.
fn veil(p: vec2f, at: f32, salt: u32) -> f32 {
    // the edge of the light is not straight
    let wave = clouds(p * 0.9 + vec2f(e.time * 0.35, -e.time * 0.2), salt) - 0.5;
    let d = p.x + p.y * 0.35 + wave * 1.1 - at;
    return exp(-d * d * 2.6);
}
fn leak(uv: vec2f) -> vec4f {
    let c = cross(old_at(uv), new_at(uv), smoothstep(0.3, 0.7, now()));
    var p = square(uv);
    if v.way == 1u {
        p.x = -p.x;
    }
    let wide = e.size.x / e.size.y;
    let k = v.amount * pow(middle(), 0.7);
    let x = mix(-0.9, 0.9, now()) * wide;
    let one = veil(p, x, 21u);
    let two = veil(p * vec2f(1.0, -1.0), x * 0.55 - 0.25 * wide, 22u) * 0.8;
    // More light is another colour, as on film: first the deepest of the tint, then orange, and nearly white where it burns.
    let red = vec3f(v.colour.r, v.colour.g * 0.45, v.colour.b + 0.25 * v.colour.r);
    let much = (v.colour.rgb * (one + pow(one, 4.0) * 1.3) + red * two * 0.8 + v.colour.rgb * 0.05) * v.colour.a * k * 1.35;
    let light = 1.0 - exp(-much - much.r * much.r * vec3f(0.0, 0.05, 0.03));
    return vec4f((1.0 - (1.0 - pure(c)) * (1.0 - light) + dither(uv)) * c.a, c.a);
}
