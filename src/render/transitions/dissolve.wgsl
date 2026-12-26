fn dissolve(uv: vec2f) -> vec4f {
    return cross_or_lay(old_at(uv), new_at(uv), now(), v.stay);
}
