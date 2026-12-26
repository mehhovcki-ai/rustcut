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
    turn: vec4f,    // for transitions, see transitions/header.wgsl, and for what is known about the footage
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

// there and back again at the edges, so the picture never ends
fn fold(uv: vec2f) -> vec2f {
    let size = e.rect.zw - e.rect.xy;
    let x = (uv - e.rect.xy) / size * 0.5;
    return e.rect.xy + (1.0 - abs(1.0 - 2.0 * fract(x))) * size;
}
// where a pixel is, seen from a point value, in canvas heights, and the way back
fn seen_from(uv: vec2f, p: vec2f) -> vec2f {
    return (uv - point(p)) * e.size / e.unit;
}
fn from_there(q: vec2f, p: vec2f) -> vec2f {
    return point(p) + q * e.unit / e.size;
}
fn rotated(p: vec2f, a: f32) -> vec2f {
    return vec2f(p.x * cos(a) - p.y * sin(a), p.x * sin(a) + p.y * cos(a));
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
// Too much light turns white. Cutting off every colour by itself would make orange yellow and yellow green.
fn burnt(rgb: vec3f) -> vec3f {
    let top = max(rgb.r, max(rgb.g, rgb.b));
    if top <= 1.0 {
        return rgb;
    }
    return mix(rgb / top, vec3f(1.0), 1.0 - 1.0 / top);
}
// Light on a picture. It adds up as light does, and stays inside of what is transparent.
fn lit(c: vec4f, light: vec3f) -> vec4f {
    let p = pure(c);
    return vec4f(burnt(sqrt(max(p * p + light, vec3f(0.0)))) * c.a, c.a);
}
// A `Tint`: how much more or less of red, green and blue that is, 1 at most, at the same brightness. The wheel is a vectorscope.
fn tint(p: vec2f) -> vec3f {
    let q = p / max(length(p), 1.0);
    return vec3f(1.5748 * q.y, -0.1873 * q.x - 0.4681 * q.y, 1.8556 * q.x) / 1.8556;
}
// Oklab, where a mix of two colours stays as strong as they are. Mixed as numbers blue and yellow would meet in grey.
fn to_lab(c: vec4f) -> vec4f {
    let l = select(pow((c.rgb + 0.055) / 1.055, vec3f(2.4)), c.rgb / 12.92, c.rgb <= vec3f(0.04045));
    let m = pow(max(vec3f(
        dot(l, vec3f(0.4122214708, 0.5363325363, 0.0514459929)),
        dot(l, vec3f(0.2119034982, 0.6806995451, 0.1073969566)),
        dot(l, vec3f(0.0883024619, 0.2817188376, 0.6299787005))), vec3f(0.0)), vec3f(1.0 / 3.0));
    return vec4f(
        dot(m, vec3f(0.2104542553, 0.7936177850, -0.0040720468)),
        dot(m, vec3f(1.9779984951, -2.4285922050, 0.4505937099)),
        dot(m, vec3f(0.0259040371, 0.7827717662, -0.8086757660)), c.a);
}
fn from_lab(c: vec4f) -> vec4f {
    let m = vec3f(
        c.x + 0.3963377774 * c.y + 0.2158037573 * c.z,
        c.x - 0.1055613458 * c.y - 0.0638541728 * c.z,
        c.x - 0.0894841775 * c.y - 1.2914855480 * c.z);
    let l = m * m * m;
    let r = clamp(vec3f(
        dot(l, vec3f(4.0767416621, -3.3077115913, 0.2309699292)),
        dot(l, vec3f(-1.2684380046, 2.6097574011, -0.3413193965)),
        dot(l, vec3f(-0.0041960863, -0.7034186147, 1.7076147010))), vec3f(0.0), vec3f(1.0));
    return vec4f(select(1.055 * pow(r, vec3f(1.0 / 2.4)) - 0.055, r * 12.92, r <= vec3f(0.0031308)), c.a);
}

// place `i` of `n` that are spread evenly over a disc of size 1
fn flower(i: i32, n: f32) -> vec2f {
    let a = f32(i) * 2.3999632;
    return sqrt((f32(i) + 0.5) / n) * vec2f(cos(a), sin(a));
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
// clouds of several sizes, about 0 to 1
fn clouds(p: vec2f, salt: u32) -> f32 {
    return (noise(p, salt) * 0.5 + noise(p * 2.03 + 7.1, salt) * 0.25 + noise(p * 4.1 + 3.7, salt) * 0.125 + noise(p * 8.3, salt) * 0.0625) / 0.9375;
}
// Another number between -0.5 and 0.5 for every pixel. Moves the samples of a long blur, else one sees single copies.
fn shake(uv: vec2f) -> f32 {
    return random(vec2i(uv * e.size), 9u) - 0.5;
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
