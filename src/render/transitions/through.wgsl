// Flies into the old picture and comes out of the new one. Both keep growing at the same pace, so it is one movement.
fn at_scale(uv: vec2f, move_by: f32) -> vec4f {
    let c = point(v.centre);
    let grow = select(1.0, -1.0, v.way == 1u) * log(v.scale);
    let x = clamp(now(), -0.2, 1.2) + move_by;
    let gone = tiled((uv - c) * exp(-grow * x) + c);
    let into = tiled((uv - c) * exp(-grow * (x - 1.0)) + c);
    return cross(old_at(gone), new_at(into), smoothstep(0.42, 0.58, now()));
}
fn reach() -> f32 {
    return v.blur * 0.35 * middle() * middle();
}
fn fine(uv: vec2f) -> vec4f {
    if reach() < 0.0005 {
        return at_scale(uv, 0.0);
    }
    var sum = vec4f(0.0);
    for (var i = 0; i < 12; i++) {
        sum += at_scale(uv, reach() * (f32(i) + 0.5 + shake(uv)) / 12.0 / 12.0);
    }
    return sum / 12.0;
}
// the long way in steps as long as the first pass is blurred, only towards the middle where there is something to see
fn far(uv: vec2f) -> vec4f {
    if reach() < 0.0005 {
        return src_at(uv);
    }
    let c = point(v.centre);
    var sum = vec4f(0.0);
    for (var i = 0; i < 12; i++) {
        sum += src_at((uv - c) * exp(-log(v.scale) * reach() * f32(i) / 12.0) + c);
    }
    return sum / 12.0;
}
