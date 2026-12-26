fn made(uv: vec2f) -> vec4f {
    let p = spot(uv);
    let salt = u32(v.variation) * 64u;
    let t = e.time * v.speed;
    var light = vec3f(0.0);
    // far ones are small and sharp, near ones large and faint
    for (var layer = 0u; layer < 4u; layer++) {
        let near = f32(layer) / 3.0;
        let most = max(v.size, 0.005) * mix(0.45, 1.0, near);
        let cell = most * 1.25;
        let q = p + vec2f(sin(t * 0.13 + f32(layer)) * 0.04, t * mix(0.006, 0.022, near));
        // the four closest squares, none of them reaches further
        let i = vec2i(floor(q / cell - 0.5));
        for (var y = 0; y <= 1; y++) {
            for (var x = 0; x <= 1; x++) {
                let at = i + vec2i(x, y);
                let s = salt + layer * 8u;
                if random(at, s) > v.amount * mix(0.75, 0.4, near) {
                    continue;
                }
                let own = random(at, s + 1u);
                let r = most * 0.5 * (0.55 + 0.45 * own);
                let c = (vec2f(at) + 0.5 + (vec2f(random(at, s + 2u), random(at, s + 3u)) - 0.5) * 0.8) * cell;
                let d = length(q - c) - r;
                let edge = mix(0.004, 0.02, near) * most * 8.0;
                let disc = smoothstep(edge, -edge, d) * (0.72 + 0.28 * smoothstep(-r * 0.7, 0.0, d));
                let blink = 0.65 + 0.35 * sin(t * (0.5 + own) + random(at, s + 4u) * 6.28);
                let colour = mix(v.one, v.two, smoothstep(0.3, 0.7, random(at, s + 5u)));
                light = 1.0 - (1.0 - light) * (1.0 - colour.rgb * colour.a * disc * blink * v.strength * mix(0.85, 0.4, near));
            }
        }
    }
    // the ground is a little lighter where most of them are
    let ground = v.ground.rgb * (1.0 + 0.9 * smoothstep(0.9, 0.0, length((uv - vec2f(0.5, 0.65)) * vec2f(1.0, 1.2)))) + dither(uv);
    return shine(light, ink(vec4f(clamp(ground, vec3f(0.0), vec3f(1.0)), v.ground.a), 1.0));
}
