fn made(uv: vec2f) -> vec4f {
    // slowly to and fro, never the same way
    let t = e.time * 0.6;
    let sway = v.moves * vec3f(sin(t), sin(t * 0.73 + 1.0), sin(t * 0.41 + 2.0));
    let p = spot(uv) - (v.centre + sway.yz * 0.2) * span();
    let way = towards(v.angle + sway.x * 25.0);
    let size = max(v.size, 0.01);
    // from corner to corner, whatever the shape of the canvas
    var x = dot(p, way) / dot(abs(way), span()) / size + 0.5 + sway.z * 0.12;
    if v.shape == 1u {
        x = length(p) / (length(span()) * 0.5 * size) + sway.z * 0.1;
    } else if v.shape == 2u {
        // there and back, or it would have an edge
        let q = spun(p, v.angle + sway.x * 60.0);
        x = abs(atan2(q.y, q.x)) / 3.14159265 / size;
    }
    let last = f32(v.count + 1u);
    x = clamp(x, 0.0, 1.0) * last;
    var c = array(to_lab(v.one), to_lab(v.two), to_lab(v.three), to_lab(v.four));
    let i = min(u32(x), v.count);
    var out = from_lab(mix(c[i], c[i + 1u], x - f32(i)));
    out = vec4f(clamp(out.rgb + dither(uv), vec3f(0.0), vec3f(1.0)), out.a);
    return ink(out, 1.0);
}
