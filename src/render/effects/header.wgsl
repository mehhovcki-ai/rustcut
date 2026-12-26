// In front of every effect. After it come a struct `Values` with the values of the effect under their keys
// (number, angle f32, point vec2f, colour vec4f, switch and choice u32), then the file of the effect.
//
// A pass is `fn name(uv: vec2f) -> vec4f`. Colours are multiplied with their alpha, as they are in `src`.
// The texture is the picture with room around it, uv goes over all of it.

struct Env {
    rect: vec4f,    // the visible picture in uv, l t r b
    all: vec4f,     // the whole picture in uv, also what was cropped away
    size: vec2f,    // what this pass draws on, in pixels
    unit: f32,      // pixels of this pass in one canvas height
    time: f32,      // seconds since the clip began
    frame: i32,
    seed: u32,      // another number for every clip
    solid: u32,     // 1: a full rectangle that keeps its edges, 0: it may spread
    last: u32,
    mix: f32,
    none: vec3f,
}
@group(0) @binding(0) var<uniform> e: Env;
@group(0) @binding(1) var<uniform> v: Values;
@group(1) @binding(0) var src: texture_2d<f32>;   // what the pass before made
@group(1) @binding(1) var orig: texture_2d<f32>;  // what the effect was given
@group(1) @binding(2) var smp: sampler;
@group(1) @binding(3) var mask: texture_2d<f32>;  // where the effect is seen, as large as orig

@vertex fn full_v(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}

// a length to pixels of this pass
fn px(length: f32) -> f32 {
    return length * e.unit;
}
// a movement in pixels to one in uv
fn to_uv(d: vec2f) -> vec2f {
    return d / e.size;
}
// a point value to uv
fn point(p: vec2f) -> vec2f {
    return e.all.xy + (p + 0.5) * (e.all.zw - e.all.xy);
}
// degrees to a direction, clockwise from the right
fn towards(angle: f32) -> vec2f {
    return vec2f(cos(radians(angle)), sin(radians(angle)));
}

// where to look so that a full video goes on at its edges, transparent pictures just end
fn held(uv: vec2f, texel: vec2f) -> vec2f {
    if e.solid == 1u {
        return clamp(uv, e.rect.xy + 0.5 * texel, e.rect.zw - 0.5 * texel);
    }
    return uv;
}
fn src_at(uv: vec2f) -> vec4f {
    return textureSampleLevel(src, smp, held(uv, 1.0 / vec2f(textureDimensions(src))), 0.0);
}
fn orig_at(uv: vec2f) -> vec4f {
    return textureSampleLevel(orig, smp, held(uv, 1.0 / vec2f(textureDimensions(orig))), 0.0);
}
fn in_picture(uv: vec2f) -> bool {
    return all(uv >= e.rect.xy) && all(uv <= e.rect.zw);
}

fn luma(c: vec3f) -> f32 {
    return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}
// the colour without its alpha
fn pure(c: vec4f) -> vec3f {
    return c.rgb / max(c.a, 1e-5);
}
// top over under
fn over(top: vec4f, under: vec4f) -> vec4f {
    return top + under * (1.0 - top.a);
}
// weight in a blur that ends at 1
fn bell(x: f32) -> f32 {
    return exp(-3.0 * x * x);
}

// 0 to 1 from whole numbers, every graphics card gets the same
fn hash(a: u32) -> u32 {
    let x = a * 747796405u + 2891336453u;
    let y = ((x >> ((x >> 28u) + 4u)) ^ x) * 277803737u;
    return (y >> 22u) ^ y;
}
fn random(at: vec2i, salt: u32) -> f32 {
    return f32(hash(bitcast<u32>(at.x) + hash(bitcast<u32>(at.y) + hash(salt + e.seed))) & 0xffffffu) / 16777215.0;
}
// smooth random hills, one for every whole step of p
fn noise(p: vec2f, salt: u32) -> f32 {
    let i = vec2i(floor(p));
    let f = p - floor(p);
    let s = f * f * (3.0 - 2.0 * f);
    let top = mix(random(i, salt), random(i + vec2i(1, 0), salt), s.x);
    let low = mix(random(i + vec2i(0, 1), salt), random(i + vec2i(1, 1), salt), s.x);
    return mix(top, low, s.y);
}
// add to a colour with soft gradients, or they show steps
fn dither(uv: vec2f) -> f32 {
    return (random(vec2i(uv * e.size), 77u) - 0.5) / 255.0;
}

fn masked(uv: vec2f) -> f32 {
    return textureSampleLevel(mask, smp, uv, 0.0).r;
}
fn finish(c: vec4f, uv: vec2f) -> vec4f {
    if e.last == 0u {
        return c;
    }
    if e.solid == 1u && !in_picture(uv) {
        return vec4f(0.0);
    }
    return mix(textureSampleLevel(orig, smp, uv, 0.0), c, e.mix * masked(uv));
}
