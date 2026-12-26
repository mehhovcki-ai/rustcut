// Like a mist filter on the lens: light spreads far and thins out slowly, which one gaussian blur can not do.
fn bright(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let p = pure(c);
    let k = smoothstep(v.above - 0.25, v.above + 0.35, max(p.r, max(p.g, p.b))) * c.a;
    return vec4f(p * p * k, k);
}
fn gather(uv: vec2f) -> vec4f {
    let r = px(v.radius);
    var sum = vec4f(0.0);
    var all = 0.0;
    for (var i = 0; i < 64; i++) {
        // more looks close by, and they count more
        let x = (f32(i) + 0.5) / 64.0;
        let a = f32(i) * 2.3999632;
        let k = x / (0.02 + x * x) * (1.0 - x);
        sum += src_at(uv + to_uv(vec2f(cos(a), sin(a)) * x * r)) * k;
        all += k;
    }
    return sum / all;
}
fn fill(uv: vec2f) -> vec4f {
    let r = px(v.radius) * 0.16;
    var sum = src_at(uv);
    for (var i = 0; i < 12; i++) {
        let a = f32(i) * 2.3999632;
        sum += src_at(uv + to_uv(vec2f(cos(a), sin(a)) * sqrt((f32(i) + 0.5) / 12.0) * r));
    }
    return sum / 13.0;
}
fn add(uv: vec2f) -> vec4f {
    let c = orig_at(uv);
    let warm = mix(vec3f(1.0), vec3f(1.0, 0.72, 0.42), v.warm);
    let light = src_at(uv).rgb * warm * v.amount * 1.6;
    let p = pure(c);
    let rgb = sqrt(p * p + light * (1.0 - 0.75 * p * p) + v.haze * (0.004 * warm + 0.35 * light));
    return vec4f((burnt(rgb) + dither(uv)) * c.a, c.a);
}
