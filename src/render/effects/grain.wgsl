// two layers of soft noise, the second one turned so no grid shows, from -1 to 1
fn speck(p: vec2f, salt: u32) -> f32 {
    let q = vec2f(p.x * 0.8 - p.y * 0.6, p.x * 0.6 + p.y * 0.8) * 1.7 + 31.0;
    return noise(p, salt) + noise(q, salt + 1u) - 1.0;
}
fn grain(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let cell = px(0.0014 * v.size);
    let p = (uv - e.all.xy) * e.size / cell;
    let salt = select(bitcast<u32>(e.frame), 0u, v.still == 1u) * 8u;
    let grey = speck(p, salt);
    let rgb = vec3f(speck(p, salt + 2u), speck(p, salt + 4u), speck(p, salt + 6u));
    // film shows it in the middle and dark tones, hardly in the light
    let l = luma(pure(c));
    let tone = mix(1.0 - l, 1.0, v.light) * mix(0.45, 1.0, smoothstep(0.0, 0.25, l));
    // grains smaller than a pixel even out
    let k = v.amount * 0.45 * tone * min(cell, 1.0);
    return vec4f(clamp(c.rgb + mix(vec3f(grey), rgb, v.colour) * k * c.a, vec3f(0.0), vec3f(c.a)), c.a);
}
