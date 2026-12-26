fn pushed(uv: vec2f) -> vec4f {
    let w = way_of(v.way);
    let gone = uv - w * now();
    let into = gone + w;
    return over(new_at(into) * inside(into, 1.0), old_at(gone) * inside(gone, 1.0));
}
fn push(uv: vec2f) -> vec4f {
    if v.blur <= 0.0 {
        return pushed(uv);
    }
    let far = way_of(v.way) * v.blur * 0.3 * middle();
    var sum = vec4f(0.0);
    for (var i = 0; i < 32; i++) {
        sum += pushed(uv + far * ((f32(i) + 0.5 + shake(uv)) / 32.0 - 0.5));
    }
    return sum / 32.0;
}
