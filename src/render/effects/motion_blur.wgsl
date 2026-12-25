// a short line of samples and then a long one of those make 256
fn line(uv: vec2f, long: f32) -> vec4f {
    let way = towards(v.angle) * long;
    var sum = vec4f(0.0);
    for (var i = 0; i < 16; i++) {
        sum += src_at(uv + to_uv(way * ((f32(i) + 0.5) / 16.0 - 0.5)));
    }
    return sum / 16.0;
}
fn fine(uv: vec2f) -> vec4f {
    return line(uv, px(v.length) / 16.0);
}
fn wide(uv: vec2f) -> vec4f {
    return line(uv, px(v.length));
}
