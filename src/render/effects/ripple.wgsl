fn ripple(uv: vec2f) -> vec4f {
    let p = seen_from(uv, v.centre);
    let d = max(length(p), 1e-4);
    let phase = (d / max(v.length, 0.005) - e.time * v.speed) * 6.2831853;
    // rings get lower on their way out, and the middle does not tear
    let k = v.height * exp(-d * v.fade * 4.0) * smoothstep(0.0, v.length * 0.5, d);
    let slope = cos(phase);
    let c = src_at(fold(uv + to_uv(p / d * px(k) * sin(phase))));
    // the side of a wave that looks at the light is brighter
    let shine = slope * dot(p / d, vec2f(-0.6, -0.8)) * k / max(v.length, 0.005) * v.light * 2.2;
    let rgb = c.rgb * (1.0 + shine) + max(shine - 0.12, 0.0) * 0.5 * c.a;
    return vec4f(clamp(rgb, vec3f(0.0), vec3f(c.a)), c.a);
}
