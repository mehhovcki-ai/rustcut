// Scatter only the light above the threshold, then take away the local source.
// A flat bright area stays flat. Its dark neighbours catch the warm reflection.
fn light_of(c: vec4f) -> f32 {
    let y = luma(pure(c));
    return y * y * smoothstep(v.above - 0.05, v.above + 0.05, y) * c.a;
}
fn bright(uv: vec2f) -> vec4f {
    return vec4f(light_of(src_at(uv)));
}
fn scatter(uv: vec2f, axis: vec2f) -> vec4f {
    let step_uv = to_uv(axis * px(v.radius) / 16.0);
    var sum = 0.0;
    var total = 0.0;
    for (var i = -16; i <= 16; i++) {
        let weight = bell(f32(i) / 16.0);
        sum += weight * src_at(uv + f32(i) * step_uv).r;
        total += weight;
    }
    return vec4f(sum / total);
}
fn across(uv: vec2f) -> vec4f {
    return scatter(uv, vec2f(1.0, 0.0));
}
fn down(uv: vec2f) -> vec4f {
    return scatter(uv, vec2f(0.0, 1.0));
}
fn add(uv: vec2f) -> vec4f {
    let c = orig_at(uv);
    let spread = max(src_at(uv).r - light_of(c) - 0.0005, 0.0);
    if spread == 0.0 || v.amount == 0.0 || v.radius == 0.0 {
        return c;
    }
    return lit(c, spread * v.tint.rgb * v.tint.a * v.amount * 0.45);
}
