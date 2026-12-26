// distance to the closest line of a row of them, one every 1
fn row(x: f32) -> f32 {
    return abs(x - round(x));
}
fn made(uv: vec2f) -> vec4f {
    let size = max(v.size, 0.004);
    let t = e.time * v.speed;
    var a = 0.0;
    if v.shape == 4u {
        // an even number of rays, so they meet
        let n = max(round(1.2 / size), 1.0);
        let q = spun(spot(uv), v.angle + t * 60.0);
        let x = atan2(q.y, q.x) / 6.2831853 * n;
        a = cover((row(x) - v.thick * 0.5) / n * 6.2831853 * length(q));
        // in the middle all of them are smaller than a pixel
        a = mix(v.thick, a, clamp(length(q) * e.unit / n, 0.0, 1.0));
    } else {
        let p = spun(spot(uv), v.angle) / size - vec2f(t, 0.0);
        switch v.shape {
            case 1u: { a = cover((length(p - round(p)) - v.thick * 0.5) * size); }
            case 2u: { a = cover((row(p.x) - v.thick * 0.5) * size); }
            case 3u: {
                let far = 0.5 - vec2f(row(p.x), row(p.y));
                let i = vec2i(floor(p + 0.5));
                let edge = min(far.x, far.y) * size;
                a = select(cover(edge), 1.0 - cover(edge), ((i.x + i.y) & 1) == 0);
            }
            // half a step aside, or lines would lie right on the edge of the canvas
            default: { a = cover((min(row(p.x + 0.5), row(p.y + 0.5)) - v.thick * 0.5) * size); }
        }
    }
    let top = ink(v.colour, a);
    return over(top, ink(v.ground, 1.0));
}
