// Pictures between two pictures. First where everything goes from one to the other and back, found on small
// versions and refined on larger ones. Then both are moved to the moment in between and put together.
struct Job {
    size: vec2f,  // of the picture this pass writes
    x: f32,       // how far from the first picture to the second
    flow: f32,    // 0: only lay both on top of each other
    rgba: f32,    // the pictures are rgba, nv12 otherwise
    top: f32,     // the smallest version, nothing is known yet
}
@group(0) @binding(0) var<uniform> job: Job;
@group(0) @binding(1) var smp: sampler;
@group(0) @binding(2) var t0: texture_2d<f32>;
@group(0) @binding(3) var t1: texture_2d<f32>;
@group(0) @binding(4) var t2: texture_2d<f32>;
@group(0) @binding(5) var t3: texture_2d<f32>;
@group(0) @binding(6) var there: texture_2d<f32>;
@group(0) @binding(7) var back: texture_2d<f32>;

@vertex fn full_v(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}

// brightness, small
@fragment fn gray_f(@builtin(position) p: vec4f) -> @location(0) vec4f {
    var sum = 0.0;
    for (var i = 0; i < 16; i++) {
        let c = textureSampleLevel(t0, smp, (p.xy + (vec2f(f32(i & 3), f32(i >> 2u)) - 1.5) / 4.0) / job.size, 0.0);
        sum += select(c.r, dot(c.rgb, vec3f(0.2126, 0.7152, 0.0722)) * c.a, job.rgba > 0.5);
    }
    return vec4f(sum / 16.0);
}
@fragment fn half_f(@builtin(position) p: vec4f) -> @location(0) vec4f {
    return textureSampleLevel(t0, smp, p.xy / job.size, 0.0);
}

// what surrounds the pixel in the first picture, without its average: a light that changes is no movement
var<private> mine: array<f32, 25>;
var<private> mean: f32;

fn spot(i: i32) -> vec2f {
    return vec2f(f32(i % 5 - 2), f32(i / 5 - 2)) / job.size;
}
fn learn(at: vec2f) {
    mean = 0.0;
    for (var i = 0; i < 25; i++) {
        mine[i] = textureSampleLevel(t0, smp, at + spot(i), 0.0).r;
        mean += mine[i] / 25.0;
    }
}
fn beyond(at: vec2f) -> f32 {
    let far = max(-at, at - 1.0);
    return max(max(far.x, far.y), 0.0);
}
// how different the surroundings are after moving by v
fn cost(at: vec2f, v: vec2f) -> f32 {
    var other: array<f32, 25>;
    var m = 0.0;
    for (var i = 0; i < 25; i++) {
        other[i] = textureSampleLevel(t1, smp, at + v + spot(i), 0.0).r;
        m += other[i] / 25.0;
    }
    var sum = 0.0;
    for (var i = 0; i < 25; i++) {
        sum += abs(mine[i] - mean - other[i] + m);
    }
    return sum / 25.0 + 0.3 * abs(mean - m) + min(beyond(at + v), 0.05);
}

// flow is kept as a part of the picture's size, with its cost
@fragment fn search_f(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let at = p.xy / job.size;
    learn(at);
    var best = vec2f(0.0);
    var low = cost(at, best);
    if job.top > 0.5 {
        for (var y = -4; y <= 4; y++) {
            for (var x = -4; x <= 4; x++) {
                let v = vec2f(f32(x), f32(y));
                let c = cost(at, v / job.size) + 0.0008 * length(v);
                if c < low { low = c; best = v / job.size; }
            }
        }
        return vec4f(best, low, 1.0);
    }
    let parent = textureSampleLevel(there, smp, at, 0.0).xy;
    low += 0.0015 * length(parent * job.size);
    let step = 1.0 / vec2f(textureDimensions(there));
    for (var i = 0; i < 5; i++) {
        let to = select(vec2f(f32(i & 1) * 2.0 - 1.0, f32(i >> 1u) * 2.0 - 1.0), vec2f(0.0), i == 4);
        let v = textureSampleLevel(there, smp, at + to * step, 0.0).xy;
        let c = cost(at, v) + 0.0015 * min(length((v - parent) * job.size), 8.0);
        if c < low { low = c; best = v; }
    }
    let start = best;
    for (var i = 0; i < 9; i++) {
        let v = start + vec2f(f32(i % 3 - 1), f32(i / 3 - 1)) / job.size;
        let c = cost(at, v) + 0.0015 * min(length((v - parent) * job.size), 8.0);
        if c < low { low = c; best = v; }
    }
    return vec4f(best, low, 1.0);
}

// parts of a pixel, by the slopes of the picture
@fragment fn refine_f(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let at = p.xy / job.size;
    let was = textureLoad(there, vec2i(p.xy), 0).xy;
    learn(at);
    var slope: array<vec2f, 25>;
    var h = vec3f(1e-3, 1e-3, 0.0);
    let one = 1.0 / job.size;
    for (var i = 0; i < 25; i++) {
        let q = at + spot(i);
        let g = 0.5 * vec2f(
            textureSampleLevel(t0, smp, q + vec2f(one.x, 0.0), 0.0).r - textureSampleLevel(t0, smp, q - vec2f(one.x, 0.0), 0.0).r,
            textureSampleLevel(t0, smp, q + vec2f(0.0, one.y), 0.0).r - textureSampleLevel(t0, smp, q - vec2f(0.0, one.y), 0.0).r);
        slope[i] = g;
        h += vec3f(g.x * g.x, g.y * g.y, g.x * g.y);
    }
    let det = h.x * h.y - h.z * h.z;
    var v = was;
    for (var n = 0; n < 3; n++) {
        var other: array<f32, 25>;
        var m = 0.0;
        for (var i = 0; i < 25; i++) {
            other[i] = textureSampleLevel(t1, smp, at + v + spot(i), 0.0).r;
            m += other[i] / 25.0;
        }
        var b = vec2f(0.0);
        for (var i = 0; i < 25; i++) {
            b += slope[i] * (other[i] - m - mine[i] + mean);
        }
        let d = -vec2f(h.y * b.x - h.z * b.y, h.x * b.y - h.z * b.x) / det;
        v += clamp(d, vec2f(-1.0), vec2f(1.0)) / job.size;
    }
    let before = cost(at, was);
    let after = cost(at, v);
    return select(vec4f(was, before, 1.0), vec4f(v, after, 1.0), after < before);
}

// Take the movement most neighbours of the same brightness agree on. Unlike an average this keeps edges.
@fragment fn calm_f(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let me = vec2i(p.xy);
    let most = vec2i(job.size) - 1;
    let own = textureLoad(t0, me, 0).r;
    var f: array<vec3f, 25>;
    var w: array<f32, 25>;
    for (var i = 0; i < 25; i++) {
        let q = clamp(me + vec2i(i % 5 - 2, i / 5 - 2), vec2i(0), most);
        f[i] = textureLoad(there, q, 0).xyz;
        w[i] = exp(-abs(textureLoad(t0, q, 0).r - own) * 10.0 - f[i].z * 40.0) + 1e-4;
    }
    var best = f[12];
    var low = 1e9;
    for (var i = 0; i < 25; i++) {
        var sum = 0.0;
        for (var j = 0; j < 25; j++) {
            sum += w[j] * length((f[i].xy - f[j].xy) * job.size);
        }
        if sum < low { low = sum; best = f[i]; }
    }
    return vec4f(best, 1.0);
}

// one of the pictures, colour times opacity
fn seen(second: bool, uv: vec2f) -> vec4f {
    if job.rgba > 0.5 {
        let c = select(textureSampleLevel(t0, smp, uv, 0.0), textureSampleLevel(t2, smp, uv, 0.0), second);
        return vec4f(c.rgb * c.a, c.a);
    }
    let at = uv + vec2f(0.5 / job.size.x, 0.0); // where nv12 has its colour
    let y = (select(textureSampleLevel(t0, smp, uv, 0.0).r, textureSampleLevel(t2, smp, uv, 0.0).r, second) * 255.0 - 16.0) / 219.0;
    let c = (select(textureSampleLevel(t1, smp, at, 0.0).rg, textureSampleLevel(t3, smp, at, 0.0).rg, second) * 255.0 - 128.0) / 224.0;
    return vec4f(clamp(vec3f(y + 1.5748 * c.y, y - 0.187324 * c.x - 0.468124 * c.y, y + 1.8556 * c.x), vec3f(0.0), vec3f(1.0)), 1.0);
}
fn bright(second: bool, uv: vec2f) -> f32 {
    let c = select(textureSampleLevel(t0, smp, uv, 0.0), textureSampleLevel(t2, smp, uv, 0.0), second);
    return select(c.r, dot(c.rgb, vec3f(0.2126, 0.7152, 0.0722)) * c.a, job.rgba > 0.5);
}

// All guesses about what is here and how likely each is. Mixing the likely ones leaves no hard edges between them.
var<private> sum: vec4f;
var<private> all: f32;

// could what is here come from moving by v?
fn guess(uv: vec2f, v: vec2f, rest: bool) {
    let pa = uv - v * job.x;
    let pb = uv + v * (1.0 - job.x);
    var off = 0.0;
    for (var i = 0; i < 9; i++) {
        let o = vec2f(f32(i % 3 - 1), f32(i / 3 - 1)) * 2.0 / job.size;
        off += abs(bright(false, pa + o) - bright(true, pb + o)) / 9.0;
    }
    // does each picture say the same about that place
    let tiny = vec2f(textureDimensions(there));
    var da = length((textureSampleLevel(there, smp, pa, 0.0).xy - v) * tiny) + 100.0 * beyond(pa);
    var db = length((textureSampleLevel(back, smp, pb, 0.0).xy + v) * tiny) + 100.0 * beyond(pb);
    if rest {
        // what stands still next to something that moves is easily taken along, so here the look alone decides
        da = min(da, 1.0);
        db = min(db, 1.0);
    }
    // something that is only in one of them can not look the same in both
    let score = min(off, 0.15) + 0.02 * min(min(da, db), 4.0) + 0.007 * min(max(da, db), 4.0);
    let likely = exp(-score * 60.0);
    let w = vec2f(1.0 - job.x, job.x) * (exp(-vec2f(da * da, db * db) / 2.0) + 0.02);
    sum += likely * (seen(false, pa) * w.x + seen(true, pb) * w.y) / (w.x + w.y);
    all += likely;
}

@fragment fn mix_f(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let uv = p.xy / job.size;
    let x = job.x;
    var c = mix(seen(false, uv), seen(true, uv), x);
    if job.flow > 0.5 {
        // where nothing fits the plain mix is the least wrong
        sum = c * exp(-0.12 * 60.0);
        all = exp(-0.12 * 60.0);
        // no movement at all is the first guess, then what both pictures say about this place and those around it
        guess(uv, vec2f(0.0), true);
        let step = 1.5 / vec2f(textureDimensions(there));
        for (var i = 0; i < 5; i++) {
            let to = select(vec2f(f32(i & 1) * 2.0 - 1.0, f32(i >> 1u) * 2.0 - 1.0), vec2f(0.0), i == 4) * step;
            var u = textureSampleLevel(there, smp, uv + to, 0.0).xy;
            var w = -textureSampleLevel(back, smp, uv + to, 0.0).xy;
            for (var n = 0; n < 2; n++) {
                u = textureSampleLevel(there, smp, uv + to - u * x, 0.0).xy;
                w = -textureSampleLevel(back, smp, uv + to + w * (1.0 - x), 0.0).xy;
            }
            guess(uv, u, false);
            guess(uv, w, false);
        }
        c = sum / all;
    }
    return vec4f(c.rgb / max(c.a, 1e-4), c.a);
}
