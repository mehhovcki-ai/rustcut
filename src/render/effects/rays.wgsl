fn bright(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let p = pure(c);
    let k = smoothstep(v.above - 0.15, v.above + 0.2, max(p.r, max(p.g, p.b))) * c.a;
    return vec4f(p * p * k, 1.0);
}
// Light that comes from the point: what lies on the way there, in steps of growing length.
fn towards_it(uv: vec2f, long: f32) -> vec4f {
    let p = seen_from(uv, v.centre);
    var sum = vec3f(0.0);
    var all = 0.0;
    for (var i = 0; i < 16; i++) {
        let x = f32(i) / 16.0;
        let k = 1.0 - x * 0.8;
        sum += src_at(from_there(p * (1.0 - long * x), v.centre)).rgb * k;
        all += k;
    }
    return vec4f(sum / all, 1.0);
}
fn first(uv: vec2f) -> vec4f {
    return towards_it(uv, v.long * 0.95 / 16.0);
}
fn second(uv: vec2f) -> vec4f {
    return towards_it(uv, v.long * 0.95);
}
fn add(uv: vec2f) -> vec4f {
    let c = orig_at(uv);
    let p = seen_from(uv, v.centre);
    // single beams that wander slowly
    let a = atan2(p.y, p.x) * 7.0;
    let beams = noise(vec2f(a, e.time * 0.35), 41u) * 0.6 + noise(vec2f(a * 2.7, 9.0 - e.time * 0.5), 42u) * 0.4;
    let k = mix(1.0, 0.25 + 1.5 * beams, v.beams);
    let light = src_at(uv).rgb * v.tint.rgb * v.tint.a * v.amount * 2.6 * k;
    let q = pure(c);
    let rgb = sqrt(q * q + light * (1.0 - 0.7 * q * q));
    return vec4f((burnt(rgb) + dither(uv)) * c.a, c.a);
}
