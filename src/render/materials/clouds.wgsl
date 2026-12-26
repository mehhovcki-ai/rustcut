fn made(uv: vec2f) -> vec4f {
    let t = e.time * v.speed * 0.12 + v.variation * 17.0;
    let size = max(v.size, 0.05);
    let wide = span();
    let p = spot(uv);
    let q = p * 1.1 / size;
    let bend = vec2f(noise(q + vec2f(t, 3.0), 1u) + 0.4 * noise(q * 2.1 - t, 2u), noise(q - vec2f(1.0, t), 3u) + 0.4 * noise(q * 2.1 + t, 4u)) - 0.7;
    let at = p + bend * 0.55 * size;
    var all = array(v.one, v.two, v.three, v.four);
    var sum = vec4f(0.0);
    var weight = 0.0;
    for (var i = 0; i < 4; i++) {
        let k = f32(i);
        // each of them wanders around in its own part of the canvas
        let home = vec2f(cos(k * 1.5708 + 0.6 + t * 0.35), sin(k * 1.5708 + 0.6 + t * 0.35)) * 0.34;
        let own = 0.16 * vec2f(sin(t * (1.0 + 0.23 * k) + k * 2.0), cos(t * (1.3 - 0.17 * k) + k));
        let d = (at - (home + own) * wide) / (size * sqrt(wide.x * wide.y));
        let w = exp(-9.0 * dot(d, d)) + 1e-6;
        sum += to_lab(all[i]) * w;
        weight += w;
    }
    let c = from_lab(sum / weight);
    return ink(vec4f(clamp(c.rgb + dither(uv), vec3f(0.0), vec3f(1.0)), c.a), 1.0);
}
