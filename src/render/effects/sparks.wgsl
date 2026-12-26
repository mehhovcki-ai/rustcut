fn sparks(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let p = seen_from(uv, vec2f(0.0));
    var light = vec3f(0.0);
    for (var i = 0; i < 9; i++) {
        let near = f32(i) / 8.0;
        let cell = (0.09 + 0.22 * near) * (0.5 + v.size);
        let rise = v.speed * (0.16 + 0.30 * near);
        var q = p + vec2f(-v.wind * rise * e.time, rise * e.time);
        // hot air swirls them about
        let swirl = vec2f(noise(q * 2.2 + e.time * 0.3, 241u), noise(q * 2.2 + 30.0, 242u)) - 0.5;
        q += swirl * 0.16 * (0.5 + near);
        let g = rotated(q, 0.2 + f32(i) * 0.7) / cell;
        let at = vec2i(floor(g));
        let salt = 250u + u32(i) * 8u;
        // more of them at the bottom, where the fire is
        let there = v.amount * mix(1.0, smoothstep(-0.55, 0.5, p.y), 0.75);
        if random(at, salt) > there * 0.85 {
            continue;
        }
        let mid = 0.25 + 0.5 * vec2f(random(at, salt + 1u), random(at, salt + 2u));
        // drawn out along their way
        let way = normalize(rotated(vec2f(v.wind * 0.8 + swirl.x * 2.0, -1.0), 0.2 + f32(i) * 0.7));
        let o = fract(g) - mid;
        let along = dot(o, way);
        let side = dot(o, vec2f(-way.y, way.x));
        let r = 0.016 + 0.022 * random(at, salt + 3u);
        let d = sqrt(side * side + pow(along / (1.6 + 1.6 * near), 2.0)) / r;
        // each one glows up and dies down
        let life = random(at, salt + 4u);
        let beat = 0.5 + 0.5 * sin(e.time * (2.0 + 5.0 * life) + life * 40.0);
        let k = 0.25 + 0.75 * beat;
        let hot = mix(v.colour.rgb, vec3f(1.0, 0.95, 0.75), 0.75 * exp(-d * d));
        light += hot * (exp(-d * d * 1.4) * 1.7 + 0.13 * exp(-d * 0.55) * smoothstep(9.0, 4.0, d)) * k;
    }
    let done = lit(c, light * v.colour.a);
    return done;
}
