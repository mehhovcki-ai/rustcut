// The path is made of the same keyframeable point handles as other materials.
// Measure in canvas heights so the pen has the same width in every direction.
fn made(uv: vec2f) -> vec4f {
    var pts = array(
        v.p01, v.p02, v.p03, v.p04, v.p05, v.p06, v.p07, v.p08,
        v.p09, v.p10, v.p11, v.p12, v.p13, v.p14, v.p15, v.p16,
        v.p17, v.p18, v.p19, v.p20, v.p21, v.p22, v.p23, v.p24,
        v.p25, v.p26, v.p27, v.p28, v.p29, v.p30, v.p31, v.p32
    );
    let count = u32(clamp(round(v.vertices), 2.0, 32.0));
    let closed = v.closed == 1u && count > 2u;
    let n = select(count - 1u, count, closed);
    let p = spot(uv);
    var lo = pts[0] * span();
    var hi = lo;
    for (var i = 0u; i < count; i++) {
        pts[i] *= span();
        lo = min(lo, pts[i]);
        hi = max(hi, pts[i]);
    }
    let pad = 0.5 * v.weight + 1.0 / e.unit;
    if any(p < lo - pad) || any(p > hi + pad) {
        return vec4f(0.0);
    }
    var closest = 1e9;
    var inside = false;
    var along = 0.0;
    var total = 0.0;
    for (var i = 0u; i < n; i++) {
        let a = pts[i];
        let b = pts[(i + 1u) % count];
        let d = b - a;
        // Even-odd fill. Count a point on the scan line once.
        if (p.y < a.y) != (p.y < b.y) {
            if p.x < a.x + (p.y - a.y) * d.x / d.y {
                inside = !inside;
            }
        }
        let edge = length(d);
        let h = clamp(dot(p - a, d) / max(dot(d, d), 1e-12), 0.0, 1.0);
        let away = length(p - mix(a, b, h));
        if away < closest {
            closest = away;
            along = total + edge * h;
        }
        total += edge;
    }
    let middle = (lo + hi) * 0.5;
    let d = select(closest, -closest, inside && closed);
    return drawn(p - middle, hi - middle, d, along / max(total, 1e-6), closed);
}
