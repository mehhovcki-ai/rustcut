// A broken signal: blocks jump, hold an old colour or fall apart. It comes in bursts, in between the picture is whole.
fn broken(uv: vec2f) -> vec4f {
    let tick = u32(e.frame / 2);
    let mood = noise(vec2f(e.time * 1.7 * v.often + 5.0, 1.0), 101u);
    var storm = v.amount * smoothstep(1.0 - v.often * 0.9, 1.05 - v.often * 0.6, mood * 0.75 + 0.35 * random(vec2i(1, 9), tick));
    if v.often >= 1.0 {
        storm = v.amount;
    }
    if storm < 0.01 {
        return src_at(uv);
    }
    let size = 0.02 + v.size * 0.18;
    let p = (uv - e.all.xy) * e.size / e.unit / size;
    let high = i32(floor(p.y));
    let row = high / 2;
    let slab = vec2i(i32(floor(p.x * 0.18 + random(vec2i(row, 3), tick) * 5.0)), row);
    let block = vec2i(i32(floor(p.x)), high);
    var at = uv;
    if random(slab, tick * 11u + 1u) < storm * 0.34 {
        at.x += (random(slab, tick * 11u + 2u) - 0.5) * 0.35 * storm;
    }
    let bad = random(block, tick * 11u + 3u);
    let near = noise(vec2f(block) * 0.33, tick * 11u + 4u);
    if bad < 0.7 && near > 1.0 - storm * 0.36 {
        // one colour for the whole block, as when only the coarse part arrived
        at = e.all.xy + (vec2f(block) + 0.5 + (fract(p * 2.0) - 0.5) * 0.05) * size * e.unit / e.size;
        at += to_uv(vec2f(px((random(block, tick + 5u) - 0.5) * 0.16), 0.0));
    }
    let split = to_uv(vec2f(px(0.02) * storm * (random(slab, tick * 11u + 6u) - 0.3), 0.0)) * v.colours;
    let c = src_at(fold(at));
    let r = src_at(fold(at + split));
    let b = src_at(fold(at - split));
    var out = vec4f(r.r, c.g, b.b, max(c.a, max(r.a, b.a)));
    if near > 1.0 - storm * 0.36 && bad > 0.86 {
        // the colour difference tipped over
        let q = pure(out);
        let l = luma(q);
        out = vec4f(clamp(l + (q.brg - l) * 2.2, vec3f(0.0), vec3f(1.0)) * out.a, out.a);
    }
    return out;
}
