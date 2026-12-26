// how much of the blur there is at a place: nothing in the sharp band, all of it far from it
fn amount(uv: vec2f) -> f32 {
    let p = seen_from(uv, v.centre);
    let way = towards(v.angle);
    let far = abs(dot(p, vec2f(-way.y, way.x)));
    return smoothstep(v.width * 0.5, v.width * 0.5 + max(v.soft, 0.01), far);
}
fn line(uv: vec2f, way: vec2f) -> vec4f {
    let r = px(v.radius) * amount(uv);
    if r < 0.01 {
        return src_at(uv);
    }
    var sum = vec4f(0.0);
    var all = 0.0;
    for (var i = -16; i <= 16; i++) {
        let x = f32(i) / 16.0;
        let k = bell(x);
        let c = src_at(uv + to_uv(way * x * r));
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
    // the blurred one is a small picture, so the sharp band comes from the real one
    let c = mix(orig_at(uv), src_at(uv), smoothstep(0.0, 0.2, amount(uv)));
    // a model has stronger colours than the world
    let p = pure(c);
    let l = luma(p);
    let bold = clamp(l + (p - l) * (1.0 + v.vivid * 1.2), vec3f(0.0), vec3f(1.0));
    let round = mix(bold, bold * bold * (3.0 - 2.0 * bold), v.vivid * 0.7);
    return vec4f(round * c.a + dither(uv) * c.a, c.a);
}
