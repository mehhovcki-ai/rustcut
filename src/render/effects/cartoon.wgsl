// The quietest of four squares around a pixel gives its colour. Areas become flat while edges stay sharp (Kuwahara).
fn flat_at(uv: vec2f, r: f32) -> vec4f {
    var best = vec4f(0.0);
    var least = 1e9;
    for (var s = 0; s < 4; s++) {
        let way = vec2f(f32(s & 1) * 2.0 - 1.0, f32(s >> 1u) * 2.0 - 1.0);
        var sum = vec4f(0.0);
        var two = vec3f(0.0);
        for (var i = 0; i < 16; i++) {
            let c = src_at(uv + to_uv(way * vec2f(f32(i & 3), f32(i >> 2u)) * r / 3.0));
            sum += c;
            two += c.rgb * c.rgb;
        }
        let mean = sum / 16.0;
        let wild = dot(two / 16.0 - mean.rgb * mean.rgb, vec3f(1.0));
        if wild < least {
            least = wild;
            best = mean;
        }
    }
    return best;
}
fn first(uv: vec2f) -> vec4f {
    return flat_at(uv, max(px(v.detail), 1.0));
}
fn second(uv: vec2f) -> vec4f {
    return flat_at(uv, max(px(v.detail) * 0.6, 1.0));
}
fn ink(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let p = clamp(pure(c), vec3f(0.0), vec3f(1.0));
    let l = luma(p);
    // steps of light with soft edges
    let n = round(v.steps);
    let y = sqrt(l) * n;
    let to = (floor(y) + smoothstep(0.35, 0.65, fract(y))) / n;
    var rgb = p * (to * to + 0.01) / (l + 0.01);
    let grey = luma(rgb);
    rgb = burnt(max(grey + (rgb - grey) * (1.0 + v.vivid), vec3f(0.0)));
    // lines where the flat areas meet
    let d = max(px(0.0016), 0.75);
    var most = vec3f(0.0);
    for (var i = 0; i < 4; i++) {
        let a = f32(i) * 0.78539816;
        let off = to_uv(vec2f(cos(a), sin(a)) * d);
        most = max(most, abs(sqrt(src_at(uv + off).rgb) - sqrt(src_at(uv - off).rgb)));
    }
    let line = smoothstep(0.05, 0.16, max(most.r, max(most.g, most.b))) * v.lines;
    return vec4f(rgb * (1.0 - line * 0.92) * c.a, c.a);
}
