// The place in the picture that comes to `p`, with the four corners where the user put them (Heckbert's square to quad,
// solved backwards). z is not above 0 where nothing is.
fn back(p: vec2f) -> vec3f {
    let a = v.top_left;
    let b = v.top_right;
    let c = v.low_right;
    let d = v.low_left;
    let one = b - c;
    let two = d - c;
    let sum = a - b + c - d;
    let det = one.x * two.y - two.x * one.y;
    if abs(det) < 1e-7 {
        return vec3f(0.0);
    }
    let g = (sum.x * two.y - two.x * sum.y) / det;
    let h = (one.x * sum.y - sum.x * one.y) / det;
    let x = b - a + g * b;
    let y = d - a + h * d;
    // rows of the way there: x.x y.x a.x / x.y y.y a.y / g h 1
    let u = (y.y - a.y * h) * p.x + (a.x * h - y.x) * p.y + (y.x * a.y - a.x * y.y);
    let w = (a.y * g - x.y) * p.x + (x.x - a.x * g) * p.y + (a.x * x.y - x.x * a.y);
    let z = (x.y * h - y.y * g) * p.x + (y.x * g - x.x * h) * p.y + (x.x * y.y - y.x * x.y);
    let turn = sign(x.x * y.y - y.x * x.y);
    return vec3f(u / z, w / z, z * turn);
}
fn pin(uv: vec2f) -> vec4f {
    let size = e.all.zw - e.all.xy;
    let p = (uv - e.all.xy) / size - 0.5;
    let step = 1.0 / (e.size * size);
    let q = back(p);
    if q.z <= 0.0 {
        return vec4f(0.0);
    }
    let across = back(p + vec2f(step.x, 0.0)).xy - q.xy;
    let down = back(p + vec2f(0.0, step.y)).xy - q.xy;
    let wide = max(vec2f(length(vec2f(across.x, down.x)), length(vec2f(across.y, down.y))), vec2f(1e-6));
    let edge = min(q.xy, 1.0 - q.xy) / wide;
    let k = clamp(min(edge.x, edge.y) + 0.5, 0.0, 1.0);
    var sum = vec4f(0.0);
    for (var i = 0; i < 9; i++) {
        let o = (vec2f(f32(i % 3), f32(i / 3)) - 1.0) / 3.0;
        sum += src_at(e.all.xy + clamp(q.xy + across * o.x + down * o.y, vec2f(0.0), vec2f(1.0)) * size);
    }
    return sum / 9.0 * k;
}
