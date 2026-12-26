fn bar(i: i32) -> vec3f {
    // grey, yellow, cyan, green, magenta, red, blue, black: each has one light less
    let k = 7 - i;
    return vec3f(f32((k >> 1u) & 1), f32((k >> 2u) & 1), f32(k & 1));
}
fn made(uv: vec2f) -> vec4f {
    if v.shape == 1u {
        let i = i32(floor(uv.x * 8.0));
        return vec4f(bar(i) * select(0.75, 1.0, i == 0), 1.0);
    }
    let i = i32(floor(uv.x * 7.0));
    if uv.y < 2.0 / 3.0 {
        return vec4f(bar(i) * 0.75, 1.0);
    }
    if uv.y < 0.75 {
        return vec4f(select(vec3f(0.0), bar(6 - i) * 0.75, (i & 1) == 0), 1.0);
    }
    // -I, white and +Q, then black with a step that is a little lighter, to set the brightness of a screen by
    let x = uv.x * 7.0;
    if x < 5.0 {
        var low = array(vec3f(0.0, 0.129, 0.298), vec3f(1.0), vec3f(0.196, 0.0, 0.416), vec3f(0.0));
        return vec4f(low[i32(floor(x / 1.25))], 1.0);
    }
    return vec4f(vec3f(select(0.0, 0.04, x > 5.6667 && x < 6.0)), 1.0);
}
