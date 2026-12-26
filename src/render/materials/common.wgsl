// What several materials need. After effects/header.wgsl, before the file of the material.

// size of the picture in canvas heights
fn span() -> vec2f {
    return e.size / e.unit;
}
// a pixel in canvas heights, the middle is 0
fn spot(uv: vec2f) -> vec2f {
    return (uv - 0.5) * span();
}
fn spun(p: vec2f, degrees: f32) -> vec2f {
    let a = radians(degrees);
    return vec2f(p.x * cos(a) + p.y * sin(a), p.y * cos(a) - p.x * sin(a));
}
// how much of the pixel is covered, from the distance to an edge in canvas heights
fn cover(d: f32) -> f32 {
    return clamp(0.5 - d * e.unit, 0.0, 1.0);
}
// a colour as it was chosen, `a` of it
fn ink(c: vec4f, a: f32) -> vec4f {
    return vec4f(c.rgb, 1.0) * c.a * a;
}
// light in front of a picture, neither gets brighter than white
fn shine(light: vec3f, c: vec4f) -> vec4f {
    let l = clamp(light, vec3f(0.0), vec3f(1.0));
    return vec4f(c.rgb + l * (1.0 - c.rgb), c.a + (1.0 - c.a) * max(l.r, max(l.g, l.b)));
}
// 0 when a detail this small would only flicker in the picture that is drawn, so the small player looks like the export
fn fine(times: f32) -> f32 {
    return clamp(e.unit / times - 1.0, 0.0, 1.0);
}
// noise with details of several sizes, about 0 to 1
fn fog(p: vec2f, salt: u32) -> f32 {
    var q = p;
    var sum = 0.0;
    var k = 0.5;
    for (var i = 0u; i < 5u; i++) {
        sum += noise(q, salt + i) * k;
        q = vec2f(q.x * 1.6 - q.y * 1.2, q.x * 1.2 + q.y * 1.6) + 5.3;
        k *= 0.5;
    }
    return sum / 0.96875;
}
fn soft_line(p: vec2f, a: vec2f, b: vec2f) -> f32 {
    let t = clamp(dot(p - a, b - a) / max(dot(b - a, b - a), 1e-9), 0.0, 1.0);
    return length(p - a - t * (b - a));
}
fn soft_box(p: vec2f, half: vec2f, r: f32) -> f32 {
    let q = abs(p) - half + r;
    return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// Figures one canvas height tall around the middle, `p` from -0.5 to 0.5 down. Gives the distance to the line of the pen.
fn bow(p: vec2f, c: vec2f, r: f32, middle: f32, half: f32) -> f32 {
    let q = spun(p - c, middle);
    if abs(atan2(q.y, q.x)) <= radians(half) {
        return abs(length(q) - r);
    }
    let end = vec2f(cos(radians(half)), sin(radians(half))) * r;
    return length(vec2f(q.x, abs(q.y)) - end);
}
fn figure(at: vec2f, n: i32) -> f32 {
    // a nine is a six on its head
    let p = select(at, -at, n == 9);
    switch n {
        case 0: { return abs(soft_box(p, vec2f(0.25, 0.5), 0.25)); }
        case 1: { return min(soft_line(p, vec2f(0.06, -0.5), vec2f(0.06, 0.5)), soft_line(p, vec2f(0.06, -0.5), vec2f(-0.15, -0.33))); }
        case 2: {
            let round = bow(p, vec2f(0.0, -0.25), 0.25, 288.4, 108.4);
            return min(round, min(soft_line(p, vec2f(0.2, -0.1), vec2f(-0.25, 0.5)), soft_line(p, vec2f(-0.25, 0.5), vec2f(0.25, 0.5))));
        }
        case 3: { return min(bow(p, vec2f(0.0, -0.265), 0.235, 322.0, 128.0), bow(p, vec2f(0.0, 0.235), 0.265, 38.0, 128.0)); }
        case 4: {
            let down = soft_line(p, vec2f(0.12, -0.5), vec2f(0.12, 0.5));
            return min(down, min(soft_line(p, vec2f(0.12, -0.5), vec2f(-0.27, 0.22)), soft_line(p, vec2f(-0.27, 0.22), vec2f(0.27, 0.22))));
        }
        case 5: {
            let hook = min(soft_line(p, vec2f(-0.19, -0.5), vec2f(0.21, -0.5)), soft_line(p, vec2f(-0.19, -0.5), vec2f(-0.221, 0.075)));
            return min(hook, bow(p, vec2f(0.0, 0.23), 0.27, 5.0, 150.0));
        }
        case 6, 9: { return min(abs(length(p - vec2f(0.0, 0.24)) - 0.26), soft_line(p, vec2f(-0.2294, 0.1176), vec2f(0.1, -0.5))); }
        case 7: { return min(soft_line(p, vec2f(-0.25, -0.5), vec2f(0.25, -0.5)), soft_line(p, vec2f(0.25, -0.5), vec2f(-0.08, 0.5))); }
        case 8: { return min(abs(length(p - vec2f(0.0, -0.265)) - 0.235), abs(length(p - vec2f(0.0, 0.235)) - 0.265)); }
        // a colon and a point
        case 10: { return min(length(p - vec2f(0.0, -0.2)), length(p - vec2f(0.0, 0.3))); }
        case 11: { return length(p - vec2f(0.0, 0.5)); }
        default: { return 9.0; }
    }
}
