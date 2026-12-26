// A video whose whole pictures got lost: blocks keep what they showed and are only dragged along by what moves in them.
// Started at the oldest picture and gone through all of them up to now, so any frame comes out the same in any order.
//
// `moves` makes a picture with one pixel for every block: how far it moved in x and y, whether it is shown anew, and how large a
// block is. `older` finds that in the place of `orig`.
fn grey(c: vec4f) -> f32 {
    return luma(c.rgb);
}
fn moves(uv: vec2f) -> vec4f {
    let full = vec2f(textureDimensions(src));
    let s = max(round(v.size * e.unit * full.y / e.size.y), 2.0);
    let cell = floor(uv * e.size);
    let mid = (cell + 0.5) * s / full;
    // which way did this block move: least squares over 5 by 5 places (Lucas and Kanade)
    var xx = 0.002;
    var xy = 0.0;
    var yy = 0.002;
    var xt = 0.0;
    var yt = 0.0;
    var change = 0.0;
    let d = s / 5.0;
    let dx = vec2f(d, 0.0) / full;
    let dy = vec2f(0.0, d) / full;
    for (var i = 0; i < 25; i++) {
        let at = mid + (vec2f(f32(i % 5), f32(i / 5)) - 2.0) * d / full;
        let x = grey(textureSampleLevel(mask, smp, at + dx, 0.0)) - grey(textureSampleLevel(mask, smp, at - dx, 0.0));
        let y = grey(textureSampleLevel(mask, smp, at + dy, 0.0)) - grey(textureSampleLevel(mask, smp, at - dy, 0.0));
        let t = grey(textureSampleLevel(mask, smp, at, 0.0)) - grey(textureSampleLevel(src, smp, at, 0.0));
        xx += x * x;
        xy += x * y;
        yy += y * y;
        xt += x * t;
        yt += y * t;
        change += abs(t);
    }
    let by = -vec2f(yy * xt - xy * yt, xx * yt - xy * xt) / (xx * yy - xy * xy) * 2.0 * d;
    // now and then a block gets through, and one where nothing happens has nothing to lose
    let frame = u32(e.frame + 100000 - i32(e.turn.x));
    let anew = random(vec2i(cell), frame) < 0.02 + 0.3 * v.heal * v.heal || change / 25.0 < 0.012;
    return vec4f(clamp(by, vec2f(-s), vec2f(s)) * v.drag * 1.5, f32(anew), s);
}
fn older(uv: vec2f) -> vec4f {
    let s = textureLoad(orig, vec2i(0), 0).a;
    let block = textureLoad(orig, vec2i(uv * e.size / s), 0);
    if e.turn.x >= e.turn.y || block.z > 0.5 {
        return textureSampleLevel(mask, smp, uv, 0.0);
    }
    return textureSampleLevel(src, smp, clamp(uv - block.xy / e.size, e.rect.xy, e.rect.zw), 0.0);
}
fn done(uv: vec2f) -> vec4f {
    return src_at(uv);
}
