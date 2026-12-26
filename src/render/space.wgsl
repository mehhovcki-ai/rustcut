// What happens to the finished picture of a layer in space: light, the edge where another one goes through it, and focus.
// All of it only depends on the pixel and on the plane the layer lies on.

struct Lamp {
    at: vec4f,      // where it is, or the way to it. Then 0 for a lamp, 1 for a sun, 2 for a soft light
    colour: vec4f,  // times its strength. Then how far it reaches in px
    more: vec4f,    // how dark its shadows are, and in which colour of the picture they are, -1 for none
}
struct How {
    ray: array<vec4f, 3>,   // a canvas pixel times these is the way it is seen in. Then where the camera is
    line: vec4f,            // a canvas pixel times this is 1 / distance. Then the light that is everywhere
    normal: vec4f,          // of the plane, on the side of the camera. Then how much it shines
    more: vec4f,            // px of room around the canvas, how many lights and cuts, 1 when only shadows are seen
    lens: vec4f,            // blurred by x + y / distance px, z at most. Then how many px one of the picture of shadows is wide
    place: vec4f,           // where the picture with the room around it begins on the canvas. Then how many looks a blur takes, and of how many
                            // canvas pixels a pixel of it is as wide
    cuts: array<vec4f, 8>,  // a canvas pixel times this is how far inside it is. Then 1 when the other half is drawn later
    lights: array<Lamp, 8>,
}
@group(0) @binding(0) var<uniform> e: How;
@group(0) @binding(1) var t0: texture_2d<f32>;
@group(0) @binding(2) var t1: texture_2d<f32>;
@group(0) @binding(3) var t2: texture_2d<f32>;
@group(0) @binding(4) var smp: sampler;

@vertex fn full_v(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}

// Both halves have the pixels on the edge between them. The one in front covers its share of them, and the one behind so
// much that both together are as dense as the whole layer.
fn cut(c: vec4f, p: vec2f) -> vec4f {
    var k = 1.0;
    for (var i = 0; i < i32(e.more.z); i++) {
        let inside = dot(e.cuts[i].xyz, vec3f(p, 1.0));
        if e.cuts[i].w < 0.5 {
            k *= clamp(inside + 0.5, 0.0, 1.0);
        } else {
            let other = clamp(0.5 - inside, 0.0, 1.0);
            let a = max(c.a, 1e-5);
            k *= select(clamp((1.0 - (1.0 - a) / max(1.0 - a * other, 1e-5)) / a, 0.0, 1.0), 0.0, other >= 1.0);
        }
    }
    return c * k;
}

@fragment fn finish_f(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    var c = textureLoad(t0, vec2i(pos.xy), 0);
    let p = pos.xy + e.place.xy;
    let lights = i32(e.more.y);
    if c.a <= 0.0 {
        return vec4f(0.0);
    }
    if lights > 0 {
        let px = vec3f(p, 1.0);
        let eye = vec3f(e.ray[0].w, e.ray[1].w, e.ray[2].w);
        let way = vec3f(dot(e.ray[0].xyz, px), dot(e.ray[1].xyz, px), dot(e.ray[2].xyz, px));
        let at = eye + way / max(dot(e.line.xyz, px), 1e-6);
        // where there is no shadow the picture is one white pixel
        let shade = textureSampleLevel(t1, smp, pos.xy / e.lens.w / vec2f(textureDimensions(t1)), 0.0);
        var all = vec3f(0.0);
        var open = vec3f(0.0);
        var shine = vec3f(0.0);
        for (var i = 0; i < lights; i++) {
            let l = e.lights[i];
            var to = l.at.xyz;
            var k = 1.0;
            if l.at.w < 0.5 {
                to -= at;
                // a quarter at twice the way, and not endless right at the lamp
                k = min(l.colour.a * l.colour.a / max(dot(to, to), 1.0), 4.0);
            }
            to = normalize(to);
            let face = dot(e.normal.xyz, to);
            k *= select(max(face, 0.0), face * 0.5 + 0.5, l.at.w > 1.5);
            var seen = 1.0;
            if l.more.y > -0.5 {
                let s = select(select(select(shade.w, shade.z, l.more.y < 2.5), shade.y, l.more.y < 1.5), shade.x, l.more.y < 0.5);
                seen = 1.0 - l.more.x * (1.0 - s);
            }
            all += l.colour.rgb * k * seen;
            open += l.colour.rgb * k;
            let mid = normalize(to + normalize(eye - at));
            shine += l.colour.rgb * pow(max(dot(e.normal.xyz, mid), 0.0), 60.0) * step(0.0, face) * seen;
        }
        let rest = e.line.w;
        all = rest + (1.0 - rest) * all;
        open = rest + (1.0 - rest) * open;
        if e.more.w > 0.5 {
            let grey = vec3f(0.2126, 0.7152, 0.0722);
            c = vec4f(0.0, 0.0, 0.0, c.a * clamp(1.0 - dot(all, grey) / max(dot(open, grey), 1e-4), 0.0, 1.0));
        } else {
            c = vec4f(min(c.rgb * all + shine * e.normal.w * c.a, vec3f(c.a)), c.a);
        }
    }
    return cut(c, p);
}

// a quarter of the size, each pixel out of all of the sixteen it covers
@fragment fn small_f(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(t0));
    var c = vec4f(0.0);
    for (var i = 0; i < 4; i++) {
        let by = vec2f(f32(i & 1), f32(i >> 1u)) * 2.0 - 1.0;
        c += textureSampleLevel(t0, smp, (pos.xy * 4.0 + by) / size, 0.0) * 0.25;
    }
    return c;
}

// The round opening of a lens: as wide as this pixel is out of focus. Wide ones are taken from smaller pictures, so nothing
// falls between the samples.
@fragment fn gather_f(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(t0));
    let at = pos.xy * e.place.w + e.more.x;
    let p = at + e.place.xy;
    let r = min(abs(e.lens.x + e.lens.y * dot(e.line.xyz, vec3f(p, 1.0))), e.lens.z);
    if r < 0.5 {
        return cut(textureLoad(t0, vec2i(at), 0), p);
    }
    let one = smoothstep(4.0, 8.0, r);
    let two = smoothstep(16.0, 32.0, r);
    var c = vec4f(0.0);
    // nothing anywhere around it: that is most of what lies beside a layer
    if r < 16.0 {
        let mid = vec2i(at / 16.0);
        let last = vec2i(textureDimensions(t2)) - 1;
        // light that a thick layer gives has a colour and no density
        var any = vec4f(0.0);
        for (var i = 0; i < 9; i++) {
            any += textureLoad(t2, clamp(mid + vec2i(i % 3 - 1, i / 3 - 1), vec2i(0), last), 0);
        }
        if dot(any, vec4f(1.0)) == 0.0 {
            return vec4f(0.0);
        }
    }
    let n = i32(e.place.z);
    for (var i = 0; i < n; i++) {
        let a = f32(i) * 2.3999632;
        let uv = (at + vec2f(cos(a), sin(a)) * sqrt((f32(i) + 0.5) / f32(n)) * r) / size;
        if one < 1.0 {
            c += textureSampleLevel(t0, smp, uv, 0.0) * (1.0 - one);
        }
        if one > 0.0 && two < 1.0 {
            c += textureSampleLevel(t1, smp, uv, 0.0) * one * (1.0 - two);
        }
        if two > 0.0 {
            c += textureSampleLevel(t2, smp, uv, 0.0) * two;
        }
    }
    return cut(c / f32(n), p);
}
