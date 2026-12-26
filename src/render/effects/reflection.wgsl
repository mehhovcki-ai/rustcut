fn reflect_down(uv: vec2f) -> vec4f {
    let own = orig_at(uv);
    // over the edge a full video would go on, here it has to end
    var c = own;
    if any(uv < e.rect.xy) || any(uv > e.rect.zw) {
        c = vec4f(0.0);
    }
    let down = (uv.y - e.rect.w) * e.size.y - px(v.gap);
    let long = max(px(v.length), 1.0);
    if down < -0.5 || uv.x < e.rect.x || uv.x > e.rect.z {
        return c;
    }
    let x = clamp(down / long, 0.0, 1.0);
    // further down it gets softer, as on a floor that is not quite smooth
    let r = px(v.soft) * x;
    var sum = vec4f(0.0);
    for (var i = 0; i < 24; i++) {
        let a = f32(i) * 2.3999632;
        let o = vec2f(cos(a), sin(a)) * sqrt((f32(i) + 0.5) / 24.0) * r;
        let at = vec2f(uv.x, e.rect.w - down / e.size.y) + to_uv(o);
        sum += orig_at(vec2f(at.x, min(at.y, e.rect.w - 0.5 / e.size.y)));
    }
    let k = v.amount * pow(1.0 - x, 1.4) * clamp(down + 0.5, 0.0, 1.0);
    return over(c, sum / 24.0 * k);
}
