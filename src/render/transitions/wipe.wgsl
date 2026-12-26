fn wipe(uv: vec2f) -> vec4f {
    let w = way_of(v.way);
    // 0 where the edge begins and 1 where it ends, into a corner it stands at a right angle to the diagonal
    let long = abs(w.x) + abs(w.y);
    let at = dot(uv - 0.5, w) / long + 0.5;
    let pixels = long / length(w / e.size);
    let soft = max(v.soft * 0.6 * pixels, 1.0);
    // the edge starts and ends outside with all of its softness
    let edge = now() * (pixels + soft - 1.0) - (soft - 1.0) / 2.0;
    let k = clamp((edge - at * pixels) / soft + 0.5, 0.0, 1.0);
    return cross_or_lay(old_at(uv), new_at(uv), k, v.stay);
}
