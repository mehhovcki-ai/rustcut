// Outlines to a picture that says how much is seen. First every pixel learns how often the outline goes around it and how
// far away it is, which makes sharp edges at any size and lets the outline grow or shrink. Then the edge is softened, on a
// smaller picture when it is wide, and the masks are put together one after the other.
struct Job {
    size: vec2f,    // of what is drawn on, in pixels
    part: vec4f,    // what of the picture before belongs to it: left, top, width and height in uv
    way: vec2f,     // pixels to the next sample of the blur
    reach: f32,     // half the width of the soft edge in pixels
    expand: f32,
    opacity: f32,
    invert: f32,
    raw: f32,       // the picture before still has distances
    none: f32,
}
@group(0) @binding(0) var<uniform> job: Job;
@group(0) @binding(1) var before: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;

struct V {
    @builtin(position) pos: vec4f,
    @location(0) @interpolate(flat) a: vec2f,
    @location(1) @interpolate(flat) b: vec2f,
    @location(2) @interpolate(flat) line: f32,
}

// the surface as a fan of triangles that count, and around every line a strip that measures
@vertex fn shape_v(@location(0) at: vec2f, @location(1) a: vec2f, @location(2) b: vec2f, @location(3) line: f32) -> V {
    return V(vec4f(at.x / job.size.x * 2.0 - 1.0, 1.0 - at.y / job.size.y * 2.0, 0.0, 1.0), a, b, line);
}
// red adds up, alpha keeps the smallest
@fragment fn shape_f(v: V) -> @location(0) vec4f {
    if v.line < 0.5 {
        return vec4f(1.0, 0.0, 0.0, 10000.0);
    }
    let way = v.b - v.a;
    let to = v.pos.xy - v.a;
    return vec4f(0.0, 0.0, 0.0, length(to - way * clamp(dot(to, way) / max(dot(way, way), 1e-9), 0.0, 1.0)));
}

@vertex fn full_v(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}

fn seen(c: vec4f) -> f32 {
    if job.raw < 0.5 {
        return c.r;
    }
    // where the outline crosses itself there is a hole, so every line is an edge
    let inside = fract(c.r * 0.5) > 0.25;
    return clamp(select(-c.a, c.a, inside) + job.expand + 0.5, 0.0, 1.0);
}

@fragment fn soft_f(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let most = vec2i(textureDimensions(before)) - 1;
    var sum = 0.0;
    var all = 0.0;
    for (var i = -16; i <= 16; i++) {
        let x = f32(i) / max(job.reach, 1e-3);
        if abs(x) <= 1.0 {
            let k = exp(-3.0 * x * x);
            sum += k * seen(textureLoad(before, clamp(vec2i(p.xy) + vec2i(job.way) * i, vec2i(0), most), 0));
            all += k;
        }
    }
    return vec4f(sum / all);
}

@fragment fn join_f(@builtin(position) p: vec4f) -> @location(0) vec4f {
    var s = 0.0;
    if job.raw > 0.5 {
        s = seen(textureLoad(before, vec2i(p.xy), 0));
    } else {
        s = textureSampleLevel(before, smp, job.part.xy + p.xy / job.size * job.part.zw, 0.0).r;
    }
    return vec4f(select(s, 1.0 - s, job.invert > 0.5) * job.opacity);
}
