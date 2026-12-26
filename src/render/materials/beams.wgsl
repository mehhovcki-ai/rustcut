fn made(uv: vec2f) -> vec4f {
    let salt = u32(v.variation) * 8u;
    let p = spot(uv) - v.centre * span();
    let far = length(p);
    let way = p / max(far, 1e-4);
    let t = e.time * v.speed * 0.12;
    // noise along a circle, so it has no seam wherever the light comes from
    let q = way * 9.0 / max(v.size, 0.05);
    let wide = noise(q + t, salt) * 0.6 + noise(q * 2.3 - t * 1.7, salt + 1u) * 0.4;
    let thin = noise(q * 5.0 + t * 2.0, salt + 2u);
    let rays = smoothstep(0.28, 0.8, wide) * (0.65 + 0.35 * thin);
    let reach = max(v.reach, 0.01) * length(span());
    let fade = exp(-1.6 * far / reach) * 1.5;
    // dust in the air
    let air = 0.85 + 0.3 * (fog(p * 2.0 + vec2f(t * 1.5, t), salt + 3u) - 0.5);
    let a = clamp((rays + 0.15 + 0.5 * exp(-far * 5.0)) * fade * air * v.strength + dither(uv), 0.0, 1.0);
    // light is added to what is there, as paint it would look like fog
    return ink(v.colour, a) * vec4f(1.0, 1.0, 1.0, 0.5);
}
