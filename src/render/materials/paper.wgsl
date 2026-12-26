fn grainy(p: vec2f, salt: u32) -> f32 {
    return (noise(p * 170.0, salt) - 0.5) * fine(170.0) + (noise(p * 430.0, salt + 1u) - 0.5) * 0.8 * fine(430.0) + (noise(p * 60.0, salt + 2u) - 0.5) * 0.6;
}
// Flat pieces that lean in some direction each. What one sees of a crumpled sheet is how the light falls on them.
fn pieces(p: vec2f, salt: u32) -> f32 {
    let i = floor(p);
    var near = vec2f(9.0);
    var lean = vec2f(0.0);
    var next = vec2f(0.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let c = i + vec2f(f32(x), f32(y));
            let at = vec2i(c);
            let d = p - c - vec2f(random(at, salt), random(at, salt + 1u));
            let a = random(at, salt + 2u) * 6.2831853;
            let far = length(d);
            let own = vec2f(cos(a), sin(a));
            if far < near.x {
                near = vec2f(far, near.x);
                next = lean;
                lean = own;
            } else if far < near.y {
                near.y = far;
                next = own;
            }
        }
    }
    let light = vec2f(-0.6, -0.8);
    // a fold is round, and catches a little more light
    let edge = near.y - near.x;
    return mix(dot(lean, light), dot(lean + next, light) * 0.5, 0.5 * exp(-18.0 * edge)) + 0.45 * exp(-40.0 * edge) * dot(lean - next, light);
}

fn made(uv: vec2f) -> vec4f {
    let p = spot(uv);
    let salt = u32(v.variation) * 64u;
    var light = grainy(p, salt) * v.grain * 0.16 + (fog(p * 3.0, salt + 5u) - 0.5) * 0.06 * v.grain;
    if v.fibres > 0.0 {
        // short hairs, some light and some dark
        let cell = 0.055;
        let i = vec2i(floor(p / cell));
        for (var y = -1; y <= 1; y++) {
            for (var x = -1; x <= 1; x++) {
                let at = i + vec2i(x, y);
                let c = (vec2f(at) + vec2f(random(at, salt + 10u), random(at, salt + 11u))) * cell;
                let q = spun(p - c, random(at, salt + 12u) * 360.0);
                let long = cell * (0.25 + 0.5 * random(at, salt + 13u));
                let bend = (random(at, salt + 14u) - 0.5) * 30.0;
                let d = abs(q.y - bend * (q.x * q.x - long * long * 0.3));
                let there = cover(d - 0.0004) * smoothstep(long, long * 0.6, abs(q.x));
                light += there * (random(at, salt + 15u) - 0.62) * 0.3 * v.fibres;
            }
        }
    }
    if v.creases > 0.0 {
        let q = p + (vec2f(fog(p * 5.0, salt + 20u), fog(p * 5.0, salt + 21u)) - 0.5) * 0.12;
        light += (pieces(q * 3.2, salt + 30u) * 0.6 + pieces(q * 7.0 + 3.0, salt + 34u) * 0.4) * 0.22 * v.creases;
    }
    let far = length((uv - 0.5) * vec2f(1.0, 1.0)) * 1.4142;
    light -= v.edges * 0.35 * smoothstep(0.45, 1.05, far);
    let c = clamp(v.colour.rgb * (1.0 + light) + dither(uv), vec3f(0.0), vec3f(1.0));
    return ink(vec4f(c, v.colour.a), 1.0);
}
