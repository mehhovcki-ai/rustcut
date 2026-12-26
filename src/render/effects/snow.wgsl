// Ten sheets of flakes, one behind the other. Each cell of a sheet holds one flake, so a pixel looks at one per sheet.
fn snow(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let p = seen_from(uv, vec2f(0.0));
    var cover = 0.0;
    for (var i = 0; i < 10; i++) {
        let near = f32(i) / 9.0;
        // far ones are small, many and slow, the nearest are out of focus
        let cell = (0.05 + 0.32 * near * near) * (0.4 + v.size * 1.2);
        let fall = v.speed * (0.10 + 0.34 * near);
        var q = p + vec2f(-v.wind * fall * 1.6 * e.time, -fall * e.time);
        q.x += sin(e.time * (0.5 + 0.3 * near) + f32(i) * 1.9 + p.y * 2.0) * 0.02 * (0.4 + near);
        q = rotated(q, f32(i) * 0.37) / cell;
        let at = vec2i(floor(q));
        if random(at, 130u + u32(i)) > v.amount * (1.0 - 0.6 * near) {
            continue;
        }
        // most are small
        let own = random(at, 150u + u32(i));
        let big = mix(0.035, 0.12, own * own);
        let mid = vec2f(random(at, 170u + u32(i)), random(at, 190u + u32(i))) * (1.0 - 3.2 * big) + 1.6 * big;
        let d = length(fract(q) - mid) / big;
        let soft = mix(0.75, 1.15, near);
        let k = smoothstep(1.0 + soft * 0.5, 1.0 - soft, d);
        cover = 1.0 - (1.0 - cover) * (1.0 - k * mix(0.95, 0.5, near * near) * (0.45 + 0.55 * random(at, 160u + u32(i))));
    }
    return vec4f(mix(c.rgb, v.colour.rgb * c.a, cover * v.colour.a), c.a);
}
