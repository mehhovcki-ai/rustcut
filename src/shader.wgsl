struct Layer {
    ax: vec4f,      // canvas px per u, canvas px per v
    origin: vec4f,  // canvas px of uv 0,0 and canvas size
    crop: vec4f,    // visible part of the picture in uv: l t r b
    window: vec4f,  // visible part of the canvas in px: l t r b
    more: vec4f,    // opacity, is rgba, flip x, flip y
    texel: vec4f,   // picture size in texels, taps per axis
}
@group(0) @binding(0) var<uniform> l: Layer;
@group(1) @binding(0) var t0: texture_2d<f32>;
@group(1) @binding(1) var t1: texture_2d<f32>;
@group(1) @binding(2) var smp: sampler;

struct V { @builtin(position) pos: vec4f, @location(0) uv: vec2f }

@vertex fn layer_v(@builtin(vertex_index) i: u32) -> V {
    let c = vec2f(f32(i & 1u), f32(i >> 1u));
    let px = vec2f(length(l.ax.xy), length(l.ax.zw));
    // one pixel wider on each side, so the edge can fade out
    let uv = mix(l.crop.xy - 1.0 / px, l.crop.zw + 1.0 / px, c);
    let p = l.origin.xy + uv.x * l.ax.xy + uv.y * l.ax.zw;
    var o: V;
    o.pos = vec4f(p.x / l.origin.z * 2.0 - 1.0, 1.0 - p.y / l.origin.w * 2.0, 0.0, 1.0);
    o.uv = uv;
    return o;
}

fn picture(uv: vec2f) -> vec4f {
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

@fragment fn layer_f(v: V) -> @location(0) vec4f {
    let px = vec2f(length(l.ax.xy), length(l.ax.zw));
    let inside = min(v.uv - l.crop.xy, l.crop.zw - v.uv) * px;
    let edge = clamp(min(inside.x, inside.y) + 0.5, 0.0, 1.0);
    let w = min(v.pos.xy - l.window.xy, l.window.zw - v.pos.xy);
    let a = edge * clamp(min(w.x, w.y) + 0.5, 0.0, 1.0) * l.more.x;

    var uv = clamp(v.uv, l.crop.xy, l.crop.zw);
    uv = select(uv, 1.0 - uv, l.more.zw > vec2f(0.5));
    let n = i32(l.texel.z);
    var sum = vec4f(0.0);
    for (var y = 0; y < n; y++) {
        for (var x = 0; x < n; x++) {
            let at = (vec2f(f32(x), f32(y)) + 0.5) / f32(n) - 0.5;
            sum += picture(uv + at / px);
        }
    }
    return sum / f32(n * n) * a;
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
