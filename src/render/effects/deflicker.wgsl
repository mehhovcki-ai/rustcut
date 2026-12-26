// e.turn.x is how much brighter this picture has to be to be like those around it
fn even(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    return vec4f(burnt(pure(c) * mix(1.0, e.turn.x, v.amount)) * c.a, c.a);
}
