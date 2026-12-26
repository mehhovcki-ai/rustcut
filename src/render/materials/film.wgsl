fn made(uv: vec2f) -> vec4f {
    let p = spot(uv);
    // it changes a few times per second, as the pictures of a film do
    let n = u32(max(floor(e.time * v.rate + 0.001), 0.0));
    let salt = u32(v.variation) * 4096u + n * 32u;
    var dark = 0.0;
    var bright = 0.0;

    if v.dust > 0.0 {
        let cell = 0.17;
        // the four closest squares, nothing reaches further
        let near = vec2i(floor(p / cell - 0.5));
        for (var y = 0; y <= 1; y++) {
            for (var x = 0; x <= 1; x++) {
                let at = near + vec2i(x, y);
                if random(at, salt) > v.dust * 0.32 {
                    continue;
                }
                let c = (vec2f(at) + 0.2 + 0.6 * vec2f(random(at, salt + 1u), random(at, salt + 2u))) * cell;
                let q = spun(p - c, random(at, salt + 3u) * 360.0);
                let own = random(at, salt + 4u);
                var a = 0.0;
                if own > 0.75 {
                    // a hair
                    let long = 0.012 + 0.03 * random(at, salt + 5u);
                    let bend = (random(at, salt + 6u) - 0.5) * 50.0;
                    a = cover(abs(q.y - bend * q.x * q.x) - 0.0007) * smoothstep(long, long * 0.8, abs(q.x)) * 0.8;
                } else {
                    // a grain, never quite round
                    let r = 0.0012 + 0.005 * own * own * own * 2.4;
                    let rough = 1.0 + 0.7 * (noise(q / r * 0.9 + own * 40.0, salt + 7u) - 0.5);
                    a = cover((length(q * vec2f(1.0, 1.5)) - r * rough) * 0.7);
                }
                if random(at, salt + 8u) > 0.45 {
                    dark = max(dark, a * 0.85);
                } else {
                    bright = max(bright, a * 0.8);
                }
            }
        }
    }
    if v.scratches > 0.0 {
        // each stays for some pictures and trembles
        for (var i = 0; i < 5; i++) {
            let stay = 5u + u32(i) * 3u;
            let s = u32(v.variation) * 4096u + (n / stay) * 131u + u32(i) * 17u;
            let at = vec2i(i, 0);
            if random(at, s + 1u) > v.scratches * 0.6 {
                continue;
            }
            let x = (random(at, s + 2u) - 0.5) * span().x + (random(at, salt + 9u) - 0.5) * 0.003;
            let bent = (noise(vec2f(p.y * 3.0, f32(i)), s + 3u) - 0.5) * 0.006;
            let broken = smoothstep(0.3, 0.55, noise(vec2f(p.y * 6.0 + f32(n) * 3.0, f32(i) * 7.0), s + 4u));
            let a = cover(abs(p.x - x - bent) - 0.0005) * broken * (0.25 + 0.45 * random(at, s + 5u));
            if random(at, s + 6u) > 0.4 {
                bright = max(bright, a);
            } else {
                dark = max(dark, a);
            }
        }
    }
    let grain = (noise(p * 380.0, salt + 10u) - 0.5) * 0.7 + (random(vec2i(floor(p * 700.0)), salt + 11u) - 0.5) * 0.4;
    let light = grain * v.grain * 0.45 + (random(vec2i(0, 0), salt + 12u) - 0.55) * v.flicker * 0.22;
    bright = max(bright, max(light, 0.0));
    let edge = smoothstep(0.45, 1.1, length((uv - 0.5) * 1.4142)) * v.edges * 0.75;
    dark = 1.0 - (1.0 - dark) * (1.0 - max(-light, 0.0)) * (1.0 - edge);
    return vec4f(vec3f(bright), 1.0 - (1.0 - bright) * (1.0 - dark));
}
