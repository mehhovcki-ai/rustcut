// The old picture is a sheet of paper that is rolled off the new one. `f` is where the sheet leaves the table, and behind it
// stands a roll of radius `r`. Lengths are in canvas heights, `t` counts along the way the sheet goes.
fn page(uv: vec2f) -> vec4f {
    let w = normalize(way_of(v.way) * vec2f(e.size.x / e.size.y, 1.0) * select(vec2f(1.0), vec2f(1.0, 0.6), v.way > 3u));
    let half = 0.5 * vec2f(e.size.x / e.size.y, 1.0);
    let low = -dot(abs(w), half);
    let r = 0.03 + v.curl * 0.35;
    let f = mix(low, -low + r * 1.6, clamp(now(), 0.0, 1.0));
    let p = square(uv);
    let t = dot(p, w);
    let a = asin(clamp((f - t) / r, 0.0, 1.0));
    // the place on the sheet that is on top here: its back, over the roll or already lying flat again
    let back = select(f - 3.14159265 * r - (t - f), f - r * (3.14159265 - a), t < f);
    let on_back = unsquare(p + w * (back - t));
    let on_front = unsquare(p + w * select(0.0, f - r * a - t, t < f));

    // the new picture lies in the shadow of the roll
    let near = max(f - r - t, 0.0);
    var c = new_at(uv);
    c = vec4f(c.rgb * (1.0 - 0.45 * exp(-near / r * 1.3) * smoothstep(0.0, 0.05, now())), c.a);
    // the edge of the roll
    let roll = clamp((t - f + r) * e.size.y + 0.5, 0.0, 1.0);
    if roll > 0.0 {
        var sheet = old_at(on_front) * inside(on_front, 1.0);
        if t < f {
            sheet = vec4f(sheet.rgb * (1.0 - 0.35 * sin(a)), sheet.a);
        } else {
            // and the part that still lies flat in that of the piece above it
            let edge = f - 3.14159265 * r - low;
            sheet = vec4f(sheet.rgb * (1.0 - 0.4 * exp(-max(t - f - max(edge, 0.0), 0.0) / r * 2.0)), sheet.a);
        }
        c = over(sheet * roll, c);
        let paper = old_at(on_back) * inside(on_back, 1.0);
        // the back is white paper through which one can guess the picture, bright where it turns to the light
        let round = select(1.0, 0.62 + 0.38 * sin(a * 0.5 + 0.9), t < f);
        let shine = select(0.0, 0.14 * exp(-pow((a - 0.75) * 3.0, 2.0)), t < f);
        let white = mix(vec3f(luma(pure(paper))), pure(paper), 0.5) * 0.28 + 0.66;
        c = over(vec4f((white * round + shine) * paper.a, paper.a) * roll, c);
    }
    return c;
}
