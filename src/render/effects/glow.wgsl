// Light adds up as light does: squared is close enough to that, and lets bright spots shine further than grey ones.
fn bright(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let p = pure(c);
    let top = max(p.r, max(p.g, p.b));
    let k = smoothstep(v.above - 0.15, v.above + 0.15, top) * c.a;
    return vec4f(p * p * k, k);
}
fn line(uv: vec2f, way: vec2f) -> vec4f {
    let r = max(px(v.radius), 0.01);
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
fn add(uv: vec2f) -> vec4f {
    let c = orig_at(uv);
    let light = src_at(uv).rgb * v.tint.rgb * v.tint.a * v.amount * 1.4;
    // what is bright already gets little, or a sky would turn into a white hole
    let rgb = sqrt(max(c.rgb * c.rgb + light * (1.0 - 0.85 * c.rgb * c.rgb), vec3f(0.0)));
    // over nothing the light itself is what one sees
    let a = clamp(max(c.a, max(rgb.r, max(rgb.g, rgb.b))), 0.0, 1.0);
    return vec4f(min(rgb, vec3f(a)) + dither(uv) * a, a);
}
