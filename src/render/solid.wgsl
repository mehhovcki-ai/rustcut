// A layer in space that is thick. All there is of it is its picture: how far each place is from its outline is worked out once, and
// with that a line of sight finds the solid thing in a few steps, its edges and which way they face. So letters, shapes, emoji and
// photos are all the same, and nothing has to be made of triangles.
//
// "In the sheet" means pixels of that picture, x right, y down, z away from the viewer with 0 in the middle of the thickness.

struct Lamp {
    at: vec4f,      // where it is, or the way to it. Then 0 for a lamp, 1 for a sun, 2 for a soft light
    colour: vec4f,  // times its strength. Then how far it reaches in px
    more: vec4f,    // how dark its shadows are, in which colour of the picture they are, -1 for none, and how wide it is
}
struct Body {
    ray: array<vec4f, 3>,       // a canvas pixel times these is the way it is seen in. Then where the camera is
    round: array<vec4f, 3>,     // from a direction in the sheet to one in the world
    size: vec4f,                // of the sheet, its px in a canvas height, and its px in one of the picture of distances
    form: vec4f,                // half the thickness, the edge, 1 for a straight one, how many looks a pixel takes
    place: vec4f,               // where this picture begins on the canvas, how many moments, which material
    front: vec4f,               // colour, then 1 when it counts and not the picture
    side: vec4f,
    more: vec4f,                // polish, how much it shines, the light that is everywhere, how many lights
    rest: vec4f,                // glow, how many cuts, canvas size. For a shadow the last one is how many px one of it is wide
    line: vec4f,                // for a shadow: a canvas pixel times this is 1 / distance of what it falls on. Then how dark, and for
                                // the thing itself how many px one of the picture of shadows is wide
    cuts: array<vec4f, 8>,      // planes in the world, what is above 0 is seen
    lights: array<Lamp, 8>,
    moments: array<vec4f, 48>,  // a canvas pixel times three of these is the way in the sheet. Then where the camera is there
}
@group(0) @binding(0) var<uniform> b: Body;
@group(0) @binding(0) var<uniform> j: vec4f;    // for the distances: step, px of the sheet in one of these
@group(0) @binding(1) var skin: texture_2d<f32>;
@group(0) @binding(2) var shade: texture_2d<f32>;
@group(0) @binding(3) var apart: texture_2d<f32>;
@group(0) @binding(4) var below: texture_2d<f32>;
@group(0) @binding(5) var smp: sampler;

@vertex fn full_v(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}

// ---- how far it is to the outline: https://en.wikipedia.org/wiki/Jump_flooding_algorithm

fn dense(at: vec2f) -> f32 {
    let size = vec2f(textureDimensions(skin));
    let k = j.y * 0.5;
    var a = 0.0;
    for (var i = 0; i < 4; i++) {
        let by = vec2f(f32(i & 1), f32(i >> 1u)) * 2.0 - 1.0;
        a += textureSampleLevel(skin, smp, (at + by * k) / size, 0.0).a * 0.25;
    }
    return a;
}
// The way to the outline for those right beside it, in px of this picture. Then which way the outline faces there, 5 plus the
// angle and 0 when it knows none, and whether it is inside.
@fragment fn seed_f(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let at = pos.xy * j.y;
    let a = dense(at);
    let s = j.y;
    let g = vec2f(dense(at + vec2f(s, 0.0)) - dense(at - vec2f(s, 0.0)), dense(at + vec2f(0.0, s)) - dense(at - vec2f(0.0, s))) * 0.5;
    let steep = dot(g, g);
    let inside = select(0.0, 1.0, a >= 0.5);
    if steep > 1e-5 && a > 0.02 && a < 0.98 {
        // How far away the edge is that gets this dense when it is seen through so many samples: the bell curve turned around.
        // Then neighbours agree on where it is
        let wide = sqrt(0.3333 + 0.25 * s * s) / s;
        let way = -g / sqrt(steep) * wide * log(a / (1.0 - a)) / 1.7;
        // Only the one the outline goes through. Its neighbours guess a twentieth of a pixel beside it, and a straight side
        // would get waves from who of them is asked
        if max(abs(way.x), abs(way.y)) < 0.51 {
            return vec4f(way, 5.0 + atan2(g.y, g.x), inside);
        }
    }
    return vec4f(0.0, 0.0, 0.0, inside);
}
@fragment fn jump_f(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let at = vec2i(pos.xy);
    let size = vec2i(textureDimensions(skin));
    let own = textureLoad(skin, at, 0);
    var best = own;
    var least = select(1e12, dot(own.xy, own.xy), own.z > 0.5);
    for (var i = 0; i < 9; i++) {
        let by = vec2i(i % 3 - 1, i / 3 - 1) * i32(j.x);
        let q = at + by;
        if any(q < vec2i(0)) || any(q >= size) {
            continue;
        }
        let c = textureLoad(skin, q, 0);
        let way = c.xy + vec2f(by);
        let far = dot(way, way);
        if c.z > 0.5 && far < least {
            best = vec4f(way, c.z, own.w);
            least = far;
        }
    }
    return best;
}
// px of the sheet, below 0 inside
@fragment fn far_f(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let c = textureLoad(skin, vec2i(pos.xy), 0);
    // to the line there and not to the point on it, or round edges would have teeth
    let n = vec2f(cos(c.z - 5.0), sin(c.z - 5.0));
    let ahead = dot(c.xy, n);
    let aside = max(length(c.xy - n * ahead) - 0.75, 0.0);
    let far = select(4096.0, sqrt(ahead * ahead + aside * aside), c.z > 0.5) * j.y;
    return vec4f(select(far, -far, c.w > 0.5));
}

// The outline comes from pixels, and metal shows a wave of a tenth of one. A straight line stays what it is.
@fragment fn soft_f(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let at = vec2i(pos.xy);
    let last = vec2i(textureDimensions(skin)) - 1;
    var sum = 0.0;
    var all = 0.0;
    for (var i = 0; i < 25; i++) {
        let by = vec2i(i % 5 - 2, i / 5 - 2);
        let k = exp(-f32(dot(by, by)) / 2.0);
        sum += textureLoad(skin, clamp(at + by, vec2i(0), last), 0).x * k;
        all += k;
    }
    return vec4f(sum / all);
}

// ---- the solid thing

fn outline(p: vec2f) -> f32 {
    let k = b.size.w;
    let q = clamp(p, vec2f(0.5 * k), max(b.size.xy - 0.5 * k, vec2f(0.5 * k)));
    return textureSampleLevel(apart, smp, q / (vec2f(textureDimensions(apart)) * k), 0.0).x + length(p - q);
}
fn solid(p: vec3f) -> f32 {
    let u = outline(p.xy);
    let w = abs(p.z) - b.form.x;
    let e = b.form.y;
    if b.form.z > 0.5 {
        return max(max(u, w), (u + w + e) * 0.70710678);
    }
    let q = vec2f(u, w) + e;
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2f(0.0))) - e;
}
// which way the outline is, one long
fn away(p: vec2f) -> vec2f {
    let k = max(b.size.w, 1.0) * 1.5;
    let g = vec2f(outline(p + vec2f(k, 0.0)) - outline(p - vec2f(k, 0.0)), outline(p + vec2f(0.0, k)) - outline(p - vec2f(0.0, k)));
    return g / max(length(g), 1e-6);
}
// Where a line goes through the box around it, wider by `room`: from and to.
fn box(o: vec3f, d: vec3f, room: f32) -> vec2f {
    let safe = select(d, vec3f(1e-9), abs(d) < vec3f(1e-9));
    let a = (vec3f(-room, -room, -b.form.x - room) - o) / safe;
    let c = (vec3f(b.size.xy + room, b.form.x + room) - o) / safe;
    let low = min(a, c);
    let high = max(a, c);
    return vec2f(max(max(low.x, low.y), low.z), min(min(high.x, high.y), high.z));
}

// ---- what it is made of

// A studio that is always there, or metal would have nothing to mirror: a bright sky down to the horizon, a dark floor, a large
// light in the upper left and a strip on the right. `rough` washes it out.
fn studio(r: vec3f, rough: f32) -> f32 {
    let up = -r.y;
    let soft = 0.04 + rough * 0.7;
    let sky = mix(0.92, 0.42, clamp(up * 1.2, 0.0, 1.0));
    let ground = mix(0.10, 0.46, clamp(-up * 1.1, 0.0, 1.0));
    var c = mix(ground, sky, smoothstep(-soft, soft, up + 0.02));
    let lamp = dot(r, normalize(vec3f(-0.55, -0.62, -0.56)));
    c += 1.1 * smoothstep(0.93 - soft * 0.6, 0.97 + rough * 0.03, lamp) * (1.0 - 0.7 * rough);
    let strip = 1.0 - smoothstep(0.06, 0.08 + soft, abs(r.x - 0.72));
    c += 0.45 * strip * smoothstep(-0.5, 0.2, up) * (1.0 - 0.6 * rough);
    return mix(c, 0.62, rough * 0.55);
}

const KEY = vec3f(-0.3112, -0.5446, -0.7779);
fn turned(d: vec3f) -> vec3f {
    return normalize(vec3f(dot(b.round[0].xyz, d), dot(b.round[1].xyz, d), dot(b.round[2].xyz, d)));
}
fn open_at(at: vec2f, l: Lamp) -> f32 {
    if l.more.y < -0.5 {
        return 1.0;
    }
    let s = textureSampleLevel(shade, smp, at / b.line.w / vec2f(textureDimensions(shade)), 0.0);
    let c = select(select(select(s.w, s.z, l.more.y < 2.5), s.y, l.more.y < 1.5), s.x, l.more.y < 0.5);
    return 1.0 - l.more.x * (1.0 - c);
}

// colour and how dense it is, of the place `p` in the sheet, `at` in the world
fn seen(p: vec3f, at: vec3f, view: vec3f, pos: vec2f, canvas: vec2f) -> vec4f {
    let u = outline(p.xy);
    let w = abs(p.z) - b.form.x;
    let e = b.form.y;
    let way = away(p.xy);
    let face = select(1.0, -1.0, p.z < 0.0);
    // how much it faces to the side and to the front
    var turn = vec2f(0.0, 1.0);
    if b.form.z > 0.5 {
        let edge = (u + w + e) * 0.70710678;
        if edge > max(u, w) {
            turn = vec2f(0.70710678);
        } else if u > w {
            turn = vec2f(1.0, 0.0);
        }
    } else {
        let q = max(vec2f(u, w) + e, vec2f(0.0));
        if any(q > vec2f(1e-4)) {
            turn = q / length(q);
        } else if u > w {
            turn = vec2f(1.0, 0.0);
        }
    }
    let stuff = i32(b.place.w);
    var n = turned(vec3f(way * turn.x, face * turn.y));

    // its own colour a little inside of the outline, where the picture is dense
    let own = textureSampleLevel(skin, smp, (p.xy - way * max(u + 1.5, 0.0)) / b.size.xy, 0.0);
    var dense = clamp(own.a, 0.0, 1.0);
    var base = own.rgb / max(own.a, 1e-3);
    if b.front.w > 0.5 {
        base = b.front.rgb;
    }
    // the sides begin where the edge ends
    let side = smoothstep(0.9, 1.0, turn.x);
    if b.side.w > 0.5 {
        base = mix(base, b.side.rgb, side);
    }
    dense = max(dense, side);

    let polish = b.more.x;
    let nv = clamp(dot(n, view), 0.0, 1.0);
    let lights = i32(b.more.w);
    // without a light a face that looks at the camera of a new project is exactly as bright as its picture
    var lit = vec3f(0.42 + 0.58 * max(dot(n, KEY), 0.0) / 0.7779 + 0.18 * max(dot(n, -KEY), 0.0));
    var spot = vec3f(0.0);
    let sharp = mix(10.0, 220.0, polish * polish);
    let half_way = normalize(KEY + view);
    spot += pow(max(dot(n, half_way), 0.0), sharp);
    var around = 1.0;
    if lights > 0 {
        var all = vec3f(0.0);
        var open = vec3f(0.0);
        spot = vec3f(0.0);
        for (var i = 0; i < lights; i++) {
            let l = b.lights[i];
            var to = l.at.xyz;
            var k = 1.0;
            if l.at.w < 0.5 {
                to -= at;
                k = min(l.colour.a * l.colour.a / max(dot(to, to), 1.0), 4.0);
            }
            to = normalize(to);
            let c = dot(n, to);
            let s = open_at(pos, l);
            all += l.colour.rgb * k * select(max(c, 0.0), c * 0.5 + 0.5, l.at.w > 1.5) * s;
            open += l.colour.rgb * k;
            spot += l.colour.rgb * k * s * step(0.0, c) * pow(max(dot(n, normalize(to + view)), 0.0), sharp);
        }
        lit = b.more.z + (1.0 - b.more.z) * all;
        // in a dark room there is less to mirror
        around = clamp(b.more.z + (1.0 - b.more.z) * dot(open, vec3f(0.2126, 0.7152, 0.0722)), 0.0, 1.3);
    }

    let rough = 1.0 - polish;
    let edge_on = pow(1.0 - nv, 5.0);
    // a flat face would mirror a single spot of the studio, a real one is never that flat
    let bend = (p.xy / b.size.xy - 0.5) * vec2f(0.35, 0.9);
    let swell = normalize(n + turned(vec3f(1.0, 0.0, 0.0)) * bend.x * turn.y + turned(vec3f(0.0, 1.0, 0.0)) * bend.y * turn.y);
    let mirror = studio(reflect(-view, swell), rough) * around;
    var c = base * lit;
    if stuff == 1 {
        c = c * (1.0 - 0.25 * polish * edge_on) + spot * (0.12 + 0.6 * polish) + mirror * (0.04 + 0.96 * edge_on) * polish * 0.6;
    } else if stuff == 2 {
        let tint = mix(base, vec3f(1.0), edge_on * 0.6);
        c = tint * (0.16 * lit + mirror * 1.08) + tint * spot * 0.5 * polish;
        // where metal is brighter than white it gets lighter and not another colour
        c += max(max(c.r, max(c.g, c.b)) - 1.0, 0.0) * 0.7;
    } else if stuff == 3 {
        // what is behind it, seen through something thick
        let through = canvas - n.xy * b.rest.w * 0.05;
        let step = n.xy * b.rest.w * 0.004;
        let size = b.rest.zw;
        let mid = textureSampleLevel(below, smp, through / size, 0.0);
        let red = textureSampleLevel(below, smp, (through - step) / size, 0.0).r;
        let blue = textureSampleLevel(below, smp, (through + step) / size, 0.0).b;
        let frost = rough * 0.5;
        let tint = mix(vec3f(1.0), base, 0.45 + 0.4 * side);
        let rim = pow(1.0 - nv, 2.5);
        c = vec3f(red, mid.g, blue) * tint * (0.94 - 0.35 * rim) + base * lit * (0.06 + frost * 0.5);
        c += mirror * (0.14 + 0.75 * rim) + spot * 0.9 * polish + pow(1.0 - turn.y, 1.5) * 0.10 * around;
        let most = max(c.r, max(c.g, c.b));
        dense *= mix(max(mid.a, clamp(most + 0.12, 0.0, 1.0)), 1.0, mid.a);
    } else if stuff == 4 {
        let core = pow(nv, 3.0);
        c = mix(base * 0.8, mix(base, vec3f(1.0), 0.86), core);
    } else if stuff == 5 {
        let broad = pow(max(dot(n, half_way), 0.0), 9.0) * select(1.0, around, lights > 0);
        c = base * (0.25 + 0.75 * lit) * vec3f(1.05, 0.97, 0.92) + vec3f(1.0, 0.82, 0.66) * (broad * 0.16 + spot * 0.28 * polish);
        c += base * edge_on * 0.8;
    }
    // what is set for any layer in space
    c += spot * b.more.y;
    c += base * b.rest.x * select(0.55, 0.15, stuff == 4);
    c = clamp(c, vec3f(0.0), vec3f(1.0));
    return vec4f(c * dense, dense);
}

const SPOTS = array<vec2f, 4>(vec2f(-0.125, -0.375), vec2f(0.125, 0.375), vec2f(0.375, -0.125), vec2f(-0.375, 0.125));
const ORDER = vec4u(0xa280u, 0x6e4cu, 0x91b3u, 0x5d7fu);

fn row(i: i32, x: f32) -> vec4f {
    let count = i32(b.place.z);
    if count < 2 {
        return b.moments[i];
    }
    let k = clamp(i32(floor(x)), 0, count - 2);
    return mix(b.moments[k * 3 + i], b.moments[k * 3 + 3 + i], x - f32(k));
}

@fragment fn solid_f(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let px = pos.xy + b.place.xy;
    let looks = i32(b.form.w);
    let count = b.place.z;
    let cell = vec2u(pos.xy) & vec2u(3u);
    let turn = (f32((ORDER[cell.y] >> (cell.x * 4u)) & 15u) + 0.5) / 16.0;
    var sum = vec4f(0.0);
    for (var i = 0; i < looks; i++) {
        var by = SPOTS[i & 3];
        if looks > 4 {
            by = fract(vec2f(0.7548777, 0.5698403) * f32(i + 1)) - 0.5;
        }
        let here = vec3f(px + by, 1.0);
        // while the shutter is open it goes from the first moment to the last, each pixel looks at others of them
        let x = (f32(i) + turn) / f32(looks) * (count - 1.0);
        let m = array<vec4f, 3>(row(0, x), row(1, x), row(2, x));
        let o = vec3f(m[0].w, m[1].w, m[2].w);
        let d = vec3f(dot(m[0].xyz, here), dot(m[1].xyz, here), dot(m[2].xyz, here));
        let long = length(d);
        let eye = vec3f(b.ray[0].w, b.ray[1].w, b.ray[2].w);
        let way = vec3f(dot(b.ray[0].xyz, here), dot(b.ray[1].xyz, here), dot(b.ray[2].xyz, here));
        var c = vec4f(0.0);
        var ends = box(o, d, 0.0);
        ends.x = max(ends.x, 0.03);
        // only the part that is on the right side of others that go through it
        for (var k = 0; k < i32(b.rest.y); k++) {
            let there = dot(b.cuts[k].xyz, eye) + b.cuts[k].w;
            let more = dot(b.cuts[k].xyz, way);
            if abs(more) < 1e-9 {
                ends.y = select(ends.y, -1.0, there < 0.0);
            } else if more > 0.0 {
                ends.x = max(ends.x, -there / more);
            } else {
                ends.y = min(ends.y, -there / more);
            }
        }
        if ends.y > ends.x {
            var t = ends.x;
            var hit = false;
            for (var k = 0; k < 64; k++) {
                let far = solid(o + d * t);
                if far < 0.12 {
                    hit = true;
                    break;
                }
                t += max(far, 0.25) / long;
                if t > ends.y {
                    break;
                }
            }
            if hit {
                let view = -normalize(way);
                c = seen(o + d * t, eye + way * t, view, pos.xy, px);
            }
            // what is no thing lies around the middle of it: the light and the shadow that effects draw, a box half as dense. On the
            // front it would lie over what is turned away
            let flat = -o.z / d.z;
            if abs(d.z) > 1e-6 && flat >= ends.x && flat <= ends.y && c.a < 1.0 {
                let p = (o + d * flat).xy;
                if all(p > vec2f(0.0)) && all(p < b.size.xy) {
                    let thin = textureSampleLevel(skin, smp, p / b.size.xy, 0.0) * smoothstep(1.5, 4.0, outline(p));
                    c += thin * (1.0 - c.a);
                }
            }
        }
        if b.rest.x > 0.0 && c.a < 1.0 && abs(d.z) > 1e-6 {
            // light around it, more than there is room for in the picture
            let t = -o.z / d.z;
            if t > 0.0 {
                let p = (o + d * t).xy;
                let far = max(outline(p), 0.0) / b.size.z;
                let close = clamp(p, vec2f(0.0), b.size.xy);
                var tint = b.front.rgb;
                if b.front.w < 0.5 {
                    let own = textureSampleLevel(skin, smp, (close - away(close) * (outline(close) + 2.0)) / b.size.xy, 0.0);
                    tint = own.rgb / max(own.a, 1e-3);
                }
                let light = (exp(-far * 60.0) * 0.45 + exp(-far * 17.0) * 0.4) * b.rest.x * smoothstep(0.25, 0.1, far);
                // it adds to what is behind it, so it does not make it denser
                c += vec4f(tint * light * (1.0 - c.a), 0.0);
            }
        }
        sum += c;
    }
    return sum / f32(looks);
}

// The shadow of it on the plane of another layer: from every place there a line to the light, and how close it comes by.
@fragment fn cast_f(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let here = vec3f(pos.xy * b.rest.w + b.place.xy, 1.0);
    let near = dot(b.line.xyz, here);
    if near <= 1e-6 {
        return vec4f(1.0);
    }
    let eye = vec3f(b.ray[0].w, b.ray[1].w, b.ray[2].w);
    let at = eye + vec3f(dot(b.ray[0].xyz, here), dot(b.ray[1].xyz, here), dot(b.ray[2].xyz, here)) / near;
    let l = b.lights[0];
    var to = l.at.xyz;
    var all = 1e9;
    if l.at.w < 0.5 {
        to -= at;
        all = length(to);
    }
    to = normalize(to);
    let one = vec4f(at, 1.0);
    let o = vec3f(dot(b.moments[0], one), dot(b.moments[1], one), dot(b.moments[2], one));
    let d = vec3f(dot(b.moments[0].xyz, to), dot(b.moments[1].xyz, to), dot(b.moments[2].xyz, to));
    // px of the sheet in one of the world
    let k = length(d);
    let pixel = 0.7 / near;
    // how wide the light is seen for each px of the way
    let wide = l.more.z / select(all, 1.0, all > 1e8);
    let widest = box(o, d, 0.0);
    let room = (pixel + wide * max(widest.y, 0.0)) * k;
    var ends = box(o, d, min(room, 0.5 * b.size.z));
    ends = vec2f(max(ends.x, pixel), min(ends.y, all));
    var dark = 0.0;
    var t = ends.x;
    let least = (ends.y - ends.x) / 62.0;
    for (var i = 0; i < 64; i++) {
        if t >= ends.y {
            break;
        }
        let far = solid(o + d * t) / k;
        let r = max(wide * t, pixel);
        dark = max(dark, clamp(0.5 - 0.5 * far / r, 0.0, 1.0));
        if dark >= 1.0 {
            break;
        }
        t += max(max(abs(far) - r * 0.7, r * 0.3), least);
    }
    let left = 1.0 - dark * dark * (3.0 - 2.0 * dark) * b.line.w;
    let on = i32(l.more.y);
    return select(vec4f(1.0), vec4f(left), vec4<bool>(on == 0, on == 1, on == 2, on == 3));
}
