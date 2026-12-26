// The film catches fire: holes with glowing edges eat the old picture.
fn burn(uv: vec2f) -> vec4f {
    let p = square(uv) / (0.25 + v.size * 1.5);
    let bend = vec2f(clouds(p * 3.0, 31u), clouds(p * 3.0 + 17.0, 32u)) - 0.5;
    // large holes, and a rough edge that flickers a little
    let hill = clouds(p * 1.7 + bend * 0.5, 33u) * 0.8 + clouds(p * 9.0 + bend + e.time * 0.7, 34u) * 0.2;
    let at = clamp((hill - 0.25) * 2.0, 0.0, 1.0);
    let wide = 0.03 + 0.17 * v.glow;
    // d: 0 where the hole ends, growing into the film
    let d = at - now() * (1.0 + 2.5 * wide) + 1.2 * wide;
    var film = old_at(uv);
    // brown and wrinkled before it burns
    let heat = smoothstep(wide * 4.0, 0.0, d);
    let brown = luma(pure(film)) * vec3f(0.55, 0.28, 0.1);
    film = vec4f(mix(pure(film), brown, heat * 0.9) * (1.0 - 0.75 * smoothstep(wide * 1.6, wide * 0.3, d)) * film.a, film.a);
    let hole = smoothstep(0.5, -0.5, d * e.size.y * 0.12);
    var c = cross(film, new_at(uv), hole);
    // the edge glows, from nearly white over the colour to nothing
    let on = smoothstep(0.0, 0.04, now()) * smoothstep(1.0, 0.94, now());
    let core = exp(-pow(d / wide * 3.2, 2.0));
    let halo = exp(-abs(d) / wide * 2.0);
    let light = (vec3f(1.0, 0.8, 0.45) * core * 1.4 + v.colour.rgb * halo * 0.9) * v.colour.a * on;
    c = lit(c, light);
    return c;
}
