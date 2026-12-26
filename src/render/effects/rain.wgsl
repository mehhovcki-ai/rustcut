fn rain(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let slant = v.wind * 0.45;
    let p = rotated(seen_from(uv, vec2f(0.0)), slant);
    var light = 0.0;
    for (var i = 0; i < 12; i++) {
        let near = f32(i) / 11.0;
        let wide = 0.012 + 0.05 * near * near;
        let long = (0.16 + 0.75 * near) * (0.5 + v.length);
        let column = i32(floor(p.x / wide));
        // every column has a speed of its own, so no rows show
        let own = random(vec2i(column, i), 211u);
        let y = p.y / long - e.time * v.speed * (1.6 + 1.5 * near) * (0.85 + 0.3 * own) / long + own * 50.0;
        let at = vec2i(column, i32(floor(y)));
        if random(at, 212u + u32(i)) > v.amount * 0.6 {
            continue;
        }
        let x = fract(p.x / wide) - 0.25 - 0.5 * random(at, 230u + u32(i));
        // thin as a drop, but never thinner than a pixel, then it is paler
        let thin = 0.0007 + 0.0011 * near;
        let drawn = max(thin, 0.6 / e.unit);
        let across = exp(-pow(x * wide / drawn, 2.0)) * thin / drawn;
        let t = fract(y);
        let along = smoothstep(0.0, 0.55, t) * smoothstep(1.0, 0.93, t);
        light += across * along * mix(0.5, 1.0, near);
    }
    // a lit drop shows more in front of something dark, and rain takes some light and colour from what is behind it
    let q = pure(c);
    let grey = mix(q, vec3f(luma(q)), 0.25 * v.dim) * (1.0 - 0.22 * v.dim);
    let k = clamp(light * v.colour.a * 0.62, 0.0, 1.0);
    return vec4f(mix(grey, max(v.colour.rgb, grey), k) * c.a, c.a);
}
