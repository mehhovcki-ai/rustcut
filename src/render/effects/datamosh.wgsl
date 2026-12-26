// A video whose whole pictures got lost: blocks keep what they showed and are only dragged along by what moves in them.
// Started at the oldest picture and gone through all of them up to now, so any frame comes out the same in any order.
fn grey(c: vec4f) -> f32 {
    return luma(c.rgb);
}
fn older(uv: vec2f) -> vec4f {
    let c = textureSampleLevel(mask, smp, uv, 0.0);
    if e.turn.x >= e.turn.y {
        return c;
    }
    let s = v.size * e.unit;
    let cell = floor((uv - e.all.xy) * e.size / s);
    let mid = e.all.xy + (cell + 0.5) * s / e.size;
    // which way did this block move: least squares over 5 by 5 places (Lucas and Kanade)
    var xx = 0.0;
    var xy = 0.0;
    var yy = 0.0;
    var xt = 0.0;
    var yt = 0.0;
    var change = 0.0;
    let d = s / 5.0;
    let dx = vec2f(d, 0.0) / e.size;
    let dy = vec2f(0.0, d) / e.size;
    for (var i = 0; i < 25; i++) {
        let at = mid + (vec2f(f32(i % 5), f32(i / 5)) - 2.0) * d / e.size;
        let now = textureSampleLevel(mask, smp, at, 0.0);
        let was = textureSampleLevel(src, smp, at, 0.0);
        let x = grey(textureSampleLevel(mask, smp, at + dx, 0.0)) - grey(textureSampleLevel(mask, smp, at - dx, 0.0));
        let y = grey(textureSampleLevel(mask, smp, at + dy, 0.0)) - grey(textureSampleLevel(mask, smp, at - dy, 0.0));
        let t = grey(now) - grey(was);
        xx += x * x;
        xy += x * y;
        yy += y * y;
        xt += x * t;
        yt += y * t;
        change += abs(t);
    }
    let det = (xx + 0.002) * (yy + 0.002) - xy * xy;
    let move_by = -vec2f((yy + 0.002) * xt - xy * yt, (xx + 0.002) * yt - xy * xt) / det * 2.0 * d;
    let far = clamp(move_by, vec2f(-s), vec2f(s)) * v.drag * 1.5;
    // now and then a block gets through, and one where nothing happens has nothing to lose
    let frame = u32(e.frame + 100000 - i32(e.turn.x));
    let fresh = random(vec2i(cell), frame) < 0.02 + 0.3 * v.heal * v.heal || change / 25.0 < 0.012;
    if fresh {
        return c;
    }
    return textureSampleLevel(src, smp, clamp(uv - far / e.size, e.rect.xy, e.rect.zw), 0.0);
}
fn done(uv: vec2f) -> vec4f {
    return src_at(uv);
}
