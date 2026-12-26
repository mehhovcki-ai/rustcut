// After shader.wgsl: a layer that mixes with the picture below it. The formulas are those of the PDF and Photoshop.
@group(2) @binding(0) var below: texture_2d<f32>;

fn lum(c: vec3f) -> f32 {
    return dot(c, vec3f(0.3, 0.59, 0.11));
}
fn with_lum(c: vec3f, to: f32) -> vec3f {
    let x = c + (to - lum(c));
    let l = lum(x);
    let low = min(x.r, min(x.g, x.b));
    let high = max(x.r, max(x.g, x.b));
    var y = x;
    if low < 0.0 { y = l + (y - l) * l / max(l - low, 1e-6); }
    if high > 1.0 { y = l + (y - l) * (1.0 - l) / max(high - l, 1e-6); }
    return y;
}
fn sat(c: vec3f) -> f32 {
    return max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b));
}
fn with_sat(c: vec3f, to: f32) -> vec3f {
    let low = min(c.r, min(c.g, c.b));
    let s = sat(c);
    if s <= 0.0 { return vec3f(0.0); }
    return (c - low) * to / s;
}
fn burn(b: f32, s: f32) -> f32 {
    if b >= 1.0 { return 1.0; }
    if s <= 0.0 { return 0.0; }
    return 1.0 - min(1.0, (1.0 - b) / s);
}
fn dodge(b: f32, s: f32) -> f32 {
    if b <= 0.0 { return 0.0; }
    if s >= 1.0 { return 1.0; }
    return min(1.0, b / (1.0 - s));
}
fn hard(b: f32, s: f32) -> f32 {
    if s <= 0.5 { return 2.0 * b * s; }
    return 1.0 - 2.0 * (1.0 - b) * (1.0 - s);
}
fn soft(b: f32, s: f32) -> f32 {
    if s <= 0.5 { return b - (1.0 - 2.0 * s) * b * (1.0 - b); }
    var d = sqrt(b);
    if b <= 0.25 { d = ((16.0 * b - 12.0) * b + 4.0) * b; }
    return b + (2.0 * s - 1.0) * (d - b);
}
fn vivid(b: f32, s: f32) -> f32 {
    if s <= 0.5 { return burn(b, 2.0 * s); }
    return dodge(b, 2.0 * s - 1.0);
}

// one channel, the numbers are those of model/blend.rs
fn channel(mode: u32, b: f32, s: f32) -> f32 {
    switch mode {
        case 1u: { return min(b, s); }
        case 2u: { return b * s; }
        case 3u: { return burn(b, s); }
        case 4u: { return b + s - 1.0; }
        case 5u: { return max(b, s); }
        case 6u: { return b + s - b * s; }
        case 7u: { return dodge(b, s); }
        case 8u: { return b + s; }
        case 9u: { return hard(s, b); }
        case 10u: { return soft(b, s); }
        case 11u: { return hard(b, s); }
        case 12u: { return vivid(b, s); }
        case 13u: { return b + 2.0 * s - 1.0; }
        case 14u: { return clamp(b, 2.0 * s - 1.0, 2.0 * s); }
        case 15u: { return step(1.0, b + s); }
        case 16u: { return abs(b - s); }
        case 17u: { return b + s - 2.0 * b * s; }
        case 18u: { return b - s; }
        case 19u: { return b / max(s, 1e-4); }
        default: { return s; }
    }
}

fn blended(mode: u32, b: vec3f, s: vec3f) -> vec3f {
    switch mode {
        case 20u: { return with_lum(with_sat(s, sat(b)), lum(b)); }
        case 21u: { return with_lum(with_sat(b, sat(s)), lum(b)); }
        case 22u: { return with_lum(s, lum(b)); }
        case 23u: { return with_lum(b, lum(s)); }
        default: {
            let c = vec3f(channel(mode, b.r, s.r), channel(mode, b.g, s.g), channel(mode, b.b, s.b));
            return clamp(c, vec3f(0.0), vec3f(1.0));
        }
    }
}

@fragment fn blend_f(v: V) -> @location(0) vec4f {
    let top = layer_colour(v);
    if top.a <= 0.0 {
        return vec4f(0.0);
    }
    let under = textureLoad(below, vec2i(v.pos.xy), 0);
    let s = clamp(top.rgb / top.a, vec3f(0.0), vec3f(1.0));
    let b = clamp(under.rgb / max(under.a, 1e-5), vec3f(0.0), vec3f(1.0));
    // where there is nothing below it stays as it is
    return vec4f(mix(s, blended(u32(l.fx.w), b, s), under.a) * top.a, top.a);
}

// A canvas that was changed as a whole, on one that can be seen through: it takes the place of what is there.
@fragment fn adjust_f(v: V) -> @location(0) vec4f {
    _ = layer_colour(v);
    let under = textureLoad(below, vec2i(v.pos.xy), 0);
    let top = textureLoad(t0, vec2i(v.pos.xy), 0);
    let s = clamp(top.rgb / max(top.a, 1e-5), vec3f(0.0), vec3f(1.0));
    let b = clamp(under.rgb / max(under.a, 1e-5), vec3f(0.0), vec3f(1.0));
    return mix(under, vec4f(mix(s, blended(u32(l.fx.w), b, s), under.a) * top.a, top.a), much);
}
