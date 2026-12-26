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

// HSL in turns. A grey has no hue, so callers should not use it to pick a hue.
fn to_hsl(c: vec3f) -> vec3f {
    let top = max(max(c.r, c.g), c.b);
    let bottom = min(min(c.r, c.g), c.b);
    let l = (top + bottom) * 0.5;
    let d = top - bottom;
    if d < 1e-5 {
        return vec3f(0.0, 0.0, l);
    }
    var h = (c.g - c.b) / d;
    if top != c.r {
        h = select(4.0 + (c.r - c.g) / d, 2.0 + (c.b - c.r) / d, top == c.g);
    }
    return vec3f(fract(h / 6.0), d / max(1.0 - abs(2.0 * l - 1.0), 1e-5), l);
}
fn from_hsl(h: f32, s: f32, l: f32) -> vec3f {
    let wave = abs(fract(vec3f(h) + vec3f(0.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0);
    let rgb = clamp(wave - 1.0, vec3f(0.0), vec3f(1.0));
    let chroma = (1.0 - abs(2.0 * l - 1.0)) * s;
    return (rgb - 0.5) * chroma + l;
}

// Red to the right, green top left, blue bottom left. Moving the wheel changes
// colour and its slider changes brightness. Also clamp points entered by hand.
fn wheel_tint(xy: vec2f) -> vec3f {
    let p = xy / max(length(xy), 1.0);
    let rgb = vec3f(p.x, -0.5 * p.x - 0.8660254 * p.y, -0.5 * p.x + 0.8660254 * p.y);
    return rgb - luma(rgb);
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
