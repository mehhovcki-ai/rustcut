// 1 where it hides
fn covered(uv: vec2f) -> f32 {
    let p = rotated(seen_from(uv, v.centre), -radians(v.turn));
    let half = max(vec2f(v.width, v.height) * 0.5, vec2f(0.001));
    var d = 0.0;
    if v.shape == 0u {
        // about the distance to an ellipse
        let k = length(p / half);
        d = k * (k - 1.0) / max(length(p / (half * half)), 1e-4);
    } else {
        let r = min(half.x, half.y) * 0.12;
        let q = abs(p) - half + r;
        d = length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - r;
    }
    let soft = max(v.soft * min(half.x, half.y), 1.0 / e.unit);
    // the softness lies outside, what is inside stays hidden
    let k = smoothstep(1.0, 0.0, d / soft);
    return select(k, 1.0 - k, v.other == 1u);
}
fn line(uv: vec2f, way: vec2f) -> vec4f {
    let r = px(v.strength);
    if v.kind != 0u {
        return src_at(uv);
    }
    var sum = vec4f(0.0);
    var all = 0.0;
    for (var i = -16; i <= 16; i++) {
        let x = f32(i) / 16.0;
        let k = bell(x);
        sum += src_at(uv + to_uv(way * x * r)) * k;
        all += k;
    }
    return sum / all;
}
fn across(uv: vec2f) -> vec4f {
    return line(uv, vec2f(1.0, 0.0));
}
fn down(uv: vec2f) -> vec4f {
    return line(uv, vec2f(0.0, 1.0));
}
fn hide(uv: vec2f) -> vec4f {
    let c = orig_at(uv);
    let k = covered(uv);
    if k <= 0.0 {
        return c;
    }
    var over_it = src_at(uv);
    if v.kind == 1u {
        // squares that move along with the area, else they flicker while it follows a face
        let s = v.strength * 0.8;
        let q = (floor(seen_from(uv, v.centre) / s) + 0.5) * s;
        over_it = vec4f(0.0);
        for (var i = 0; i < 16; i++) {
            let o = (vec2f(f32(i & 3), f32(i >> 2u)) + 0.5) / 4.0 - 0.5;
            over_it += src_at(from_there(q + o * s, v.centre)) / 16.0;
        }
    }
    if v.kind == 2u {
        over_it = vec4f(v.colour.rgb, 1.0) * v.colour.a + c * (1.0 - v.colour.a);
    }
    return mix(c, over_it, k);
}
