fn made(uv: vec2f) -> vec4f {
    let p = spot(uv) - v.centre * span();
    let done = clamp(v.done, 0.0, 1.0);
    let thick = max(v.thick, 0.001);
    var all = 0.0;
    var full = 0.0;
    if v.shape == 0u {
        let half = vec2f(max(v.size * span().x, thick), thick) * 0.5;
        all = cover(soft_box(p, half, thick * 0.5));
        // the round end moves along with it, so the beginning is not a sliver
        let long = thick + (half.x * 2.0 - thick) * done;
        full = cover(soft_box(p - vec2f(long * 0.5 - half.x, 0.0), vec2f(long, thick) * 0.5, thick * 0.5)) * step(1e-4, done);
    } else {
        let r = max(v.size * min(span().x, 1.0) - thick, 0.001) * 0.5;
        all = cover(abs(length(p) - r) - thick * 0.5);
        full = all * step(0.9999, done);
        if done > 1e-4 && done < 0.9999 {
            full = cover(bow(p, vec2f(0.0), r, done * 180.0 - 90.0, done * 180.0) - thick * 0.5);
        }
    }
    let rest = ink(v.ground, all);
    // the same edge for both, or the ground would shine through at it
    return mix(rest, ink(v.colour, 1.0), full);
}
