// how far a point is outside of a shape that is 1 large, about in the same measure everywhere
fn outside(q: vec2f) -> f32 {
    switch v.shape {
        case 1u: {
            // the heart of Inigo Quilez' list of distances, moved so that it grows from its middle
            let p = vec2f(abs(q.x), 0.62 - q.y * 1.05) * 0.92;
            if p.y + p.x > 1.0 {
                return length(p - vec2f(0.25, 0.75)) - sqrt(2.0) / 4.0;
            }
            let a = p - vec2f(0.0, 1.0);
            let b = p - 0.5 * max(p.x + p.y, 0.0);
            return sqrt(min(dot(a, a), dot(b, b))) * sign(p.x - p.y);
        }
        case 2u: {
            // a star with five points
            let turn = 6.2831853 / 5.0;
            let a = atan2(q.x, -q.y);
            let s = abs(a - turn * round(a / turn));
            let p = length(q) * vec2f(cos(s), sin(s));
            // the line from a point to the corner between two of them
            let tip = vec2f(1.0, 0.0);
            let dent = 0.45 * vec2f(cos(turn / 2.0), sin(turn / 2.0));
            let along = normalize(dent - tip);
            return dot(p - tip, vec2f(along.y, -along.x));
        }
        case 3u: { return (abs(q.x) + abs(q.y) - 1.0) * 0.70710678; }
        case 4u: { return max(abs(q.x) * e.size.y / e.size.x, abs(q.y)) - 0.5; }
        default: { return length(q) - 0.5; }
    }
}
fn cut_out(uv: vec2f) -> vec4f {
    let far = length(vec2f(e.size.x / e.size.y, 1.0)) * 1.05;
    let closes = v.way == 1u;
    let x = select(now(), 1.0 - now(), closes);
    let a = radians(v.turn) * (1.0 - x);
    let p = square(uv) - square(point(v.centre));
    let q = vec2f(p.x * cos(a) + p.y * sin(a), p.y * cos(a) - p.x * sin(a));
    // a star and a heart have to grow further until nothing of the old picture is left
    var need = far;
    switch v.shape {
        case 1u: { need = far * 1.3; }
        case 2u: { need = far * 1.12; }
        case 3u: { need = far * 0.85; }
        case 4u: { need = 1.05; }
        default: {}
    }
    let from_middle = 1.0 + 2.0 * length(square(point(v.centre)));
    let size = max(x * need * from_middle, 1e-4);
    let soft = max(v.soft * 0.35, 1.0 / e.size.y);
    let line = v.line * smoothstep(0.0, 0.08, x);
    let d = outside(q / size) * size + soft * 0.5 - (soft + line) * x;
    let k = clamp(0.5 - d / soft, 0.0, 1.0);
    var under = old_at(uv);
    var top = new_at(uv);
    if closes {
        under = new_at(uv);
        top = old_at(uv);
    }
    // the line lies around the shape
    let ring = clamp(0.5 - (d - line) / soft, 0.0, 1.0) * step(1e-5, line) * v.colour.a;
    return cross(over(vec4f(v.colour.rgb, 1.0) * ring, under), top, k);
}
