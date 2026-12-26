fn paper(i: u32) -> vec3f {
    if v.kind == 1u {
        // gold, light and dark
        return mix(vec3f(0.98, 0.80, 0.36), vec3f(0.80, 0.55, 0.16), f32(i % 3u) * 0.5);
    }
    if v.kind == 2u {
        return v.colour.rgb;
    }
    switch i % 6u {
        case 0u: { return vec3f(0.95, 0.23, 0.32); }
        case 1u: { return vec3f(1.00, 0.76, 0.18); }
        case 2u: { return vec3f(0.16, 0.66, 0.88); }
        case 3u: { return vec3f(0.31, 0.77, 0.44); }
        case 4u: { return vec3f(0.60, 0.36, 0.86); }
        default: { return vec3f(0.98, 0.50, 0.70); }
    }
}
fn confetti(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let p = seen_from(uv, vec2f(0.0));
    var out = c;
    for (var i = 0; i < 9; i++) {
        let near = f32(i) / 8.0;
        let cell = (0.10 + 0.13 * near) * (0.4 + 1.2 * v.size);
        let salt = 400u + u32(i) * 16u;
        let column = i32(floor((p.x - v.wind * e.time * 0.12) / cell));
        let own = random(vec2i(column, 0), salt);
        let fall = v.speed * (0.20 + 0.17 * near) * (0.8 + 0.4 * own);
        let q = vec2f((p.x - v.wind * e.time * 0.12) / cell, (p.y - fall * e.time) / cell + own * 30.0);
        let at = vec2i(column, i32(floor(q.y)));
        if random(at, salt + 1u) > v.amount * 0.75 {
            continue;
        }
        let a = random(at, salt + 2u);
        let b = random(at, salt + 3u);
        // it sways and tumbles while it falls
        let sway = sin(e.time * (1.6 + 1.5 * a) + b * 6.28) * 0.12;
        let o = fract(q) - vec2f(0.5 + sway + (a - 0.5) * 0.2, 0.5 + (b - 0.5) * 0.25);
        let spin = e.time * (b - 0.5) * 5.0 + a * 6.28;
        let flip = cos(e.time * (3.0 + 4.0 * b) + a * 20.0);
        let g = rotated(o, spin);
        let size = vec2f(0.115, 0.075) * (0.75 + 0.5 * random(at, salt + 4u));
        var d = 0.0;
        let thin = max(abs(flip), 0.06);
        if a > 0.8 {
            d = (length(vec2f(g.x, g.y / thin)) - size.y) * thin;
        } else {
            d = max(abs(g.x) - size.x, abs(g.y) - size.y * thin);
        }
        let fine = 1.0 / (cell * e.unit);
        let k = clamp(0.5 - d / max(fine, mix(0.0, 0.02, near)), 0.0, 1.0);
        // one side is in the light, and a flash when it faces us
        let shine = 0.62 + 0.38 * flip + 0.55 * pow(max(flip, 0.0), 14.0);
        let ink = min(paper(hash(u32(at.x * 7 + at.y * 13 + i))) * shine, vec3f(1.0));
        out = vec4f(mix(out.rgb, ink * c.a, k), c.a);
    }
    return out;
}
