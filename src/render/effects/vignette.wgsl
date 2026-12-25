fn shade(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let half = (e.rect.zw - e.rect.xy) * e.size * 0.5;
    // from the shape of the frame to a circle
    let reach = mix(half, vec2f(length(half) * 0.7071), v.round);
    let d = length((uv - point(v.centre)) * e.size / max(reach, vec2f(1.0)));
    let edge = 0.35 + v.size * 1.1;
    let wide = 0.02 + v.soft * 0.9;
    let k = smoothstep(edge - wide, edge + wide, d) * v.amount * v.colour.a;
    return vec4f(mix(c.rgb, v.colour.rgb * c.a, k) + dither(uv) * c.a, c.a);
}
