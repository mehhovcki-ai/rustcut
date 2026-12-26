//! Flat things seen in perspective: which plane goes from four corners to four others, and equations with a few unknowns.

/// a flat transform with perspective, rows first
pub type Mat = [[f64; 3]; 3];
pub type P = [f64; 2];

/// `b` first, then `a`
pub fn mul(a: &Mat, b: &Mat) -> Mat {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|i| a[r][i] * b[i][c]).sum()))
}

pub fn at(m: &Mat, [x, y]: P) -> P {
    let [a, b, d] = [0, 1, 2].map(|i| m[i][0] * x + m[i][1] * y + m[i][2]);
    [a / d, b / d]
}

pub fn undo(m: &Mat) -> Option<Mat> {
    let c = |a: usize, b: usize, i: usize, j: usize| m[a][i] * m[b][j] - m[a][j] * m[b][i];
    let det = m[0][0] * c(1, 2, 1, 2) - m[0][1] * c(1, 2, 0, 2) + m[0][2] * c(1, 2, 0, 1);
    let inv = [
        [c(1, 2, 1, 2), -c(0, 2, 1, 2), c(0, 1, 1, 2)],
        [-c(1, 2, 0, 2), c(0, 2, 0, 2), -c(0, 1, 0, 2)],
        [c(1, 2, 0, 1), -c(0, 2, 0, 1), c(0, 1, 0, 1)],
    ];
    (det.abs() > 1e-12).then(|| inv.map(|r| r.map(|v| v / det)))
}

/// `N` equations with `N` unknowns
pub fn solve<const N: usize>(mut m: [[f64; N]; N], mut to: [f64; N]) -> Option<[f64; N]> {
    for i in 0..N {
        let best = (i..N).max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs()))?;
        m.swap(i, best);
        to.swap(i, best);
        if m[i][i].abs() < 1e-12 {
            return None;
        }
        for r in 0..N {
            if r != i {
                let k = m[r][i] / m[i][i];
                let line = m[i];
                m[r].iter_mut().zip(line).for_each(|(v, l)| *v -= k * l);
                to[r] -= k * to[i];
            }
        }
    }
    Some(std::array::from_fn(|i| to[i] / m[i][i]))
}

/// The corners of the box, clockwise from the top left one
pub const BOX: [P; 4] = [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]];

/// what lays the box onto four corners
pub fn onto(q: &[P; 4]) -> Option<Mat> {
    homography(&BOX, q, |_| 1.0)
}

pub fn corners(m: &Mat) -> [P; 4] {
    BOX.map(|p| at(m, p))
}

/// Which plane goes from `a` to `b`, the best one when there are more than four points. `weight` says how much each counts.
pub fn homography(a: &[P], b: &[P], weight: impl Fn(usize) -> f64) -> Option<Mat> {
    // both around their middle, or the numbers get out of hand
    let frame = |p: &[P]| {
        let n = p.len() as f64;
        let mid = [0, 1].map(|i| p.iter().map(|p| p[i]).sum::<f64>() / n);
        let far = p.iter().map(|p| (p[0] - mid[0]).hypot(p[1] - mid[1])).sum::<f64>() / n;
        (mid, far.max(1e-9))
    };
    let ((ma, fa), (mb, fb)) = (frame(a), frame(b));
    let (mut m, mut to) = ([[0.0; 8]; 8], [0.0; 8]);
    for (i, (a, b)) in a.iter().zip(b).enumerate() {
        let [x, y] = [0, 1].map(|k| (a[k] - ma[k]) / fa);
        let [u, v] = [0, 1].map(|k| (b[k] - mb[k]) / fb);
        let w = weight(i);
        for (row, t) in [([x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y], u), ([0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y], v)] {
            for r in 0..8 {
                (0..8).for_each(|c| m[r][c] += w * row[r] * row[c]);
                to[r] += w * row[r] * t;
            }
        }
    }
    let h = solve(m, to)?;
    let h = [[h[0], h[1], h[2]], [h[3], h[4], h[5]], [h[6], h[7], 1.0]];
    let into = [[1.0 / fa, 0.0, -ma[0] / fa], [0.0, 1.0 / fa, -ma[1] / fa], [0.0, 0.0, 1.0]];
    let back = [[fb, 0.0, mb[0]], [0.0, fb, mb[1]], [0.0, 0.0, 1.0]];
    Some(mul(&back, &mul(&h, &into)))
}
