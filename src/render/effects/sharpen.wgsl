fn sharpen(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let r = max(px(v.radius), 0.7);
    var sum = c * 1.0;
    var all = 1.0;
    var low = luma(c.rgb);
    var high = low;
    for (var i = 0; i < 16; i++) {
        let a = f32(i) * 0.78539816 + f32(i >> 3u) * 0.39269908;
        let far = 0.55 + 0.75 * f32(i >> 3u);
        let q = src_at(uv + to_uv(vec2f(cos(a), sin(a)) * r * far));
        let k = exp(-far * far);
        sum += q * k;
        all += k;
        low = min(low, luma(q.rgb));
        high = max(high, luma(q.rgb));
    }
    // only the brightness, colours would get fringes
    let l = luma(c.rgb);
    let more = l - luma(sum.rgb) / all;
    // tiny differences are noise
    let real = smoothstep(v.calm * 0.02, v.calm * 0.06 + 0.002, abs(more));
    // not far over what is next to it, or bright seams stand around everything
    let room = (high - low) * 0.12 + 0.004;
    let to = clamp(l + more * v.amount * 3.0 * real, low - room, high + room);
    return vec4f(clamp(c.rgb + (to - l), vec3f(0.0), vec3f(c.a)), c.a);
}
