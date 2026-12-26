fn turned(uv: vec2f, x: f32) -> vec4f {
    let c = square(point(v.centre));
    // a little closer on the way, so less of the mirrored edge comes in
    let p = (square(uv) - c) / (1.0 + 0.35 * middle());
    let whole = -radians(v.angle);
    let gone = tiled(unsquare(rotated(p, whole * x) + c));
    let into = tiled(unsquare(rotated(p, whole * (x - 1.0)) + c));
    return cross(old_at(gone), new_at(into), smoothstep(0.4, 0.6, now()));
}
fn spin(uv: vec2f) -> vec4f {
    let far = v.blur * 0.22 * middle();
    if far < 0.0005 {
        return turned(uv, now());
    }
    var sum = vec4f(0.0);
    for (var i = 0; i < 32; i++) {
        sum += turned(uv, now() + far * ((f32(i) + 0.5 + shake(uv)) / 32.0 - 0.5));
    }
    return sum / 32.0;
}
