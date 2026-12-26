// After effects/header.wgsl, in front of every transition. It gets the finished pictures of both sides, as big as the
// canvas and clear where nothing is. All of `Env` works here, only `e.mix`, `e.last` and masks mean nothing.
//
// `src_at` is what the pass before made. In the first pass it is the picture of kinds that ask for one, `e.solid` is 1 when
// there is one. Otherwise it is the old side.

// how far it is from 0 to 1, eased. Curves that overshoot leave that range.
fn now() -> f32 {
    return e.turn.x;
}
// the same by the clock
fn clock() -> f32 {
    return e.turn.y;
}
// 0 at both ends and 1 in the middle. Passes with `by(name, length)` count on `length * middle()`.
fn middle() -> f32 {
    return e.turn.z;
}

// the side that goes and the one that comes. Outside of the canvas their edge goes on.
fn old_at(uv: vec2f) -> vec4f {
    return textureSampleLevel(orig, smp, uv, 0.0);
}
fn new_at(uv: vec2f) -> vec4f {
    return textureSampleLevel(mask, smp, uv, 0.0);
}
// 1 on the canvas and 0 outside of it, `k` is how much bigger the picture is drawn
fn inside(uv: vec2f, k: f32) -> f32 {
    let d = min(uv, 1.0 - uv) * e.size * k;
    return clamp(min(d.x, d.y) + 0.5, 0.0, 1.0);
}
// The way of a value with the directions, one canvas long.
fn way_of(i: u32) -> vec2f {
    let side = select(-1.0, 1.0, (i & 1u) == 1u);
    switch i {
        case 0u, 1u: { return vec2f(side, 0.0); }
        case 2u, 3u: { return vec2f(0.0, side); }
        case 4u, 5u: { return vec2f(side, -1.0); }
        default: { return vec2f(side, 1.0); }
    }
}
// both sides at the same place, `k` of the new one
fn cross(a: vec4f, b: vec4f, k: f32) -> vec4f {
    return mix(a, b, clamp(k, 0.0, 1.0));
}

// The same from another place on each side. A long blur asks often, so it only looks at the side that shows.
fn cross_at(a: vec2f, b: vec2f, k: f32) -> vec4f {
    if k <= 0.0 {
        return old_at(a);
    }
    if k >= 1.0 {
        return new_at(b);
    }
    return mix(old_at(a), new_at(b), k);
}
// The same as `cross`, or with `stay` the new one laid over the old one, which stays whole to the end. One only sees a difference where the
// new picture does not cover the canvas. That is how it was before 0.3, projects from then ask for it.
fn cross_or_lay(a: vec4f, b: vec4f, k: f32, stay: u32) -> vec4f {
    if stay == 1u {
        return over(b * clamp(k, 0.0, 1.0), a);
    }
    return cross(a, b, k);
}

// Goes on outside of the canvas as in a mirror, so nothing that swings or turns shows a bare edge.
fn tiled(uv: vec2f) -> vec2f {
    return 1.0 - abs(uv - 2.0 * floor(uv / 2.0) - 1.0);
}
// uv to something square: the middle is 0, the upper and lower edge are at 0.5
fn square(uv: vec2f) -> vec2f {
    return (uv - 0.5) * vec2f(e.size.x / e.size.y, 1.0);
}
fn unsquare(p: vec2f) -> vec2f {
    return p / vec2f(e.size.x / e.size.y, 1.0) + 0.5;
}
