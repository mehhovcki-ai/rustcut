fn made(uv: vec2f) -> vec4f {
    let small = min(span().x, 1.0);
    let n = u32(max(floor(e.time * 18.0 + 0.001), 0.0));
    let salt = n * 32u;
    // the film does not run quite still
    let shake = (vec2f(random(vec2i(1, 0), salt), random(vec2i(2, 0), salt)) - 0.5) * 0.004 * v.worn;
    let p = (spot(uv) + select(shake, vec2f(0.0), v.style == 1u)) / small;
    let px = 1.0 / small;
    let gone = floor(e.time + 0.001);
    let left = i32(max(v.start - gone, 0.0));
    let part = select(0.0, fract(e.time + 0.001), left > 0);

    let two = left > 9;
    let high = select(0.42, 0.34, two);
    let q = p / high;
    var d = 9.0;
    if two {
        d = min(digit(q + vec2f(0.36, 0.0), left / 10, v.face), digit(q - vec2f(0.36, 0.0), left % 10, v.face));
    } else {
        d = digit(q, left, v.face);
    }
    let numeral = cover((d - 0.075) * high * small);
    if v.style == 1u {
        let edge = cover((abs(length(p) - 0.42) - 0.014) * small);
        let sweep_d = bow(p, vec2f(0.0), 0.42, 90.0 + part * 180.0, 180.0 * (1.0 - part));
        let sweep = select(0.0, cover((sweep_d - 0.014) * small), left > 0);
        let front = ink(v.colour, max(numeral, max(sweep, edge * 0.22)));
        return over(front, ink(v.ground, 1.0));
    }

    let r = length(p);
    var a = atan2(p.x, -p.y) / 6.2831853;
    a = select(a, a + 1.0, a < 0.0);
    // where the hand was already
    let away = (part - a) * 6.2831853 * r * small;
    let swept = select(0.0, clamp(away * e.unit + 0.5, 0.0, 1.0), part > 0.0);
    var c = mix(v.ground, vec4f(mix(v.ground.rgb, v.colour.rgb, 0.3), v.ground.a), swept);
    let line = 0.0028;
    var ink_of = cover((min(abs(p.x), abs(p.y)) - line * 0.6) * small);
    ink_of = max(ink_of, cover((abs(r - 0.4) - line * 1.6) * small));
    ink_of = max(ink_of, cover((abs(r - 0.355) - line * 1.6) * small));
    if left > 0 {
        let hand = vec2f(sin(part * 6.2831853), -cos(part * 6.2831853));
        ink_of = max(ink_of, cover((soft_line(p, vec2f(0.0), hand * 3.0) - line) * small));
    }
    c = mix(c, v.colour, ink_of);

    c = mix(c, v.colour, numeral);

    // specks and grain of a print that was shown often
    if v.worn > 0.0 {
        let o = spot(uv);
        let i = vec2i(floor(o / 0.12));
        let at = (vec2f(i) + 0.2 + 0.6 * vec2f(random(i, salt + 1u), random(i, salt + 2u))) * 0.12;
        let own = random(i, salt + 3u);
        let speck = cover((length((o - at) * vec2f(1.0, 1.4)) - 0.004 * own) * 0.8) * step(random(i, salt + 4u), 0.25 * v.worn);
        c = mix(c, select(v.colour, vec4f(1.0), own > 0.6), speck * 0.8);
        let x = (random(vec2i(i32(n / 7u), 0), 3u) - 0.5) * span().x;
        c = mix(c, vec4f(1.0), cover(abs(o.x - x) - 0.0005) * 0.5 * v.worn * step(random(vec2i(i32(n / 7u), 0), 4u), 0.7));
        let light = (noise(o * 400.0, salt + 5u) - 0.5) * 0.2 + (random(vec2i(3, 0), salt) - 0.5) * 0.06;
        let edge = 0.25 * smoothstep(0.5, 1.1, length((uv - 0.5) * 1.4142));
        c = vec4f(clamp(c.rgb * (1.0 + (light - edge) * v.worn), vec3f(0.0), vec3f(1.0)), c.a);
    }
    return ink(c, 1.0);
}
