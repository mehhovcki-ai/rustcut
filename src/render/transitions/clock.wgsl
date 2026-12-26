fn clock_wipe(uv: vec2f) -> vec4f {
    let p = square(uv) - square(point(v.centre));
    let whole = 6.2831853;
    let hands = round(v.hands);
    var a = atan2(p.x, -p.y) - radians(v.start);
    if v.way == 1u {
        a = -a;
    }
    // where this pixel is on the way of its hand, 0 to 1
    let part = fract(a / whole * hands);
    let soft = v.soft * 0.5;
    // half a pixel at this distance from the middle
    let fine = hands / whole / max(length(p) * e.size.y, 1.0);
    let edge = max(soft, fine);
    var k = clamp((now() * (1.0 + edge) - part) / edge, 0.0, 1.0);
    // the start of the way is an edge too
    k *= mix(clamp(part / fine, 0.0, 1.0), 1.0, smoothstep(0.98, 1.0, now()));
    return cross(old_at(uv), new_at(uv), k);
}
