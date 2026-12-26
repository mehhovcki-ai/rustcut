fn smoke(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let p = seen_from(uv, vec2f(0.0));
    let t = e.time * v.speed;
    let q = p / (0.25 + v.size * 1.1) + vec2f(-v.wind * t * 0.5, t * 0.32);
    // clouds that are bent by clouds that are bent by clouds
    let one = vec2f(clouds(q * 1.2 + t * 0.05, 331u), clouds(q * 1.2 + 11.0, 332u)) - 0.5;
    let two = vec2f(clouds(q * 1.6 + one * 2.6 + vec2f(3.0, t * 0.12), 333u), clouds(q * 1.6 + one * 2.6 + 23.0, 334u)) - 0.5;
    let thick = clouds(q + two * 2.2, 335u);
    // it stands on the ground and thins out above
    let ground = smoothstep(0.5 - v.height * 1.25, 0.6, p.y + (one.x) * 0.5);
    let k = clamp(smoothstep(0.42 - 0.3 * v.amount, 1.02 - 0.3 * v.amount, thick) * 1.5, 0.0, 1.0) * ground * v.colour.a * min(v.amount * 1.6, 1.0);
    // lit from above: where it gets thinner upwards it is bright
    let above = clouds(q + two * 2.2 - vec2f(0.0, 0.16), 335u);
    let shade = clamp(0.8 + (thick - above) * 1.7, 0.5, 1.12);
    let rgb = min(v.colour.rgb * shade, vec3f(1.0));
    return vec4f(mix(c.rgb, rgb * c.a, k * 0.92) + dither(uv) * c.a, c.a);
}
