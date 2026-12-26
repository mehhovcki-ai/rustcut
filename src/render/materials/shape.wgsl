// How far along a rounded rectangle the closest point lies. Start at the top and walk clockwise.
fn around_box(p: vec2f, half: vec2f, r: f32) -> f32 {
    let side = half - r;
    let arc = r * 1.57079633;
    let quarter = side.x + side.y + arc;
    let q = abs(p) - side;
    var dist = abs(p.x);
    if all(q > vec2f(0.0)) {
        dist = side.x + r * atan2(q.x, q.y);
    } else if q.x > q.y {
        dist = quarter - abs(p.y);
    }
    let t = dist / (quarter * 4.0);
    let right = select(t, 0.5 - t, p.y > 0.0);
    return select(right, 1.0 - right, p.x < 0.0);
}

// Fold a regular polygon or star into half of one point, then measure one straight edge.
fn around_star(p: vec2f, radius: f32, inside: f32, sides: f32) -> vec2f {
    let part = 3.14159265 / sides;
    let angle = atan2(p.x, -p.y);
    let whole = round(angle / (2.0 * part));
    let half = angle - whole * (2.0 * part);
    let q = length(p) * vec2f(sin(abs(half)), cos(half));
    let a = vec2f(0.0, radius);
    let b = vec2f(sin(part), cos(part)) * inside;
    let along = clamp(dot(q - a, b - a) / max(dot(b - a, b - a), 1e-12), 0.0, 1.0);
    let side = dot(q - a, vec2f(a.y - b.y, b.x));
    let d = length(q - mix(a, b, along)) * sign(side);
    return vec2f(d, fract((whole + 0.5 * sign(half) * along) / sides));
}

// Open strokes keep rounded caps as they grow. The arrow head travels with the end.
fn pointer(p: vec2f, start: vec2f, finish_at: vec2f) -> vec4f {
    let a = mix(start, finish_at, v.begin);
    let b = mix(start, finish_at, v.end_at);
    let len = length(b - a);
    if len < 1e-5 || v.weight <= 0.0 {
        return vec4f(0.0);
    }
    var d = soft_line(p, a, b);
    if v.shape == 5u {
        let way = (b - a) / len;
        let head = min(len * 0.65, v.head);
        let base = b - head * way;
        let wing = head * 0.67 * vec2f(-way.y, way.x);
        d = min(d, min(soft_line(p, b, base - wing), soft_line(p, b, base + wing)));
    }
    return ink(v.stroke, cover(d - 0.5 * v.weight));
}

fn made(uv: vec2f) -> vec4f {
    if v.shape >= 4u {
        return pointer(spot(uv), v.tail * span(), v.tip * span());
    }
    let p = spot(uv) - v.centre * span();
    let unit = min(span().x, span().y);
    let size = select(vec2f(unit), span(), v.frame_size == 1u);
    let half = max(vec2f(v.wide, v.high) * size * 0.5, vec2f(1e-5));
    if v.shape == 0u {
        let r = min(half.x, half.y) * v.rounded;
        return drawn(p, half, soft_box(p, half, r), around_box(p, half, r), true);
    }
    if v.shape == 1u {
        let q = p / half;
        let l = length(q);
        let d = (l - 1.0) * l / max(length(q / half), 1e-8);
        let along = fract(atan2(q.x, -q.y) / 6.2831853);
        return drawn(p, half, select(d, -min(half.x, half.y), l < 1e-5), along, true);
    }
    let sides = clamp(round(v.sides), 3.0, 32.0);
    let r = max(v.diameter * unit * 0.5, 1e-5);
    let inside = select(cos(3.14159265 / sides), max(v.inner, 0.01), v.shape == 3u);
    let edge = around_star(p, r, r * inside, sides);
    return drawn(p, vec2f(r), edge.x, edge.y, true);
}
