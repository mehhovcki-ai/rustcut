fn selective(uv: vec2f) -> vec4f {
    let src = src_at(uv);
    let c = clamp(pure(src), vec3f(0.0), vec3f(1.0));
    let y = luma(c);
    let low = min(v.low, v.high);
    let high = max(v.low, v.high);
    let fade = max(0.25 * v.soft, 1e-4);
    var weight = smoothstep(low - fade, low, y) * (1.0 - smoothstep(high, high + fade, y));
    let hsl = to_hsl(c);
    let sample_hsl = to_hsl(v.sample_rgb.rgb);
    let skin = v.which == 2u;
    // Skin hues are a starting range, not a face detector. Aim between red and yellow.
    let centre = select(sample_hsl.x, 25.0 / 360.0, skin);
    let delta = fract(centre - hsl.x + 0.5) - 0.5;
    if v.which != 1u {
        let chroma = max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b));
        let coloured = smoothstep(0.01, 0.06, chroma);
        let width = v.width / 360.0;
        let soft = max(v.soft, 1e-3);
        let hue = 1.0 - smoothstep(width * (1.0 - soft), width, abs(delta));
        weight *= select(coloured * hue, 1.0 - coloured, !skin && sample_hsl.y < 0.01);
    }
    if v.invert != 0u {
        weight = 1.0 - weight;
    }
    let even = select(0.0, v.even, skin && v.invert == 0u);
    if weight == 0.0 || (v.hue == 0.0 && v.saturation == 0.0 && v.lightness == 0.0 && even == 0.0) {
        return src;
    }
    let h = hsl.x + v.hue / 360.0 + even * delta;
    let s = clamp(hsl.y * (1.0 + v.saturation), 0.0, 1.0);
    let l = clamp(hsl.z + 0.5 * v.lightness, 0.0, 1.0);
    return vec4f(mix(c, from_hsl(h, s, l), weight) * src.a, src.a);
}
