fn made(uv: vec2f) -> vec4f {
    // goes by the shorter side, so it fits on a phone too
    let size = max(v.size, 0.005) * min(span().x, 1.0);
    var secs = max(select(v.start + e.time, v.start - e.time, v.way == 1u), 0.0);
    // a clock that counts down shows the second that has begun, so it says 10 at first and 0 at the end
    if v.way == 1u && v.tenths == 0u {
        secs = ceil(secs - 0.001);
    }
    let tenths = i32(floor(secs * 10.0 + 0.01));
    let whole = tenths / 10;
    let pair = vec2i(whole / 60 % 60, whole % 60);
    let hours = whole / 3600;
    // 12 is nothing
    var all = array<i32, 10>(12, 12, 12, 12, 12, 12, 12, 12, 12, 12);
    if hours > 0 {
        all[0] = select(12, hours / 10, hours > 9);
        all[1] = hours % 10;
        all[2] = 10;
    }
    all[3] = select(12, pair.x / 10, pair.x > 9 || hours > 0);
    all[4] = pair.x % 10;
    all[5] = 10;
    all[6] = pair.y / 10;
    all[7] = pair.y % 10;
    if v.tenths == 1u {
        all[8] = 11;
        all[9] = tenths % 10;
    }
    var wide = 0.0;
    for (var i = 0; i < 10; i++) {
        wide += select(select(0.74, 0.36, all[i] > 9), 0.0, all[i] == 12);
    }
    let pen = 0.02 + 0.09 * v.thick;
    let p = (spot(uv) - v.centre * span()) / size;
    var d = 9.0;
    var x = -wide * 0.5;
    for (var i = 0; i < 10; i++) {
        let own = select(select(0.74, 0.36, all[i] > 9), 0.0, all[i] == 12);
        if own > 0.0 && abs(p.x - x - own * 0.5) < 0.8 {
            d = min(d, digit(p - vec2f(x + own * 0.5, 0.0), all[i], v.face) - pen * select(1.0, 1.25, all[i] > 9));
        }
        x += own;
    }
    let ground = cover(soft_box(p, vec2f(wide * 0.5 + 0.24, 0.5 + 0.32), 0.18) * size);
    return over(ink(v.colour, cover(d * size)), ink(v.ground, ground));
}
