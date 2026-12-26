// how much brighter or darker a tone gets, dark tones and light ones for themselves. Never turns the order around.
fn tones(l: f32) -> f32 {
    let dark = 1.0 - min(l, 1.0);
    let up = 1.0 + v.shadows * select(0.9, 1.8, v.shadows > 0.0) * dark * dark * dark;
    let light = min(l, 1.2);
    let cube = light * light * light;
    // brighter goes towards white, darker also brings back what the exposure drove over it
    let down = select(0.22 * cube * v.highlights, (1.0 - light) * 0.75 * cube * v.highlights, v.highlights > 0.0);
    return max(up + down / max(l, 1e-4), 0.0);
}
// towards a colour: a little of it only colours, all of it is the colour itself
fn toned(c: vec3f, l: f32, to: vec4f, much: f32, here: f32) -> vec3f {
    let k = much * to.a;
    return (to.rgb + (1.0 - k) * (l - luma(to.rgb)) - c) * k * here;
}
fn grade(uv: vec2f) -> vec4f {
    let src = src_at(uv);
    var c = clamp(pure(src), vec3f(0.0), vec3f(1.0));
    c = mix(c, 1.0 - c, v.negative);

    // light adds up and is filtered as light, 2.4 is what a screen makes of the numbers
    // Cards differ in how exact there and back again is, so without need nobody goes there.
    if v.exposure != 0.0 || v.temperature != 0.0 || v.tint != 0.0 {
        let warm = exp2(vec3f(0.5, 0.0, -1.0) * v.temperature + vec3f(0.25, -0.35, 0.25) * v.tint);
        let light = pow(c, vec3f(2.4)) * exp2(v.exposure) * warm / luma(warm);
        c = pow(light, vec3f(1.0 / 2.4));
    }

    c = clamp(c * tones(luma(c)), vec3f(0.0), vec3f(1.0));
    if v.contrast > 0.0 {
        // steeper around the middle, soft at both ends
        let mid = 0.45;
        let g = 1.0 + 1.5 * v.contrast;
        let low = mid * pow(c / mid, vec3f(g));
        let high = 1.0 - (1.0 - mid) * pow((1.0 - c) / (1.0 - mid), vec3f(g));
        c = select(high, low, c < vec3f(mid));
    } else {
        c = mix(c, vec3f(0.45), -0.8 * v.contrast);
    }

    // Both ends have their own shoulder. The steepest slope of smoothstep on 0.35
    // is 1.5 / 0.35, so even a full move of 0.2 keeps a grey ramp in order.
    if v.blacks != 0.0 || v.whites != 0.0 {
        let y = luma(c);
        let black = 1.0 - smoothstep(0.0, 0.35, y);
        let white = smoothstep(0.65, 1.0, y);
        c = clamp(c + 0.2 * (v.blacks * black + v.whites * white), vec3f(0.0), vec3f(1.0));
    }

    // vibrance leaves alone what is colourful already
    let calm = 1.0 - (max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b)));
    c = mix(vec3f(luma(c)), c, (1.0 + v.saturation) * (1.0 + v.vibrance * calm * calm));
    c = clamp(c, vec3f(0.0), vec3f(1.0));
    c += v.fade * 0.28 * (1.0 - c) * (1.0 - c);

    let l = luma(c);
    let s = smoothstep(0.0, 1.0, l);
    c += toned(c, l, v.dark, v.tone_dark, 1.0 - s) + toned(c, l, v.light, v.tone_light, s);
    return vec4f(clamp(c, vec3f(0.0), vec3f(1.0)) * src.a, src.a);
}
