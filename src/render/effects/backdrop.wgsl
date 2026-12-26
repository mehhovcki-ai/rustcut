fn line(uv: vec2f, way: vec2f) -> vec4f {
    let r = px(v.radius);
    if r < 0.01 {
        return src_at(uv);
    }
    var sum = vec4f(0.0);
    var all = 0.0;
    for (var i = -16; i <= 16; i++) {
        let x = f32(i) / 16.0;
        let k = bell(x);
        sum += src_at(uv + to_uv(way * x * r)) * k;
        all += k;
    }
    return sum / all;
}
fn across(uv: vec2f) -> vec4f {
    return line(uv, vec2f(1.0, 0.0));
}
fn down(uv: vec2f) -> vec4f {
    return line(uv, vec2f(0.0, 1.0));
}
fn done(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let l = luma(c.rgb);
    let rgb = max(l + (c.rgb - l) * (1.0 + v.vivid), vec3f(0.0)) * (1.0 - v.dark);
    return vec4f(min(rgb, vec3f(c.a)) + dither(uv) * c.a, c.a);
}
