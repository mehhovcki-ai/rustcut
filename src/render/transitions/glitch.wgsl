// Torn into blocks that jump for a few frames, more and more of them from the new picture.
fn glitch(uv: vec2f) -> vec4f {
    let storm = v.amount * sqrt(middle());
    // everything holds still for two frames, faster is only noise
    let tick = u32(e.frame / 2);
    let size = 0.04 + v.size * 0.35;
    let p = square(uv);
    // rows of different height, and blocks in them
    let coarse = i32(floor(p.y / size + 64.0 + random(vec2i(1, 1), tick) * 3.0));
    let row = coarse * 4 + i32(random(vec2i(coarse, 5), tick) * 3.0 * fract(p.y / size + 64.0));
    let block = vec2i(i32(floor(p.x / size * 0.35 + random(vec2i(row, 2), tick) * 7.0 + 64.0)), row);
    let wild = random(block, tick * 7u + 1u);
    var by = vec2f(0.0);
    if wild < storm * 0.55 {
        by.x = (random(block, tick * 7u + 2u) - 0.5) * 0.5 * storm;
    }
    // the whole picture jumps now and then
    if random(vec2i(3, 3), tick) < storm * 0.5 {
        by += (vec2f(random(vec2i(4, 4), tick), random(vec2i(5, 5), tick)) - 0.5) * vec2f(0.12, 0.05) * storm;
    }
    let at = tiled(uv + by);
    let k = step(random(block, tick * 7u + 3u) * 0.7 + 0.15, now());
    let split = vec2f((0.006 + 0.03 * random(vec2i(row, 6), tick)) * v.colours * storm, 0.0);
    let c = cross(old_at(at), new_at(at), k);
    let r = cross(old_at(tiled(at + split)), new_at(tiled(at + split)), k);
    let b = cross(old_at(tiled(at - split)), new_at(tiled(at - split)), k);
    var out = vec4f(r.r, c.g, b.b, max(c.a, max(r.a, b.a)));
    // fine lines, and a few blocks that lost their data
    let line = 0.5 + 0.5 * cos(uv.y * 6.2831853 * 180.0);
    out = vec4f(out.rgb * (1.0 - 0.22 * storm * line), out.a);
    if random(block, tick * 7u + 4u) < storm * 0.07 {
        let hot = vec3f(random(block, tick + 11u), random(block, tick + 12u), random(block, tick + 13u));
        out = vec4f(mix(pure(out), abs(pure(out) - step(vec3f(0.5), hot)), 0.75) * out.a, out.a);
    }
    return out;
}
