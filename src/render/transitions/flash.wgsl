// Overexposed like a photo flash: bright parts burn out first, and it goes slower than it comes.
fn flash(uv: vec2f) -> vec4f {
    let peak = 0.38;
    let x = clamp(now(), 0.0, 1.0);
    let before = x < peak;
    let k = select(pow(1.0 - (x - peak) / (1.0 - peak), 2.2), pow(x / peak, 1.6), before);
    let c = select(new_at(uv), old_at(uv), before);
    let hot = k * v.amount;
    let p = pure(c);
    let burnt = p * (1.0 + 5.0 * hot * v.colour.rgb) + v.colour.rgb * hot * hot;
    return vec4f(min(mix(p, burnt, v.colour.a), vec3f(1.0)) * c.a, c.a);
}
