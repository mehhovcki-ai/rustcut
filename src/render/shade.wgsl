
// The shadow of a layer on the plane of another one: the layer itself, seen as it falls there. shader.wgsl is in front of
// this, but some of its values mean something else here:
// blur: how far the light reaches around an edge for a pixel of height, in uv. Then 1 / the height of the lamp, and which light it is
// fill: uv times this is the height above the plane, iris: divided by uv times this. Then how many looks a pixel takes at most
// neighbours are as far apart as they can be
const ORDER = vec4u(0xa280u, 0x6e4cu, 0x91b3u, 0x5d7fu);

fn height(uv: vec2f) -> f32 {
    return dot(l.fill.xyz, vec3f(uv, 1.0)) / dot(l.iris.xyz, vec3f(uv, 1.0));
}

@vertex fn shade_v(@builtin(vertex_index) i: u32) -> V {
    let c = vec2f(f32(i & 1u), f32(i >> 1u));
    let high = max(max(height(l.crop.xy), height(l.crop.zw)), max(height(l.crop.zy), height(l.crop.xw)));
    // room for the soft edge, and a little for a hard one
    let uv = mix(l.crop.xy, l.crop.zw, c) + (c * 2.0 - 1.0) * (l.blur.xy * max(high, 0.0) * 1.2 + 0.01 * (l.crop.zw - l.crop.xy));
    let p = l.origin.xy + uv.x * l.ax.xy + uv.y * l.ax.zw;
    let w = l.depth.z + dot(uv, l.depth.xy);
    var o: V;
    o.pos = vec4f(p.x / l.origin.z * 2.0 - w, w - p.y / l.origin.w * 2.0, 0.0, w);
    o.uv = uv;
    return o;
}

fn covers(uv: vec2f) -> f32 {
    if any(uv < max(l.crop.xy, l.mask.xy)) || any(uv > min(l.crop.zw, l.mask.zw)) {
        return 0.0;
    }
    if l.more.y < 0.5 || l.more.y > 2.5 {
        return 1.0;
    }
    return tap(uv).a;
}

@fragment fn shade_f(v: V) -> @location(0) vec4f {
    let pixel = (abs(dpdx(v.uv)) + abs(dpdy(v.uv))) * 0.5;
    let h = height(v.uv);
    // below the plane, or above the lamp
    if h <= 0.0 || h * l.blur.z >= 1.0 {
        return vec4f(1.0);
    }
    let r = max(l.blur.xy * h, pixel);
    if any(v.uv + r < l.crop.xy) || any(v.uv - r > l.crop.zw) {
        return vec4f(1.0);
    }
    // Turned from pixel to pixel in a pattern of 4 x 4, or one would see copies of the edge. It is too fine to be seen itself.
    let spot = vec2u(v.pos.xy) & vec2u(3u);
    let turn = f32((ORDER[spot.y] >> (spot.x * 4u)) & 15u) / 16.0 * 6.2831853;
    // a hard edge needs few looks, a soft one many
    let wide = max(r.x / max(pixel.x, 1e-9), r.y / max(pixel.y, 1e-9));
    let n = min(clamp(i32(wide * 6.0), 8, 64), i32(l.iris.w));
    var a = 0.0;
    for (var i = 0; i < n; i++) {
        let way = f32(i) * 2.3999632 + turn;
        a += covers(v.uv + vec2f(cos(way), sin(way)) * sqrt((f32(i) + 0.5) / f32(n)) * r);
    }
    let left = 1.0 - a / f32(n) * l.more.x;
    let on = i32(l.blur.w);
    return select(vec4f(1.0), vec4f(left), vec4<bool>(on == 0, on == 1, on == 2, on == 3));
}
