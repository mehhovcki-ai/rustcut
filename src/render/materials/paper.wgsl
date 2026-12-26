// turned, or one would see the squares the noise is made of
fn grainy(p: vec2f, salt: u32) -> f32 {
    let q = spun(p, 27.0);
    return (noise(q * 190.0, salt) - 0.5) * 0.9 * fine(190.0) + (noise(spun(p, 61.0) * 430.0, salt + 1u) - 0.5) * 0.9 * fine(430.0) + (noise(q * 70.0, salt + 2u) - 0.5) * 0.3;
}
// How the light falls on a sheet that was folded many times: every fold is a line, on its other side the paper leans
// another way. In the fold itself it is broken, dark on one side and light on the other.
fn folded(p: vec2f, salt: u32) -> f32 {
    var lean = 0.0;
    var broken = 0.0;
    // the paper gives way a little, so no line is quite straight
    let give = (vec2f(fog(p * 2.5, salt + 2u), fog(p * 2.5 + 9.0, salt + 2u)) - 0.5) * 0.11;
    for (var i = 0; i < 22; i++) {
        let at = vec2i(i, 0);
        let a = random(at, salt) * 360.0;
        let own = 0.35 + 0.65 * random(at, salt + 1u);
        let q = spun(p, a);
        let d = q.x - (random(at, salt + 3u) - 0.5) * 2.0 + dot(give, vec2f(cos(f32(i) * 2.4), sin(f32(i) * 2.4)));
        // each ends somewhere
        let here = smoothstep(0.0, 0.25, 0.75 - abs(q.y - (random(at, salt + 4u) - 0.5) * 1.6));
        let light = cos(radians(a - 230.0));
        lean += (smoothstep(-0.05, 0.05, d) - 0.5) * exp(-abs(d) * 4.5) * light * own * here;
        broken += (exp(-abs(d + 0.0016) * 700.0) - exp(-abs(d - 0.0016) * 700.0)) * own * here * select(-1.0, 1.0, light > 0.0);
    }
    return lean + broken * 0.35;
}

fn made(uv: vec2f) -> vec4f {
    let p = spot(uv);
    let salt = u32(v.variation) * 64u;
    var light = grainy(p, salt) * v.grain * 0.16 + (fog(p * 3.0, salt + 5u) - 0.5) * 0.06 * v.grain;
    if v.fibres > 0.0 {
        // short hairs, some light and some dark
        let cell = 0.055;
        // the four closest squares, no hair reaches further
        let i = vec2i(floor(p / cell - 0.5));
        for (var y = 0; y <= 1; y++) {
            for (var x = 0; x <= 1; x++) {
                let at = i + vec2i(x, y);
                let c = (vec2f(at) + 0.25 + 0.5 * vec2f(random(at, salt + 10u), random(at, salt + 11u))) * cell;
                let q = spun(p - c, random(at, salt + 12u) * 360.0);
                let long = cell * (0.25 + 0.5 * random(at, salt + 13u));
                let bend = (random(at, salt + 14u) - 0.5) * 30.0;
                let d = abs(q.y - bend * (q.x * q.x - long * long * 0.3));
                let there = cover(d - 0.0006) * smoothstep(long, long * 0.6, abs(q.x));
                light += there * (random(at, salt + 15u) - 0.62) * 0.5 * v.fibres;
            }
        }
    }
    if v.creases > 0.0 {
        // what turns to the light can not get much brighter than the paper is
        let fold = folded(p, salt + 30u) * 0.3;
        light += min(fold, 0.09 * tanh(fold / 0.09)) * v.creases;
    }
    let far = length((uv - 0.5) * vec2f(1.0, 1.0)) * 1.4142;
    light -= v.edges * 0.35 * smoothstep(0.45, 1.05, far);
    let c = clamp(v.colour.rgb * (1.0 + light) + dither(uv), vec3f(0.0), vec3f(1.0));
    return ink(vec4f(c, v.colour.a), 1.0);
}
