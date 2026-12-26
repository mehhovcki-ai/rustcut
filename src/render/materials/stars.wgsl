fn made(uv: vec2f) -> vec4f {
    let p = spot(uv);
    let salt = u32(v.variation) * 64u;
    var light = 0.0;
    // Sheets of stars one behind the other. They come closer, and start over far away while nobody sees them.
    for (var layer = 0u; layer < 8u; layer++) {
        let way = f32(layer) / 8.0 + e.time * v.speed * 0.09;
        let deep = fract(way);
        let round = u32(floor(way));
        let near = select(mix(7.0, 0.35, deep), 7.0 / (1.0 + deep * 6.0), v.speed == 0.0);
        let q = p * near * 2.2;
        let i = vec2i(floor(q));
        let seen = select(smoothstep(0.0, 0.35, deep) * smoothstep(1.0, 0.9, deep), 1.0, v.speed == 0.0);
        for (var y = -1; y <= 1; y++) {
            for (var x = -1; x <= 1; x++) {
                let at = i + vec2i(x, y);
                let s = salt + layer * 8u + round * 977u;
                if random(at, s) > v.amount {
                    continue;
                }
                let c = vec2f(at) + vec2f(random(at, s + 1u), random(at, s + 2u));
                let d = length(q - c) / (near * 2.2);
                // most of them are faint, few are bright
                let own = pow(random(at, s + 3u), 4.0);
                let r = (0.0009 + 0.0016 * own) * v.size * select(mix(0.6, 1.8, deep), 1.0, v.speed == 0.0);
                let blink = 0.8 + 0.2 * sin(e.time * (1.5 + 3.0 * own) + random(at, s + 4u) * 6.28);
                // smaller than a pixel they get darker instead
                let small = min(r * e.unit / 0.6, 1.0);
                let wide = max(r, 0.6 / e.unit);
                let core = clamp((wide - d) * e.unit + 0.5, 0.0, 1.0) * small * small;
                let glow = own * 0.35 * exp(-d / (r * 3.0));
                light += (core * (0.35 + 0.65 * own) + glow) * blink * seen;
            }
        }
    }
    return shine(v.colour.rgb * v.colour.a * light, ink(v.ground, 1.0));
}
