struct Visual {
    size: vec2f,    // of this picture in pixels
    count: f32,
    shown: u32,     // bars, line, wave, circle, dots
    thick: f32,
    both: f32,
    time: f32,      // seconds
    none: f32,
    one: vec4f,
    two: vec4f,
    at: array<vec4f, 64>,
}
@group(0) @binding(0) var<uniform> v: Visual;

@vertex fn visual_v(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}

fn value(i: i32) -> f32 {
    let k = clamp(i, 0, i32(v.count) - 1);
    return v.at[k / 4][k % 4];
}
// a soft curve through the values, x counts them
fn curve(x: f32) -> f32 {
    let i = i32(floor(x));
    let t = x - floor(x);
    let a = value(i - 1);
    let b = value(i);
    let c = value(i + 1);
    let d = value(i + 2);
    return b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)));
}
// distance to a box with round ends
fn pill(p: vec2f, half: vec2f) -> f32 {
    let r = min(half.x, half.y);
    let q = abs(p) - half + r;
    return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - r;
}
fn cover(d: f32) -> f32 {
    return clamp(0.5 - d, 0.0, 1.0);
}
fn random(a: vec2f) -> f32 {
    let q = vec2u(vec2i(a) + 100000);
    var x = q.x * 747796405u + q.y * 2891336453u;
    x = ((x >> ((x >> 28u) + 4u)) ^ x) * 277803737u;
    return f32(((x >> 22u) ^ x) & 0xffffu) / 65535.0;
}

// how much of the pixel it covers, and how far between the two colours
fn bars(p: vec2f) -> vec2f {
    let cell = v.size.x / v.count;
    let i = floor(p.x / cell);
    let wide = max(cell * v.thick, 1.0);
    let high = max(value(i32(i)) * v.size.y, min(wide, v.size.y));
    let up = v.size.y - p.y;
    let middle = select(high / 2.0, v.size.y / 2.0, v.both > 0.5);
    let far = select(up, abs(up - v.size.y / 2.0) * 2.0, v.both > 0.5);
    return vec2f(cover(pill(vec2f(p.x - (i + 0.5) * cell, up - middle), vec2f(wide, high) / 2.0)), far / v.size.y);
}

fn line(p: vec2f) -> vec2f {
    let thick = 1.0 + v.thick * v.size.y * 0.05;
    let k = (v.count - 1.0) / v.size.x;
    let room = v.size.y - thick - 2.0;
    var up = v.size.y - thick / 2.0 - 1.0 - p.y;
    var top = room;
    if v.both > 0.5 {
        up = abs(p.y - v.size.y / 2.0);
        top = room / 2.0;
    }
    let y = max(curve(p.x * k), 0.0) * top;
    let slope = (max(curve(p.x * k + k), 0.0) * top - max(curve(p.x * k - k), 0.0) * top) / 2.0;
    let edge = cover(abs(up - y) / sqrt(1.0 + slope * slope) - thick / 2.0);
    let under = clamp(y - up + 0.5, 0.0, 1.0) * 0.3;
    return vec2f(max(edge, under), up / top);
}

fn wave(p: vec2f) -> vec2f {
    let thick = 1.0 + v.thick * v.size.y * 0.05;
    let step = v.size.x / (v.count - 1.0);
    let i = i32(floor(p.x / step));
    // steep parts reach over their neighbours
    let reach = i32(clamp(ceil(thick / step), 1.0, 8.0));
    var d = 1e9;
    for (var j = i - reach; j <= i + reach; j++) {
        let a = vec2f(f32(j) * step, (0.5 - value(j) * 0.48) * v.size.y);
        let b = vec2f(f32(j + 1) * step, (0.5 - value(j + 1) * 0.48) * v.size.y);
        let t = clamp(dot(p - a, b - a) / max(dot(b - a, b - a), 1e-6), 0.0, 1.0);
        d = min(d, length(p - a - t * (b - a)));
    }
    return vec2f(cover(d - thick / 2.0), abs(p.y / v.size.y - 0.5) * 2.0);
}

fn circle(p: vec2f) -> vec2f {
    let q = p - v.size / 2.0;
    let whole = min(v.size.x, v.size.y) / 2.0;
    let base = whole * select(0.5, 0.65, v.both > 0.5);
    let turn = 6.2831853 / v.count;
    // starts at the top and goes around with the clock
    var a = atan2(q.x, -q.y);
    a = select(a, a + 6.2831853, a < 0.0);
    let i = floor(a / turn);
    let off = a - (i + 0.5) * turn;
    let r = length(q);
    let wide = max(base * turn * v.thick, 1.0);
    let high = max(value(i32(i)) * (whole - base) * select(1.0, 2.0, v.both > 0.5), wide);
    let middle = select(base + high / 2.0, base, v.both > 0.5);
    let d = pill(vec2f(r * sin(off), r * cos(off) - middle), vec2f(wide, high) / 2.0);
    return vec2f(cover(d), abs(r - base) / (whole - base));
}

fn dots(p: vec2f) -> vec2f {
    let cell = vec2f(v.size.x / v.count, v.size.x / v.count);
    let up = v.size.y - p.y;
    var most = 0.0;
    // they rise a third of the height per second
    let climb = v.time * v.size.y / 3.0;
    let at = floor(vec2f(p.x, up - climb) / cell);
    for (var dx = -1.0; dx <= 1.0; dx += 1.0) {
        for (var dy = -1.0; dy <= 1.0; dy += 1.0) {
            let c = at + vec2f(dx, dy);
            if c.x < 0.0 || c.x >= v.count {
                continue;
            }
            let own = vec2f(random(c), random(c + vec2f(517.0, 91.0)));
            let sway = sin(v.time * (1.0 + own.x) + own.y * 6.28) * 0.15;
            let spot = (c + vec2f(0.5 + (own.x - 0.5) * 0.5 + sway, 0.5 + (own.y - 0.5) * 0.6)) * cell + vec2f(0.0, climb);
            let loud = value(i32(c.x));
            // big at the bottom, gone at the height of the tone
            let left = 1.0 - (spot.y / v.size.y) / max(loud, 1e-3);
            let r = cell.x * 0.5 * v.thick * (0.5 + 0.5 * own.y) * sqrt(clamp(left, 0.0, 1.0));
            if r > 0.3 {
                most = max(most, cover(length(vec2f(p.x, up) - spot) - r) * clamp(left * 4.0, 0.0, 1.0));
            }
        }
    }
    return vec2f(most, up / v.size.y);
}

@fragment fn visual_f(@builtin(position) at: vec4f) -> @location(0) vec4f {
    var r: vec2f;
    switch v.shown {
        case 1u: { r = line(at.xy); }
        case 2u: { r = wave(at.xy); }
        case 3u: { r = circle(at.xy); }
        case 4u: { r = dots(at.xy); }
        default: { r = bars(at.xy); }
    }
    // the colour also where nothing is covered, or the edges would turn dark when it is scaled
    let c = mix(v.one, v.two, clamp(r.y, 0.0, 1.0));
    return vec4f(c.rgb, c.a * r.x);
}
