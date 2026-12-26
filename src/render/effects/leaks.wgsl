// Warm light that gets into the camera at the edges and moves slowly.
fn leaks(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let size = (e.all.zw - e.all.xy) * e.size / e.unit;
    var p = (uv - e.all.xy) * e.size / e.unit;
    let t = e.time * v.speed;
    // how deep it reaches in, from the left or the right
    let wave = clouds(vec2f(p.y * 0.8, t * 0.45), 61u) + 0.35 * clouds(vec2f(p.y * 2.3 + 4.0, t * 0.7), 62u);
    let deep = (0.1 + 0.75 * v.reach) * size.x * wave;
    var one = 0.0;
    var two = 0.0;
    if v.side != 1u {
        one += exp(-pow(p.x / max(deep, 0.02), 2.0) * 1.8);
        two += exp(-pow((p.x - deep * 0.35) / max(deep, 0.02), 2.0) * 3.0) * clouds(p * 1.3 + t * 0.3, 63u);
    }
    if v.side != 0u {
        let x = size.x - p.x;
        let far = deep * (0.5 + clouds(vec2f(p.y * 0.9 + 20.0, t * 0.4), 64u));
        one += exp(-pow(x / max(far, 0.02), 2.0) * 1.8);
        two += exp(-pow((x - far * 0.35) / max(far, 0.02), 2.0) * 3.0) * clouds(p * 1.3 + 9.0 - t * 0.3, 65u);
    }
    // it breathes
    let k = v.amount * (0.75 + 0.5 * noise(vec2f(t * 1.1, 1.0), 66u));
    // more light is another colour, as on film: first the deepest of the tint, then paler and paler
    let much = (v.colour.rgb * (one + pow(min(one, 1.0), 4.0) * 1.2) + v.second.rgb * two * v.second.a * 0.9) * k * v.colour.a * 1.5;
    let light = 1.0 - exp(-much);
    return vec4f((1.0 - (1.0 - pure(c)) * (1.0 - light) + dither(uv)) * c.a, c.a);
}
