// The colours of a pixel without its brightness are a place on a plane, with grey in the middle. How far it lies towards the
// place of the screen, less how far it is beside the way there, is how much of the screen is in it.
// Half skin and half green is no colour of the screen any more. So the same is asked again, going out from the colours
// that surely stay and are close by: from there it is half way.

fn plane(c: vec3f) -> vec2f {
    let y = luma(c);
    return vec2f((c.b - y) / 1.8556, (c.r - y) / 1.5748);
}
fn colour(y: f32, p: vec2f) -> vec3f {
    return vec3f(y + 1.5748 * p.y, y - 0.187324 * p.x - 0.468124 * p.y, y + 1.8556 * p.x);
}
// 0 at `start` and 1 for the screen itself, `narrow` says how much other colours count against it
fn screen_in(p: vec2f, start: vec2f, narrow: f32) -> f32 {
    let s = plane(v.colour.rgb) - start;
    let far = max(length(s), 1e-3);
    let way = s / far;
    let q = p - start;
    return (dot(q, way) - abs(q.x * way.y - q.y * way.x) * narrow) / far;
}
fn gone(p: vec2f, start: vec2f, sure: f32) -> f32 {
    let all = mix(1.0, 0.24, v.strength);
    let least = v.edge * 0.5 * all + sure;
    return clamp((screen_in(p, start, 1.8 * pow(0.1, v.tolerance)) - least) / (all - least), 0.0, 1.0);
}
// colour is stored coarser than brightness and full of small errors
fn calm(uv: vec2f) -> vec2f {
    let d = (0.5 + 0.0005 * e.unit * f32(textureDimensions(orig).y) / e.size.y) / vec2f(textureDimensions(orig));
    return plane(pure(orig_at(uv + d) + orig_at(uv - d) + orig_at(uv + vec2f(d.x, -d.y)) + orig_at(uv + vec2f(-d.x, d.y))));
}

// how much stays, whether it does for sure, and its colour
fn first(uv: vec2f) -> vec4f {
    let p = calm(uv);
    let m = 1.0 - gone(p, vec2f(0.0), 0.0);
    let sure = smoothstep(0.9, 1.0, m) * (1.0 - clamp(screen_in(p, vec2f(0.0), 0.0) * 6.0, 0.0, 1.0));
    return vec4f(m, sure, p * sure);
}
fn spread(uv: vec2f, way: vec2f) -> vec4f {
    var sum = vec4f(0.0);
    var all = 0.0;
    for (var i = -16; i <= 16; i++) {
        let k = bell(f32(i) / 17.0);
        sum += k * src_at(uv + to_uv(way * f32(i) / 16.0 * px(0.06)));
        all += k;
    }
    return sum / all;
}
fn across(uv: vec2f) -> vec4f {
    return spread(uv, vec2f(1.0, 0.0));
}
fn down(uv: vec2f) -> vec4f {
    return spread(uv, vec2f(0.0, 1.0));
}

// what stays, and how close the edge is
fn again(uv: vec2f) -> vec4f {
    let near = src_at(uv);
    let p = calm(uv);
    let close = smoothstep(0.02, 0.1, near.g) * (1.0 - smoothstep(0.75, 0.95, near.r));
    let inside = near.ba / max(near.g, 1e-4) * close;
    // white next to something red is greener than red and stays all the same, so the second look has to be surer
    return vec4f(1.0 - gone(p, inside, 0.12 * close), close, 0.0, 1.0);
}

// the edge moves by taking the least or the most around
fn thin(uv: vec2f) -> vec4f {
    var m = src_at(uv);
    if v.shrink != 0.0 {
        for (var i = 0; i < 48; i++) {
            let s = src_at(uv + to_uv(flower(i, 48.0) * px(abs(v.shrink)))).r;
            m.r = select(max(m.r, s), min(m.r, s), v.shrink > 0.0);
        }
    }
    return m;
}
fn flower(i: i32, n: f32) -> vec2f {
    let a = f32(i) * 2.3999632;
    return sqrt((f32(i) + 0.5) / n) * vec2f(cos(a), sin(a));
}

fn cut_out(uv: vec2f) -> vec4f {
    var m = src_at(uv);
    let c = orig_at(uv);
    if v.soft > 0.0 {
        var all = 1.0;
        for (var i = 0; i < 48; i++) {
            let at = flower(i, 48.0);
            let k = bell(length(at));
            m.r += k * src_at(uv + to_uv(at * px(v.soft))).r;
            all += k;
        }
        m.r /= all;
    }
    let a = m.r * c.a;
    if v.view == 1u {
        return vec4f(vec3f(a), 1.0);
    }
    // take out what shines through, not only make it transparent
    var left = clamp(c.rgb - (1.0 - m.r) * v.colour.rgb * c.a, vec3f(0.0), vec3f(a));
    // And the light of the screen that fell on what stays. Further inside only what has the very colour of the screen counts,
    // there is green in yellow too.
    let p = plane(left);
    let more = max(screen_in(p, vec2f(0.0), mix(0.6, 0.0, m.g)), 0.0);
    left = clamp(colour(luma(left), p - plane(v.colour.rgb) * more), vec3f(0.0), vec3f(a));
    return vec4f(mix(c.rgb * m.r, left, v.spill), a);
}
