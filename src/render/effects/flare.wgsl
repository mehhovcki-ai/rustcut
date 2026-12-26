fn disc(p: vec2f, at: vec2f, r: f32, soft: f32) -> f32 {
    let d = length(p - at) / r;
    // brighter towards its edge, as real reflections are
    return smoothstep(1.0, 1.0 - soft, d) * (0.35 + 0.65 * d * d);
}
fn flare(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let p = seen_from(uv, vec2f(0.0)) / v.size;
    let s = seen_from(point(v.place), vec2f(0.0)) / v.size;
    let q = p - s;
    let d = length(q);
    let warm = v.tint.rgb;
    let cold = vec3f(0.35, 0.55, 1.0);

    // the light itself, with a star that is not quite even
    let a = atan2(q.y, q.x);
    let spikes = pow(noise(vec2f(a * 4.0 + 40.0, 3.0), 51u), 3.0) * 0.8 + pow(abs(cos(a * 3.0 + 0.4)), 60.0) * 0.6;
    var light = mix(vec3f(1.0), warm, 0.25) * (exp(-d * d * 420.0) * 3.0 + 0.012 / (d * d + 0.012) * 0.55);
    light += warm * (exp(-d * 5.5) * 0.32 + spikes * exp(-d * 7.5) * 0.7);
    // a long streak, as in films shot with wide lenses
    light += mix(warm, cold, 0.75) * v.streak * (exp(-abs(q.y) * 190.0) * 1.1 + exp(-abs(q.y) * 45.0) * 0.16) * exp(-abs(q.x) * 1.5);
    // a thin rainbow around it
    let ring = vec3f(d) - vec3f(0.40, 0.385, 0.37);
    light += v.ghosts * 0.13 * exp(-ring * ring * vec3f(2600.0)) * smoothstep(-1.0, 0.8, dot(q, -s) / max(d * length(s), 1e-3));
    // reflections between the glasses, on the line through the middle of the picture
    light += v.ghosts * vec3f(0.30, 0.18, 0.06) * disc(p, s * 0.45, 0.035, 0.25);
    light += v.ghosts * vec3f(0.08, 0.20, 0.12) * disc(p, s * -0.22, 0.075, 0.12);
    light += v.ghosts * vec3f(0.22, 0.09, 0.05) * disc(p, s * -0.42, 0.028, 0.35);
    light += v.ghosts * vec3f(0.07, 0.10, 0.22) * disc(p, s * -0.75, 0.13, 0.10);
    light += v.ghosts * vec3f(0.16, 0.07, 0.14) * disc(p, s * -1.15, 0.055, 0.2);
    light += v.ghosts * vec3f(0.05, 0.07, 0.11) * disc(p, s * -1.6, 0.24, 0.08);
    let done = lit(c, light * v.amount * v.tint.a);
    return vec4f(done.rgb + dither(uv) * done.a, done.a);
}
