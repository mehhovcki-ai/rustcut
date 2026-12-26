fn tape(uv: vec2f) -> vec4f {
    // the tape has some 240 lines, everything happens in whole ones
    let lines = 240.0;
    let y = (uv.y - e.rect.y) / (e.rect.w - e.rect.y);
    let row = i32(floor(y * lines));
    let beat = u32(e.frame);
    let wide = e.rect.z - e.rect.x;
    // lines do not start at exactly the same place
    var by = (noise(vec2f(y * 9.0, e.time * 7.0), 91u) - 0.5) * 0.004 + (random(vec2i(row, 0), beat) - 0.5) * 0.0016;
    by *= v.wear;
    // a band where the head loses its track wanders through
    let band = fract(e.time * 0.11 + 0.2 * noise(vec2f(e.time * 0.5, 2.0), 92u)) * 1.4 - 0.2;
    let lost = exp(-pow((y - band) * 22.0, 2.0)) * v.tracking;
    by += lost * (noise(vec2f(y * 60.0, e.time * 30.0), 93u) - 0.35) * 0.09;
    // and at the lower edge the heads change over
    let change = smoothstep(0.972, 0.99, y) * v.tracking;
    by += change * (0.03 + 0.03 * noise(vec2f(y * 200.0, e.time * 20.0), 94u));
    let at = vec2f(uv.x + by * wide, uv.y);

    // brightness is a little soft with a ghost to its right, colour is very soft and comes late
    let d = to_uv(vec2f(px(0.0018), 0.0));
    let c = src_at(fold(at));
    let near = (src_at(fold(at - d)) + src_at(fold(at + d))) * 0.5;
    var l = luma(pure(c)) * 0.55 + luma(pure(near)) * 0.45;
    l += (l - luma(pure(src_at(fold(at - d * 4.0))))) * 0.22 * v.wear;
    var tint = vec3f(0.0);
    let bleed = to_uv(vec2f(px(0.004 + 0.022 * v.bleed), px(0.002 * v.bleed)));
    for (var i = 0; i < 12; i++) {
        let q = pure(src_at(fold(at + bleed * vec2f((f32(i) + 0.5) / 12.0 * 1.6 - 1.2, 1.0))));
        tint += q - luma(q);
    }
    tint /= 12.0;
    // cheap tape: less contrast, a cast of its own, red that shouts
    var rgb = l * 0.92 + 0.035 + tint * vec3f(1.2, 1.0, 1.1) * mix(1.0, 0.9, v.wear);
    rgb = mix(rgb, rgb * vec3f(1.02, 0.99, 1.03) + vec3f(0.012, 0.0, 0.02), v.wear);

    let speck = (random(vec2i(i32(uv.x * e.size.x / max(px(0.0028), 1.0)), row), beat * 3u + 5u) - 0.5) * 0.17;
    rgb += speck * v.noise * (0.6 + lost * 2.0);
    // white streaks where the coating is gone
    let streak = random(vec2i(row, 7), beat * 5u + 1u);
    let part = noise(vec2f(uv.x * 26.0 + streak * 90.0, streak * 50.0), beat);
    rgb += step(1.0 - 0.012 * v.noise - lost * 0.35 - change * 0.3, streak) * smoothstep(0.62, 0.8, part) * 0.65;
    rgb *= 1.0 - 0.07 * v.wear * (0.5 + 0.5 * cos(y * lines * 6.2831853)) * smoothstep(1.5, 3.0, wide * 0.0 + (e.rect.w - e.rect.y) * e.size.y / lines);
    return vec4f(clamp(rgb, vec3f(0.0), vec3f(1.0)) * c.a, c.a);
}
