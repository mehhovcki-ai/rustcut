struct Layer {
    ax: vec4f,      // canvas px per u, canvas px per v
    origin: vec4f,  // canvas px of uv 0,0 and canvas size
    crop: vec4f,    // visible part of the picture in uv: l t r b
    window: vec4f,  // visible part of the canvas in px: l t r b
    more: vec4f,    // opacity, kind of picture (0 video, 1 rgba, 2 what effects made, 3 the same without anything transparent,
                    // 4 the finished canvas below, with its mask in t1), flip x, flip y
    texel: vec4f,   // picture size in texels, taps per axis
    // the rest is for animations
    depth: vec4f,   // distance to the viewer: change per u, per v, at uv 0,0. Then the letter to show, 0 for all
    mask: vec4f,    // second visible part of the picture in uv, with a soft edge
    iris: vec4f,    // round opening: centre in uv, radius in px. Then the width of the soft edge in px
    fx: vec4f,      // size of mosaic squares in px, how far strips jump in px, which strips, blend mode
    blur: vec4f,    // blur radius x y, red and blue shift x y, in canvas px
    fill: vec4f,    // shown instead of the picture when it is not transparent
}
@group(0) @binding(0) var<uniform> l: Layer;
@group(1) @binding(0) var t0: texture_2d<f32>;
@group(1) @binding(1) var t1: texture_2d<f32>;
@group(1) @binding(2) var smp: sampler;

struct V { @builtin(position) pos: vec4f, @location(0) uv: vec2f }

// transparent pictures spread over their edges, a full video keeps them
fn spreads() -> bool {
    return (l.more.y == 1.0 || l.more.y == 2.0) && (any(l.blur != vec4f(0.0)) || l.fx.y > 0.0);
}

@vertex fn layer_v(@builtin(vertex_index) i: u32) -> V {
    let c = vec2f(f32(i & 1u), f32(i >> 1u));
    let px = max(vec2f(length(l.ax.xy), length(l.ax.zw)), vec2f(0.001));
    // one pixel wider on each side, so the edge can fade out
    var wide = min(1.0 / px, vec2f(0.25));
    if spreads() {
        wide += (length(l.blur.xy) + length(l.blur.zw) + vec2f(l.fx.y, 0.0)) / max(px, vec2f(1.0));
    }
    let uv = mix(l.crop.xy - wide, l.crop.zw + wide, c);
    let p = l.origin.xy + uv.x * l.ax.xy + uv.y * l.ax.zw;
    let w = l.depth.z + dot(uv, l.depth.xy);
    var o: V;
    o.pos = vec4f(p.x / l.origin.z * 2.0 - w, w - p.y / l.origin.w * 2.0, 0.0, w);
    o.uv = uv;
    return o;
}

fn picture(uv: vec2f) -> vec4f {
    if l.more.y > 1.5 {
        return textureSampleLevel(t0, smp, uv, 0.0);
    }
    if l.more.y > 0.5 {
        let c = textureSampleLevel(t0, smp, uv, 0.0);
        return vec4f(c.rgb * c.a, c.a);
    }
    let y = (textureSampleLevel(t0, smp, uv, 0.0).r * 255.0 - 16.0) / 219.0;
    // nv12 colour samples sit on the left pixel of each pair
    let c = (textureSampleLevel(t1, smp, uv + vec2f(0.5 / l.texel.x, 0.0), 0.0).rg * 255.0 - 128.0) / 224.0;
    let rgb = vec3f(y + 1.5748 * c.y, y - 0.187324 * c.x - 0.468124 * c.y, y + 1.8556 * c.x);
    return vec4f(clamp(rgb, vec3f(0.0), vec3f(1.0)), 1.0);
}

// one sample of the visible part
fn tap(at: vec2f) -> vec4f {
    if spreads() && (any(at < l.crop.xy) || any(at > l.crop.zw)) {
        return vec4f(0.0);
    }
    var uv = clamp(at, l.crop.xy, l.crop.zw);
    uv = select(uv, 1.0 - uv, l.more.zw > vec2f(0.5));
    if l.depth.w > 0.5 {
        let n = textureLoad(t1, clamp(vec2i(floor(uv * l.texel.xy)), vec2i(0), vec2i(l.texel.xy) - 1), 0).rg * 255.0;
        if abs(n.r + n.g * 256.0 - l.depth.w) > 0.5 {
            return vec4f(0.0);
        }
    }
    return picture(uv);
}

// whole numbers, so every graphics card gets the same
fn random(a: u32) -> f32 {
    var x = a * 747796405u + 2891336453u;
    x = ((x >> ((x >> 28u) + 4u)) ^ x) * 277803737u;
    return f32(((x >> 22u) ^ x) & 0xffffu) / 65535.0;
}

// movement on the canvas in px to movement on the picture
fn to_uv(d: vec2f) -> vec2f {
    return vec2f(dot(d, l.ax.xy) / max(dot(l.ax.xy, l.ax.xy), 1e-6), dot(d, l.ax.zw) / max(dot(l.ax.zw, l.ax.zw), 1e-6));
}

// all samples for one pixel
fn look(at: vec2f, px: vec2f) -> vec4f {
    var sum = vec4f(0.0);
    if any(l.blur.xy > vec2f(0.0)) {
        // a sunflower of samples, denser and heavier in the middle
        var all = 0.0;
        for (var i = 0; i < 64; i++) {
            let r = sqrt((f32(i) + 0.5) / 64.0);
            let a = f32(i) * 2.3999632;
            let k = exp(-2.5 * r * r);
            sum += tap(at + to_uv(vec2f(cos(a), sin(a)) * r * l.blur.xy)) * k;
            all += k;
        }
        return sum / all;
    }
    var uv = at;
    var size = 1.0 / px;
    var n = i32(l.texel.z);
    if n > 1 && any(l.depth.xy != vec2f(0.0)) {
        // that many are for its far end, close by a pixel has less of the picture in it
        let steps = l.texel.xy / px;
        n = clamp(i32(ceil(max(steps.x, steps.y) - 0.01)), 1, n);
    }
    if l.fx.x > 1.0 {
        size = l.fx.x / px;
        uv = l.iris.xy + (floor((at - l.iris.xy) / size) + 0.5) * size;
        n = 6;
    }
    for (var y = 0; y < n; y++) {
        for (var x = 0; x < n; x++) {
            sum += tap(uv + ((vec2f(f32(x), f32(y)) + 0.5) / f32(n) - 0.5) * size);
        }
    }
    return sum / f32(n * n);
}

// how much of a finished canvas (4) is taken
var<private> much: f32;

fn layer_colour(v: V) -> vec4f {
    var px = vec2f(length(l.ax.xy), length(l.ax.zw));
    let across = dpdx(v.uv);
    let down = dpdy(v.uv);
    if any(l.depth.xy != vec2f(0.0)) {
        // with perspective the size changes from pixel to pixel
        px = 1.0 / max(vec2f(length(vec2f(across.x, down.x)), length(vec2f(across.y, down.y))), vec2f(1e-6));
    }
    let inside = min(v.uv - l.crop.xy, l.crop.zw - v.uv) * px;
    let edge = select(clamp(min(inside.x, inside.y) + 0.5, 0.0, 1.0), 1.0, spreads());
    let w = min(v.pos.xy - l.window.xy, l.window.zw - v.pos.xy);
    let open = min(v.uv - l.mask.xy, l.mask.zw - v.uv) * px;
    let ring = l.iris.z - length((v.uv - l.iris.xy) * px);
    let soft = smoothstep(0.0, 1.0, min(min(open.x, open.y), ring) / l.iris.w + 0.5);
    let a = edge * soft * clamp(min(w.x, w.y) + 0.5, 0.0, 1.0) * l.more.x;
    if l.fill.a > 0.0 {
        return l.fill * a;
    }
    if l.more.y > 3.5 {
        much = textureSampleLevel(t1, smp, v.uv, 0.0).r * a;
        return textureLoad(t0, vec2i(v.pos.xy), 0) * much;
    }

    var uv = v.uv;
    if l.fx.y > 0.0 {
        // strips of different height, some of them jump
        let row = (uv.y - l.crop.y) / (l.crop.w - l.crop.y) * 6.0;
        let seed = u32(l.fx.z) * 64u;
        let strip = u32(clamp(floor(row + random(seed) + 0.8 * sin(row * 2.0 + random(seed + 1u) * 6.28)), 0.0, 20.0)) + seed + 2u;
        if random(strip) > 0.6 {
            uv.x += (random(strip + 32u) - 0.5) * l.fx.y / px.x;
            if l.more.y < 0.5 || l.more.y > 2.5 {
                uv.x = l.crop.x + fract((uv.x - l.crop.x) / (l.crop.z - l.crop.x)) * (l.crop.z - l.crop.x);
            }
        }
    }
    var c = look(uv, px);
    if any(l.blur.zw != vec2f(0.0)) {
        let s = to_uv(l.blur.zw);
        let red = look(uv + s, px);
        let blue = look(uv - s, px);
        c = vec4f(red.r, c.g, blue.b, max(c.a, max(red.a, blue.a)));
    }
    return c * a;
}
@fragment fn layer_f(v: V) -> @location(0) vec4f {
    return layer_colour(v);
}

// finished picture to nv12 for the encoder
@group(0) @binding(0) var done: texture_2d<f32>;

@vertex fn full_v(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}
@fragment fn luma_f(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let c = textureLoad(done, vec2i(p.xy), 0).rgb;
    return vec4f((16.0 + 219.0 * dot(c, vec3f(0.2126, 0.7152, 0.0722))) / 255.0);
}
@fragment fn chroma_f(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let at = vec2i(p.xy) * 2;
    let top = vec2i(textureDimensions(done)) - 1;
    var c = vec3f(0.0);
    for (var x = -1; x <= 1; x++) {
        for (var y = 0; y <= 1; y++) {
            c += textureLoad(done, clamp(at + vec2i(x, y), vec2i(0), top), 0).rgb * f32(2 - abs(x)) / 8.0;
        }
    }
    let y = dot(c, vec3f(0.2126, 0.7152, 0.0722));
    return vec4f((128.0 + 224.0 * (c.b - y) / 1.8556) / 255.0, (128.0 + 224.0 * (c.r - y) / 1.5748) / 255.0, 0.0, 1.0);
}
