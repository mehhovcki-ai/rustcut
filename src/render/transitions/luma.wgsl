// What is dark in the picture turns first. Without a picture one of these patterns.
fn pattern(uv: vec2f) -> f32 {
    let p = square(uv) / (0.12 + v.size);
    switch v.kind {
        case 1u: {
            // strokes of a wide brush, one after the other
            let row = floor((p.y + p.x * 0.12) * 3.0);
            let wild = noise(vec2f(p.x * 2.5, p.y * 40.0), 3u) * 0.16 + noise(vec2f(p.x * 9.0, p.y * 90.0), 4u) * 0.05;
            let wide = floor(3.0 * (0.5 / (0.12 + v.size) + 0.15)) + 1.0;
            let forth = select(1.0 - uv.x, uv.x, (i32(row) & 1) == 0);
            return ((row + wide) / (2.0 * wide + 1.0)) * 0.72 + forth * 0.18 + wild * 0.5;
        }
        case 2u: {
            // blinds
            return fract(p.x * 1.6 + 64.0) * 0.86 + uv.x * 0.14;
        }
        case 3u: {
            // dots of a print that grow, from one side to the other
            let q = p * 6.0;
            let r = vec2f(q.x + q.y, q.y - q.x) * 0.70710678;
            return length(fract(r) - 0.5) * 0.75 + uv.x * 0.45;
        }
        case 4u: {
            // a spiral
            let a = atan2(p.y, p.x) / 6.2831853;
            let r = length(square(uv)) / length(vec2f(e.size.x / e.size.y, 1.0)) * 2.0;
            let turns = 1.0 / (0.12 + v.size);
            return (floor(r * turns - a) + a + 1.0) / (turns + 2.0) + r * 0.05;
        }
        default: {
            // ink that spreads: the clouds are bent by other clouds, which makes the fine fingers
            let bend = vec2f(clouds(p * 2.0, 5u), clouds(p * 2.0 + 31.0, 6u)) - 0.5;
            let far = length(square(uv)) / length(vec2f(e.size.x / e.size.y, 1.0)) * 2.0;
            return clamp((clouds(p * 2.2 + bend * 2.4, 7u) - 0.27) * 1.9, 0.0, 1.0) * 0.8 + far * 0.2;
        }
    }
}
fn luma_wipe(uv: vec2f) -> vec4f {
    var at = pattern(uv);
    if e.solid == 1u {
        at = luma(textureSampleLevel(src, smp, uv, 0.0).rgb);
    }
    at = clamp(at, 0.0, 1.0);
    if v.other == 1u {
        at = 1.0 - at;
    }
    let soft = max(v.soft * 0.6, 0.012);
    let k = clamp((now() * (1.0 + soft) - at) / soft, 0.0, 1.0);
    return cross(old_at(uv), new_at(uv), k);
}
