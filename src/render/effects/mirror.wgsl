// there and back again at the edges, so the picture never ends
fn fold(uv: vec2f) -> vec2f {
    let size = e.rect.zw - e.rect.xy;
    let x = (uv - e.rect.xy) / size * 0.5;
    return e.rect.xy + (1.0 - abs(1.0 - 2.0 * fract(x))) * size;
}
fn mirror(uv: vec2f) -> vec4f {
    let centre = point(v.centre);
    var p = (uv - centre) * e.size;
    let along = towards(v.angle);
    if v.kind < 2u {
        p -= 2.0 * max(dot(p, along), 0.0) * along;
        if v.kind == 1u {
            let up = vec2f(-along.y, along.x);
            p -= 2.0 * max(dot(p, up), 0.0) * up;
        }
    } else {
        let part = 6.2831853 / round(v.parts);
        let turn = radians(v.angle);
        let a = atan2(p.y, p.x) - turn;
        let b = abs(a - part * round(a / part)) + turn;
        p = vec2f(cos(b), sin(b)) * length(p);
    }
    return src_at(fold(centre + to_uv(p)));
}
