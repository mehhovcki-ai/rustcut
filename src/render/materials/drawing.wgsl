// Shape and path layers share their fill, outline and clockwise trim controls.
// The fill stays in place while the outline draws on. Crossing zero wraps the stroke.
fn drawn(p: vec2f, half: vec2f, d: f32, along: f32, closed: bool) -> vec4f {
    let trim = select(along >= v.begin || along <= v.end_at, along >= v.begin && along <= v.end_at, v.begin < v.end_at);
    var line = vec4f(0.0);
    if v.weight > 0.0 && trim && v.begin != v.end_at {
        line = ink(v.stroke, cover(abs(d) - v.weight * 0.5));
    }
    if !closed || v.paint == 3u || d > 1.0 / e.unit {
        return line;
    }
    var c = v.colour;
    if v.paint == 1u || v.paint == 2u {
        let way = towards(v.angle);
        let safe = max(half, vec2f(1e-5));
        let linear = dot(p, way) * 0.5 / dot(abs(way), safe) + 0.5;
        let pos = select(linear, length(p / safe), v.paint == 2u);
        c = from_lab(mix(to_lab(c), to_lab(v.second), clamp(pos, 0.0, 1.0)));
    }
    return over(line, ink(c, cover(d)));
}
