fn straight(uv: vec2f) -> vec4f {
    let half = (e.rect.zw - e.rect.xy) * e.size * 0.5;
    let reach = length(half);
    let p = (uv - (e.rect.xy + e.rect.zw) * 0.5) * e.size / reach;
    let r = dot(p, p);
    let k = -v.bend * 0.42;
    // bent outwards the corners would be missing, so it is made as much larger as that needs
    let near = min(half.x, half.y) / reach;
    let most = max(1.0 + k, 1.0 + k * near * near);
    let fit = select(1.0, 1.0 / max(most, 0.2), v.fill == 1u);
    let at = p * (1.0 + k * r) * fit * reach;
    let mid = (e.rect.xy + e.rect.zw) * 0.5;
    // red and blue are not quite as large as green
    let fringe = at * v.fringe * 0.012;
    let g = src_at(mid + to_uv(at));
    let red = src_at(mid + to_uv(at + fringe));
    let blue = src_at(mid + to_uv(at - fringe));
    let edge = half - abs(at);
    let shown = clamp(min(edge.x, edge.y) + 0.5, 0.0, 1.0);
    let light = 1.0 + v.corners * 0.9 * r * r;
    let c = vec4f(clamp(vec3f(red.r, g.g, blue.b) * light, vec3f(0.0), vec3f(g.a)), g.a);
    return c * select(shown, 1.0, v.fill == 1u);
}
