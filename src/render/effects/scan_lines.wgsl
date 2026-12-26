// An old screen: lines, three colours next to each other, a bent glass and a bar that rolls down.
fn scan(uv: vec2f) -> vec4f {
    let half = (e.rect.zw - e.rect.xy) * 0.5;
    let mid = e.rect.xy + half;
    var q = (uv - mid) / half;
    q *= 1.0 + v.bend * 0.16 * (q.yx * q.yx);
    q /= 1.0 + v.bend * 0.04;
    let at = mid + q * half;
    let high = 2.0 * half.y * e.size.y;
    var c = src_at(at);
    // a little blur along the line and a glow, as phosphor has it
    let d = to_uv(vec2f(px(0.0012), 0.0));
    c = c * 0.5 + (src_at(at + d) + src_at(at - d)) * 0.25;
    var p = pure(c);
    p = p + p * p * 0.25 * v.amount;
    let pixels = high / v.count;
    // too fine to draw them they would make patterns of their own, then they are only darker
    let seen = smoothstep(1.6, 3.0, pixels);
    let row = (q.y * 0.5 + 0.5) * v.count;
    let l = luma(p);
    // bright lines are wider
    let line = pow(0.5 + 0.5 * cos(row * 6.2831853), mix(1.4, 0.5, l));
    p *= 1.0 - v.amount * 0.85 * mix(0.45, 1.0 - line, seen);
    let third = i32(floor(uv.x * e.size.x / max(pixels / 3.0, 1.0)));
    let mask = vec3f(select(0.0, 1.0, third % 3 == 0), select(0.0, 1.0, third % 3 == 1), select(0.0, 1.0, third % 3 == 2));
    p *= mix(vec3f(1.0), 0.72 + mask * 0.9, v.mask * 0.6 * smoothstep(2.5, 4.0, pixels));
    // the bar, and the light of a tube that is never quite still
    let bar = fract(q.y * 0.5 - e.time * 0.13);
    p *= 1.0 + v.flicker * (0.16 * exp(-pow((bar - 0.5) * 7.0, 2.0)) + 0.05 * (random(vec2i(e.frame, 1), 81u) - 0.5));
    p *= 1.0 + 0.35 * v.amount;
    let out = (1.0 - abs(q)) * half * e.size;
    let glass = clamp(min(out.x, out.y) + 0.5, 0.0, 1.0);
    let edge = mix(1.0, smoothstep(0.0, 0.25, (1.0 - q.x * q.x) * (1.0 - q.y * q.y)), v.bend * 0.8);
    let shown = select(1.0, glass, v.bend > 0.0);
    return vec4f(clamp(p, vec3f(0.0), vec3f(1.0)) * edge * shown, 1.0) * c.a;
}
