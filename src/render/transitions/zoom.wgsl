fn zoom(uv: vec2f) -> vec4f {
    let far = 1.0 + now();
    let near = 0.5 + 0.5 * now();
    let into = (uv - 0.5) / near + 0.5;
    // smaller than it is, so it takes four looks to see all of it
    let d = 0.25 / near / e.size;
    let c = (new_at(into + d) + new_at(into - d) + new_at(into + d * vec2f(1.0, -1.0)) + new_at(into - d * vec2f(1.0, -1.0))) / 4.0;
    return cross_or_lay(old_at((uv - 0.5) / far + 0.5), c, inside(into, near) * clamp(now(), 0.0, 1.0), v.stay);
}
