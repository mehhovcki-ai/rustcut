// The camera is torn around: the old picture flies past again and again, every other time as a mirror image so there is no
// seam, and in the middle, where nothing can be made out, it becomes the new one.
fn row(uv: vec2f, x: f32) -> vec4f {
    let at = tiled(uv - way_of(v.way) * round(v.far) * 2.0 * x);
    return cross(old_at(at), new_at(at), smoothstep(0.4, 0.6, now()));
}
fn whip(uv: vec2f) -> vec4f {
    let far = v.blur * 0.2 * middle();
    if far < 0.0002 {
        return row(uv, now());
    }
    var sum = vec4f(0.0);
    for (var i = 0; i < 48; i++) {
        sum += row(uv, now() + far * ((f32(i) + 0.5 + shake(uv)) / 48.0 - 0.5));
    }
    return sum / 48.0;
}
