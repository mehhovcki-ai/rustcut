fn line(uv: vec2f, way: vec2f) -> vec4f {
    let r = px(v.soft);
    if r < 0.01 {
        return src_at(uv);
    }
    var sum = 0.0;
    var all = 0.0;
    for (var i = -16; i <= 16; i++) {
        let x = f32(i) / 16.0;
        let k = bell(x);
        sum += src_at(uv + to_uv(way * x * r)).a * k;
        all += k;
    }
    return vec4f(sum / all);
}
fn across(uv: vec2f) -> vec4f {
    return line(uv, vec2f(1.0, 0.0));
}
fn down(uv: vec2f) -> vec4f {
    return line(uv, vec2f(0.0, 1.0));
}
fn under(uv: vec2f) -> vec4f {
    let a = src_at(uv - to_uv(towards(v.angle) * px(v.distance))).a * v.colour.a;
    let dark = vec4f(v.colour.rgb * a, a);
    if v.alone == 1u {
        return dark;
    }
    return over(orig_at(uv), dark);
}
