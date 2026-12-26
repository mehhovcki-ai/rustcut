fn corners(uv: vec2f) -> vec4f {
    let half = (e.rect.zw - e.rect.xy) * e.size * 0.5;
    let least = min(half.x, half.y);
    let inset = min(px(v.inset), least - 1.0);
    let q = abs((uv - (e.rect.xy + e.rect.zw) * 0.5) * e.size);
    let box = half - inset;
    // all the way it is a circle or a pill
    let r = min(v.radius * least, min(box.x, box.y));
    let p = max(q - box + r, vec2f(0.0));
    // corners that begin softly look better than parts of a circle
    let bend = mix(2.0, 3.2, v.calm * (1.0 - v.radius));
    let d = pow(pow(p.x, bend) + pow(p.y, bend), 1.0 / bend) - r + min(max(q.x - box.x + r, q.y - box.y + r), 0.0);
    let soft = max(px(v.soft), 1.0);
    let k = clamp(0.5 - (d + (soft - 1.0) * 0.5) / soft, 0.0, 1.0);
    return src_at(uv) * (k * k * (3.0 - 2.0 * k));
}
