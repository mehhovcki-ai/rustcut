fn made(uv: vec2f) -> vec4f {
    let p = spot(uv);
    let salt = u32(v.variation) * 64u;
    var light = vec3f(0.0);
    // Sheets of stars one behind the other. They come closer, and start over far away while nobody sees them.
    for (var layer = 0u; layer < 8u; layer++) {
        let way = f32(layer) / 8.0 + e.time * v.speed * 0.09;
        let deep = fract(way);
        let round = u32(floor(way));
        let near = select(mix(7.0, 0.35, deep), 7.0 / (1.0 + deep * 6.0), v.speed == 0.0);
        let dense = near * 3.6;
        let q = p * dense;
        let i = vec2i(floor(q));
        let seen = select(smoothstep(0.0, 0.35, deep) * smoothstep(1.0, 0.9, deep), 1.0, v.speed == 0.0);
        // one for each square, far enough from its edge that the squares around it never matter
        let at = i;
        let s = salt + layer * 8u + round * 977u;
        if random(at, s) > v.amount {
            continue;
        }
        let c = vec2f(at) + 0.16 + 0.68 * vec2f(random(at, s + 1u), random(at, s + 2u));
        // the ones that fly past leave a trace away from the middle
        let off = (q - c) / dense;
        let away = normalize(c + 1e-4);
        let long = min(0.02 * v.speed * length(c) / dense, 0.13 / dense);
        let d = length(vec2f(max(abs(dot(off, away)) - long, 0.0), dot(off, vec2f(-away.y, away.x))));
        // most of them are faint, few are bright
        let own = pow(random(at, s + 3u), 4.0);
        let r = (0.001 + 0.002 * own) * v.size * select(mix(0.6, 1.8, deep), 1.0, v.speed == 0.0);
        let blink = 0.8 + 0.2 * sin(e.time * (1.5 + 3.0 * own) + random(at, s + 4u) * 6.28);
        // smaller than a pixel they get darker instead
        let small = min(r * e.unit / 0.6, 1.0);
        let wide = max(r, 0.6 / e.unit);
        let core = clamp((wide - d) * e.unit + 0.5, 0.0, 1.0) * small * small;
        let glow = own * 0.35 * exp(-d / (r * 3.0)) * smoothstep(0.16, 0.08, d * dense);
        let tint = mix(vec3f(1.0, 0.86, 0.72), vec3f(0.78, 0.88, 1.0), random(at, s + 5u));
        light += tint * (core * (0.45 + 0.55 * own) + glow) * blink * seen;
    }
    // faint clouds between them
    light += vec3f(0.75, 0.85, 1.0) * 0.09 * smoothstep(0.42, 0.85, fog(p * 1.7 + 3.0, salt + 63u)) + dither(uv);
    return shine(v.colour.rgb * v.colour.a * light, ink(v.ground, 1.0));
}
