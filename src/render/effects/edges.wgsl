fn shade(uv: vec2f) -> vec3f {
    let c = src_at(uv);
    return sqrt(max(c.rgb, vec3f(0.0)));
}
// how much the picture changes here, over the width of a line
fn change(uv: vec2f) -> f32 {
    let d = max(px(v.width), 0.75);
    let a = array(shade(uv + to_uv(vec2f(-d, -d))), shade(uv + to_uv(vec2f(0.0, -d))), shade(uv + to_uv(vec2f(d, -d))),
        shade(uv + to_uv(vec2f(-d, 0.0))), shade(uv + to_uv(vec2f(d, 0.0))),
        shade(uv + to_uv(vec2f(-d, d))), shade(uv + to_uv(vec2f(0.0, d))), shade(uv + to_uv(vec2f(d, d))));
    let x = (a[2] + 2.0 * a[4] + a[7] - a[0] - 2.0 * a[3] - a[5]) / 4.0;
    let y = (a[5] + 2.0 * a[6] + a[7] - a[0] - 2.0 * a[1] - a[2]) / 4.0;
    let g = sqrt(x * x + y * y);
    return max(g.r, max(g.g, g.b));
}
fn edges(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let low = mix(0.25, 0.012, v.amount);
    let k = smoothstep(low, low * 2.2 + 0.05, change(uv));
    if v.kind == 1u {
        // pencil on paper: the lines and a little of the shadows
        let grain = 0.5 + 0.5 * noise((uv - e.all.xy) * e.size / px(0.0022), 71u);
        let dark = smoothstep(0.42, 0.0, luma(pure(c))) * 0.4 * grain;
        let much = clamp(k * (0.75 + 0.25 * grain) + dark, 0.0, 1.0);
        return vec4f(mix(vec3f(0.97, 0.96, 0.93), v.colour.rgb, much * v.colour.a) * c.a, c.a);
    }
    if v.kind == 2u {
        // the lines shine in the colours that are there
        let p = pure(c);
        let top = max(p.r, max(p.g, p.b));
        let own = clamp(mix(vec3f(luma(p)), p, 1.8) / max(top, 0.15), vec3f(0.0), vec3f(1.0));
        return vec4f((own * k + p * 0.06) * c.a, c.a);
    }
    return vec4f(mix(c.rgb, v.colour.rgb * c.a, k * v.colour.a), c.a);
}
