// The square of the distance to the shape in r and to what is around it in g, first along the row, then along the column.
// A half covered pixel counts as half a pixel away.
const FAR = 4000.0;

fn across(uv: vec2f) -> vec4f {
    var best = vec2f(FAR);
    for (var i = -17; i <= 17; i++) {
        let a = src_at(uv + to_uv(vec2f(f32(i), 0.0))).a;
        let d = f32(i * i);
        if a > 0.004 {
            best.x = min(best.x, d + (1.0 - a) * (1.0 - a));
        }
        if a < 0.996 {
            best.y = min(best.y, d + a * a);
        }
    }
    return vec4f(best, 0.0, 1.0);
}
fn down(uv: vec2f) -> vec4f {
    var best = vec2f(FAR);
    for (var i = -17; i <= 17; i++) {
        best = min(best, src_at(uv + to_uv(vec2f(0.0, f32(i)))).rg + f32(i * i));
    }
    return vec4f(sqrt(best), 0.0, 1.0);
}
fn draw(uv: vec2f) -> vec4f {
    let c = orig_at(uv);
    var wide = px(v.width);
    if wide < 0.05 {
        return c;
    }
    if v.side == 2u {
        wide *= 0.5;
    }
    let d = src_at(uv).rg * e.size.y / f32(textureDimensions(src).y);
    let near = clamp(wide + 0.75 - d, vec2f(0.0), vec2f(1.0));
    let ink = vec4f(v.colour.rgb * v.colour.a, v.colour.a);
    var out = c;
    if v.side != 1u {
        out = over(c, ink * near.x);
    }
    if v.side != 0u {
        out = over(ink * near.y * c.a, out);
    }
    return out;
}
