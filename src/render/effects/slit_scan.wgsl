// how old the picture is that shows at a place, 0 for now to 1
fn age(uv: vec2f) -> f32 {
    let p = clamp((uv - e.rect.xy) / (e.rect.zw - e.rect.xy), vec2f(0.0), vec2f(1.0));
    switch v.kind {
        case 1u: { return 1.0 - p.y; }
        case 2u: { return p.x; }
        case 3u: { return 1.0 - p.x; }
        case 4u: { return clamp(length(seen_from(uv, vec2f(0.0))) * 1.2, 0.0, 1.0); }
        case 5u: { return clouds(seen_from(uv, vec2f(0.0)) * 2.4, 601u); }
        default: { return p.y; }
    }
}
fn part(uv: vec2f, n: f32) -> f32 {
    return max(1.0 - abs(age(uv) * e.turn.y - n), 0.0);
}
fn older(uv: vec2f) -> vec4f {
    let c = textureSampleLevel(mask, smp, uv, 0.0) * part(uv, e.turn.x);
    if e.turn.x >= e.turn.y {
        return c;
    }
    return textureSampleLevel(src, smp, uv, 0.0) + c;
}
fn done(uv: vec2f) -> vec4f {
    return src_at(uv) + orig_at(uv) * part(uv, 0.0);
}
