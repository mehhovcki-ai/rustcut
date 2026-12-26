// Specks that float in the light, some far out of focus.
fn dust(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let p = seen_from(uv, vec2f(0.0));
    var light = 0.0;
    for (var i = 0; i < 9; i++) {
        let near = f32(i) / 8.0;
        let cell = (0.09 + 0.30 * near * near) * (0.5 + v.size);
        let salt = 560u + u32(i) * 8u;
        let t = e.time * v.speed;
        let drift = vec2f(sin(f32(i) * 2.4), cos(f32(i) * 1.7) - 0.5) * 0.018 * t * (0.5 + near);
        let air = vec2f(noise(p * 1.3 + vec2f(t * 0.11, f32(i)), salt), noise(p * 1.3 + vec2f(9.0, t * 0.1), salt + 1u)) - 0.5;
        let q = rotated(p + drift + air * 0.12, f32(i) * 0.61) / cell;
        let at = vec2i(floor(q));
        if random(at, salt + 2u) > v.amount * 0.8 {
            continue;
        }
        let blur = random(at, salt + 3u) * near;
        let r = mix(0.012, 0.024, random(at, salt + 4u)) * (1.0 + 4.0 * blur);
        let mid = vec2f(random(at, salt + 5u), random(at, salt + 6u)) * (1.0 - 4.0 * r) + 2.0 * r;
        let d = length(fract(q) - mid) / r;
        // they turn, so they light up and go dark
        let glint = 0.35 + 0.65 * pow(0.5 + 0.5 * sin(t * (0.6 + 1.6 * random(at, salt + 7u)) + 40.0 * random(at, salt + 5u)), 2.0);
        // sharp ones are small dots, soft ones discs with a faint edge
        let point_like = exp(-d * d * 1.6);
        let disc = smoothstep(1.05, 0.8, d) * (0.22 + 0.10 * d * d);
        light += mix(point_like, disc, smoothstep(0.15, 0.45, blur)) * glint;
    }
    return lit(c, v.colour.rgb * light * v.colour.a * 0.8);
}
