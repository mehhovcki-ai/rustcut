fn both(uv: vec2f) -> vec4f {
    return cross(old_at(uv), new_at(uv), smoothstep(0.25, 0.75, now()));
}
fn line(uv: vec2f, way: vec2f) -> vec4f {
    let r = px(v.radius) * middle();
    if r < 0.01 {
        return src_at(uv);
    }
    var sum = vec4f(0.0);
    var all = 0.0;
    for (var i = -16; i <= 16; i++) {
        let x = f32(i) / 16.0;
        let k = bell(x);
        let c = src_at(uv + to_uv(way * x * r));
        // squared, bright spots stay bright as they do out of focus
        sum += vec4f(c.rgb * c.rgb, c.a) * k;
        all += k;
    }
    return vec4f(sqrt(sum.rgb / all), sum.a / all);
}
fn across(uv: vec2f) -> vec4f {
    return line(uv, vec2f(1.0, 0.0));
}
fn down(uv: vec2f) -> vec4f {
    return line(uv, vec2f(0.0, 1.0));
}
fn done(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    return vec4f(c.rgb + dither(uv) * c.a * middle(), c.a);
}
