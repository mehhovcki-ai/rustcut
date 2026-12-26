fn made(uv: vec2f) -> vec4f {
    let p = spot(uv);
    let n = u32(max(floor(e.time * v.rate + 0.001), 0.0));
    let salt = n * 16u;
    let size = max(max(v.size, 0.0005), 1.0 / e.unit);
    // sets draw line by line, so the dots are longer than high
    let i = vec2i(floor(p / vec2f(size * 1.5, size)));
    let own = vec3f(random(i, salt), random(i, salt + 1u), random(i, salt + 2u));
    var c = mix(vec3f(own.x), own, v.colour);
    c = c * c * 0.9 + 0.08;
    let roll = noise(vec2f(p.y * 2.5 + e.time * 1.3, 0.5), 7u) * 0.6 + noise(vec2f(p.y * 9.0 - e.time * 4.0, 3.5), 8u) * 0.4;
    c *= 1.0 + v.lines * (roll - 0.55) * 1.6;
    // now and then a bright line tears through
    let line = random(vec2i(0, i.y), salt + 3u);
    c += step(1.0 - 0.012 * v.lines, line) * own.x * 0.5;
    return vec4f(clamp(c, vec3f(0.0), vec3f(1.0)), 1.0);
}
