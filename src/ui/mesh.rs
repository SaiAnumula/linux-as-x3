//! Model coordinates in millimetres. +Z points towards the cable, +Y up.
use std::f32::consts::{PI, TAU};

type Point = [f32; 3];
/// Position, normal, material and baked ambient occlusion.
pub type Vertex = [f32; 8];
/// Height of the desk the feet rest on.
pub const FLOOR: f32 = -19.85;

fn signed(x: f32, exponent: f32) -> f32 {
    x.signum() * x.abs().powf(exponent)
}

fn surface(
    out: &mut Vec<Vertex>,
    material: f32,
    nu: usize,
    nv: usize,
    point: impl Fn(f32, f32) -> Point,
) {
    shaded(out, material, nu, nv, point, |_, _| 1.);
}

fn shaded(
    out: &mut Vec<Vertex>,
    material: f32,
    nu: usize,
    nv: usize,
    point: impl Fn(f32, f32) -> Point,
    occlusion: impl Fn(f32, f32) -> f32,
) {
    let mut grid = Vec::new();
    for i in 0..=nu {
        for j in 0..=nv {
            let u = i as f32 / nu as f32;
            let v = j as f32 / nv as f32;
            let [x, y, z] = point(u, v);
            let ao = occlusion(u, v);
            // At a pole every longitude meets. Sample the normal just inside the ring.
            let u = u.clamp(0.0005, 0.9995);
            let v = v.clamp(0.0005, 0.9995);
            let diff = |a: Point, b: Point| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
            let [a, b, c] = diff(point(u + 0.0004, v), point(u - 0.0004, v));
            let [d, e, f] = diff(point(u, v + 0.0004), point(u, v - 0.0004));
            let [l, m, n] = [b * f - c * e, c * d - a * f, a * e - b * d];
            let len = (l * l + m * m + n * n).sqrt().max(1e-9);
            grid.push([x, y, z, l / len, m / len, n / len, material, ao]);
            if i > 0 && j > 0 {
                let k = grid.len() - 1;
                let p = k - nv - 1;
                for index in [p - 1, k - 1, k, p - 1, k, p] {
                    out.push(grid[index]);
                }
            }
        }
    }
}

// Photo rows run from nose to tail. Width is in mm, elevations in pixels
// on the 430 px side profile. The wheel occludes rows 6 through 11.
const WIDTH: [f32; 45] = [
    0., 14.28, 19.79, 23.65, 26.35, 28.09, 29.15, 29.73, 30.02, 30.11, 30.21, 30.21, 30.11, 30.02,
    29.92, 29.82, 29.73, 29.53, 29.44, 29.25, 28.96, 28.76, 28.67, 28.57, 28.67, 28.86, 29.05,
    29.44, 29.82, 30.11, 30.4, 30.5, 30.5, 30.31, 29.92, 29.44, 28.57, 27.6, 26.35, 24.81, 22.88,
    20.37, 17.08, 12.35, 0.,
];
const TOP: [f32; 45] = [
    182., 204., 221., 237., 253., 261., 275., 289., 303., 316., 329., 341., 352., 363., 372., 381.,
    390., 398., 410., 416., 421., 425., 428., 429., 430., 429., 427., 424., 419., 413., 405., 397.,
    386., 374., 359., 344., 327., 307., 285., 260., 232., 200., 164., 123., 76.,
];
const BOTTOM: [f32; 45] = [
    181., 122., 79., 26., 17., 13., 10., 9., 8., 13., 13., 12., 12., 12., 12., 12., 11., 11., 11.,
    11., 10., 10., 10., 10., 9., 9., 9., 8., 8., 8., 7., 7., 7., 7., 4., 1., 1., 1., 1., 2., 3.,
    4., 12., 32., 75.,
];

fn profile(table: &[f32; 45], z: f32, squared: bool) -> f32 {
    let t = ((59.25 - z) * 44. / 118.5).clamp(0., 44.);
    let i = (t as usize).min(43);
    let f = t - i as f32;
    let sample = |j: usize| {
        if squared {
            table[j] * table[j]
        } else {
            table[j]
        }
    };
    let (a, b) = (sample(i), sample(i + 1));
    let m = if i == 0 {
        b - a
    } else {
        (b - sample(i - 1)) * 0.5
    };
    let n = if i == 43 {
        b - a
    } else {
        (sample(i + 2) - a) * 0.5
    };
    a + f * (m + f * (3. * (b - a) - 2. * m - n + f * (m + n - 2. * (b - a))))
}

fn width(z: f32) -> f32 {
    profile(&WIDTH, z, true).max(0.).sqrt().min(30.5)
}

fn crown(z: f32) -> f32 {
    // Smooth pixel quantization without moving the tips.
    let r = (59.25 - z.abs()).clamp(0., 2.7);
    let sample = |offset| profile(&TOP, z + offset, false);
    // The photo rows are too coarse for the rounded front edge of the buttons.
    let tip = ((z - 56.8).max(0.) / 2.45).powi(2) * 0.9;
    (sample(-r) + 2. * sample(0.) + sample(r)) * 0.25 * 39.7 / 429.5 - 19.85 - tip
}

fn bottom(z: f32) -> f32 {
    profile(&BOTTOM, z, false) * 39.7 / 430. - 19.85
}
// The side silhouette includes the feet. Recover the continuous plastic
// surface between them before applying the bevels to each contact patch.

fn plate_y(z: f32) -> f32 {
    let front = ramp((z - 31.) / 10.);
    let rear = ramp((-z - 22.) / 12.);
    let plane = -18.65 + 0.008 * z + 0.19 * front + 0.2 * ramp((z - 44.) / 5.) - 0.12 * rear
        + 0.34 * ramp((-z - 44.) / 8.)
        + 0.23 * ramp((z + 35.) / 5.) * rear;
    let curvature = ramp((z.abs() - 51.) / 3.);
    (plane + (bottom(z) - plane) * curvature).max(-19.1)
}

fn length(u: f32) -> f32 {
    59.25 * ((u - 0.5) * PI).sin()
}

fn ramp(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.) / k;
    a.min(b) - h * h * k * 0.25
}

// Bottom edge of the white shell, above the black base.
fn lip(z: f32) -> f32 {
    -16.8 + 3.45 * ramp((8. - z) / 70.) + 0.56 * ramp((-z - 56.) / 3.25)
}

// Near the tail the drop is limited by the shrinking height. Both blends are
// smooth, and the shoulder never dips below the lip, so the shell seam follows
// the heel without a hook.
fn shoulder(z: f32) -> f32 {
    let drop = (12.5 + 6. * ramp((20. - z) / 50.)) * ramp((59.25 - z) / 15.).sqrt();
    let s = crown(z) - smooth_min(drop, (crown(z) - bottom(z)) * 0.78, 1.5);
    (-smooth_min(-s, -lip(z), 1.2)).min(crown(z))
}

// Below this power of the cross-section angle the dome reads as a slab.
const DOME: f32 = 0.9;

// Outward normal of the widest outline, in the XZ plane.
fn outward(z: f32) -> [f32; 2] {
    let z = z.clamp(-59.2, 59.2);
    let slope = (width(z + 0.05) - width(z - 0.05)) * 10.;
    let len = slope.hypot(1.);
    [1. / len, -slope / len]
}

// How far the wall below the shoulder has tucked in at depth v. Offsetting
// along the outline normal keeps the black base an even arch around the
// nose, where the chin also slants back from the paddles.
fn tuck(z: f32, v: f32) -> [f32; 2] {
    let [nx, nz] = outward(z);
    let front = nz.max(0.).powi(4);
    // Where the wall runs out towards the heel, keep the tuck no steeper than
    // along the sides so its underside never turns into a dark ledge.
    let wall = (shoulder(z) - lip(z)).max(0.);
    let depth = smooth_min(3.4 + 4. * front, (0.3 + 0.4 * front.sqrt()) * wall, 1.);
    let t = depth * (v * v + 0.8 * front * (v - v * v));
    [nx * t, nz * t]
}

// Distance of the shell from the centre line at height y, ignoring the dish.
fn flank(z: f32, y: f32) -> f32 {
    let (s, c) = (shoulder(z), crown(z));
    if y >= s {
        let k = ((y - s) / (c - s).max(1e-3)).clamp(0., 1.).powf(1. / DOME);
        width(z) * (1. - k * k).sqrt()
    } else {
        width(z) - tuck(z, (s - y) / (s - lip(z).min(s)).max(1e-3))[0]
    }
}

fn shell(out: &mut Vec<Vertex>) {
    surface(out, 1., 220, 88, |u, v| {
        let z = length(u);
        let a = (v - 0.5) * PI;
        let x = width(z) * a.sin();
        let dish =
            1.15 * (PI * x / 30.).sin().powi(2) * ramp((z - 5.) / 15.) * ramp((59.25 - z) / 6.);
        [
            x,
            shoulder(z) + (crown(z) - shoulder(z)) * a.cos().max(0.).powf(DOME) - dish * a.cos(),
            z,
        ]
    });
    for side in [-1., 1.] {
        let edge = |u: f32, v: f32| {
            let z = length(u);
            let lip = lip(z).min(shoulder(z));
            let y = shoulder(z) + (lip - shoulder(z)) * v;
            let [dx, dz] = tuck(z, v);
            [side * (width(z) - dx).max(0.), y, z - dz]
        };
        // A return on the paddle lip shields the recessed joint from above.
        let joint = |u: f32| {
            let z = length(u);
            ramp((z - 46.48) / 0.57)
        };
        let upper = |u: f32| joint(u) * 0.145;
        let lower = |u: f32| joint(u) * 0.216;
        surface(out, 7., 220, 6, |u, v| edge(u, v * upper(u)));
        surface(out, 5., 220, 8, |u, v| {
            let [x, y, z] = edge(u, upper(u) + (lower(u) - upper(u)) * v);
            let d = joint(u) * (PI * v).sin().max(0.).powf(0.32);
            [x - side * d * 0.9, y, z - d * 1.7]
        });
        // The paddle return shades the chin below it, and the wall darkens
        // into the seam with the black base.
        shaded(
            out,
            8.,
            220,
            20,
            |u, v| edge(u, lower(u) + (1. - lower(u)) * v),
            |u, v| {
                let z = length(u);
                let wall = shoulder(z) - lip(z).min(shoulder(z));
                let below = (1. - lower(u)) * v * wall;
                (1. - 0.42 * joint(u) * (-below / 2.2).exp())
                    * (1. - 0.2 * (-(wall - below - lower(u) * wall) / 0.9).exp())
            },
        );
        let skirt = |u: f32, v: f32| {
            let [x, y, z] = edge(u, 1.);
            let bevel = 1. - (1. - v * v).max(0.).sqrt();
            let end = z * (1. - (0.048 - 0.026 * ramp((z - 30.) / 20.)) * bevel);
            [x * (1. - 0.065 * bevel), y + (plate_y(end) - y) * v, end]
        };
        shaded(out, 4., 220, 14, skirt, |_, v| 1. - 0.35 * (1. - v).powi(3));
        surface(out, 2., 220, 48, |u, v| {
            let [x, y, z] = skirt(u, 1.);
            let x = x * v;
            let half_width = (5.3 + 0.415 * (z - 14.83)).min(10.7 - 0.71 * (z - 27.92));
            let inset = (half_width - x.abs()).min(z - 14.83).min(32.7 - z);
            let notch = (x / 3.85).powi(2) + ((z + 16.5) / 1.95).powi(2);
            [x, y + 0.24 * ramp(inset + 0.5) + 0.88 * ramp(1. - notch), z]
        });
    }
}

// Cross section of a rounded rectangle. Each quarter contains a corner
// and two half edges so even very shallow radii retain their tangency.

fn rounded(u: f32, w: f32, h: f32, r: f32) -> [f32; 2] {
    let a = u * 4.;
    let i = a.floor() as usize % 4;
    let (w, h) = if i.is_multiple_of(2) { (w, h) } else { (h, w) };
    let t = a.fract() * 3.;
    let b = (t - 1.).clamp(0., 1.) * PI * 0.5;
    let x = (w - r) * (3. - t).min(1.) + r * b.cos();
    let y = (h - r) * t.min(1.) + r * b.sin();
    match i {
        0 => [x, y],
        1 => [-y, x],
        2 => [-x, -y],
        _ => [y, -x],
    }
}

fn pad(
    out: &mut Vec<Vertex>,
    id: f32,
    size: [f32; 3],
    depth: f32,
    place: impl Fn(f32, f32, f32) -> Point,
) {
    let [w, h, r] = size;
    surface(out, id, 72, 10, |u, v| {
        let a = v.min(0.8) * PI / 1.6;
        let inset = depth.min(r) * (1. - a.cos());
        let [x, y] = rounded(u, w - inset, h - inset, r - inset);
        let s = ((1. - v) * 5.).min(1.);
        place(x * s, y * s, depth * a.sin())
    });
}

fn wheel(out: &mut Vec<Vertex>) {
    let axle = |x: f32, y: f32, z: f32| [x, 1.25 + y, 34.65 + z];
    // Most of the wheel sits in the well; only the crest catches the light.
    let sunk = |a: f32, r: f32| 0.35 + 0.65 * ramp((r * a.cos() - 2.) / 7.);
    for (id, inner, outer, w) in [
        (9., 9.85, 11.12, 3.08),
        (7., 8.5, 10.12, 3.97),
        (4., 0., 2.45, 4.96),
    ] {
        let rim = |u: f32, v: f32| {
            let a = u * TAU;
            let b = v * TAU;
            let tread = if id == 9. {
                0.15 * (48. * a).cos() * (0.5 + 0.5 * b.cos())
            } else {
                0.
            };
            let r = (inner + outer + (outer - inner) * signed(b.cos(), 0.22)) * 0.5 + tread;
            axle(w * signed(b.sin(), 0.22), r * a.cos(), r * a.sin())
        };
        shaded(out, id, if id == 9. { 384 } else { 96 }, 24, rim, |u, _| {
            sunk(u * TAU, outer)
        });
    }
    for i in 0..8 {
        let a = i as f32 * TAU / 8.;
        shaded(
            out,
            7.,
            32,
            2,
            |u, v| {
                let [x, t] = rounded(u, 2.85, 0.62, 0.23);
                let r = 1.85 + 6.9 * v;
                axle(x, r * a.cos() - t * a.sin(), r * a.sin() + t * a.cos())
            },
            |_, v| sunk(a, 1.85 + 6.9 * v),
        );
    }
    // Open well, with an opaque floor below the axle.
    shaded(
        out,
        5.,
        96,
        4,
        |u, v| {
            let [x, z] = rounded(u, 5.12, 10.14, 2.65);
            let scale = (v * 4.).min(1.);
            [
                x * scale,
                -10.5 + (crown(37.68 + z) + 10.32) * ((v - 0.25) / 0.75).max(0.),
                37.68 + z * scale,
            ]
        },
        |_, v| 0.55 + 0.45 * v,
    );
}

fn controls(out: &mut Vec<Vertex>) {
    for sign in [-1., 1.] {
        for (id, r, d) in [(5., 2.84, 0.4), (7., 2.41, 1.65)] {
            surface(out, id, 72, 20, |u, v| {
                let a = v * PI * 0.5;
                let s = a.cos().max(0.).powf(0.34);
                let [z, y] = rounded(
                    u,
                    8.6,
                    r,
                    if !(0.25..0.75).contains(&u) {
                        r - 0.08
                    } else {
                        0.68
                    },
                );
                let z = 6.4 + sign * (9.42 + z * s);
                let y = 4.56 - 0.0076 * (z - 0.4).powi(2) + y * s;
                [flank(z, y) - 0.24 + d * a.sin(), y, z]
            });
        }
    }
    for (id, w, h, d) in [(5., 0.66, 1.79, 0.12), (10., 0.38, 1.37, 0.24)] {
        pad(out, id, [w, h, w], d, |x, z, b| {
            [x, crown(z + 16.) - 0.045 + b, z + 16.]
        });
    }
    // Tilted to the chin, which slants back about 0.6 mm per mm of height.
    let port = |x: f32, y: f32, d: f32| [x, -13.18 + y, 50.85 + d + 0.6 * y];
    for (id, w, h, r, d) in [
        (5., 7.3, 4.7, 3.5, 0.4),
        (6., 4.85, 2.05, 1.94, 2.12),
        (4., 4.44, 1.67, 1.59, 2.21),
        (6., 3.29, 0.39, 0.32, 2.61),
    ] {
        pad(out, id, [w, h, r], 0.28, |x, y, b| port(x, y, d + b));
    }
    for (id, w, h, r, d) in [
        (5., 6.81, 4.09, 3.25, 3.66),
        (6., 4.84, 2.04, 1.94, 2.18),
        (4., 4.43, 1.66, 1.59, 2.22),
        (6., 3.28, 0.38, 0.32, 2.65),
    ] {
        surface(out, id, 72, 1, |u, v| {
            let [x, y] = rounded(u, w, h, r);
            port(x, y, v * (d - if id == 5. { 0.01 * x * x } else { 0. }))
        });
    }
}

fn underside(out: &mut Vec<Vertex>) {
    let height = |d: f32, thickness: f32| {
        -19. - thickness * (1. - (1. - d / 0.55).clamp(0., 1.).powi(2)).sqrt()
    };
    // D-shaped pad, sampled across the broad flat leading arc.
    surface(out, 3., 144, 36, |u, v| {
        let t = ((u - 0.5) * PI).sin();
        let x = 22.55 * t;
        let a = (1. - t.powi(2)).max(0.).sqrt();
        let front = 38.55 + 3.3 * a + 7.35 * (1. - t.powi(4)).max(0.).sqrt();
        let back = 36.65
            + 1.9
                * (1.
                    - (1. - ((x.abs() - 20.65) / 1.9).max(0.).powi(2))
                        .max(0.)
                        .sqrt());
        [
            x,
            height(((front - back) * v.min(1. - v)).min(22.55 - x.abs()), 0.68),
            back + v * (front - back),
        ]
    });
    let angle = 0.292;
    let arc = |a: f32, r: f32| [r * a.cos(), -27.1 - r * a.sin()];
    surface(out, 3., 128, 28, |u, v| {
        let [x, z] = arc(angle + u * (PI - 2. * angle), 16.98 + 8.25 * v);
        [x, height(8.25 * v.min(1. - v), 0.75), z]
    });
    for s in [-1., 1.] {
        let [cx, cz] = arc(angle, 21.105);
        surface(out, 3., 48, 14, |u, v| {
            let a = u * PI - angle;
            [
                s * (cx + 4.125 * v * a.cos()),
                height(4.125 * (1. - v), 0.75),
                cz + 4.125 * v * a.sin(),
            ]
        });
    }
    surface(out, 3., 96, 22, |u, v| {
        let [x, z] = rounded(u, 4.3 + 2.42 * v, 7.27 + 2.48 * v, 1.45 + 2.38 * v);
        [x, height(2.42 * v.min(1. - v), 0.33), z]
    });
    let mut key = |id, x, z, size, y, d| pad(out, id, size, d, |a, b, c| [x + a, y - c, z + b]);
    for s in [-1., 1.] {
        key(5., s * 15.78, 0., [4.92, 2.88, 2.87], -17.84, 0.62);
        key(11., s * 15.78, 0., [3.73, 1.83, 1.8], -18.25, 0.96);
    }
    key(5., 0., 21.7, [5.59, 3.64, 3.55], -17.94, 0.5);
    key(11., -0.7, 21.7, [3.11, 1.98, 1.8], -18.21, 1.22);
    for i in -3..=3 {
        key(
            11.,
            -0.7 + i as f32 * 0.53,
            21.7,
            [0.105, 1.62, 0.1],
            -19.36,
            0.18,
        );
    }
    key(5., 0., 0., [4.58, 7.6, 1.5], -16.01, 0.5);
    key(12., 0., 0., [3.68, 6.72, 2.65], -16.48, 0.81);
    key(12., 0., 3.66, [2.48, 2.48, 2.48], -17.25, 0.93);
    key(6., 0., -3.31, [2.48, 1.19, 0.35], -17.23, 0.24);
    key(12., 0., -3.31, [2.14, 0.71, 0.23], -17.47, 0.23);
    for (x, z, w, h, r, depth) in [
        (0., 0., 4.41, 7.38, 1.45, 2.72),
        (0., 21.7, 5.51, 3.59, 3.47, 1.02),
        (15.78, 0., 4.91, 2.86, 2.77, 1.13),
        (-15.78, 0., 4.91, 2.86, 2.77, 1.13),
    ] {
        surface(out, 4., 72, 1, |u, v| {
            let [a, b] = rounded(u, w, h, r);
            [x + a, -19.02 + v * depth, z + b]
        });
    }
    surface(out, 10., 72, 12, |u, v| {
        let r = 1.48 + 0.17 * (TAU * v).cos();
        [
            r * (TAU * u).cos(),
            -18.04 + 0.16 * (TAU * v).sin(),
            3.66 + r * (TAU * u).sin(),
        ]
    });
    let hatch = |u: f32| {
        let points = [
            (-5.9, -16.),
            (5.9, -16.),
            (11.9, -29.2),
            (7.7, -35.2),
            (-7.7, -35.2),
            (-11.9, -29.2),
            (-5.9, -16.),
        ];
        let t = u * 6.;
        let i = (t as usize).min(5);
        let (x, z) = points[i];
        let (a, b) = points[i + 1];
        [x + (a - x) * (t - i as f32), z + (b - z) * (t - i as f32)]
    };
    for (id, scale, y) in [(5., 1.025, -19.05), (13., 0.987, -19.27)] {
        surface(out, id, 96, 10, |u, v| {
            let [x, z] = hatch(u);
            let s = scale * (v * 1.08).min(1.);
            [
                x * s,
                y + 0.26 * ramp((v - 0.9) * 10.),
                -26. + (z + 26.) * s,
            ]
        });
    }
    pad(out, 5., [4.97, 0.64, 0.63], 0.31, |x, z, d| {
        [x, -19.12 - d, z - 18.53]
    });
    pad(out, 11., [4.25, 0.34, 0.33], 0.35, |x, z, d| {
        [x, -19.22 - d, z - 18.5]
    });
}

pub fn mouse() -> Vec<Vertex> {
    let mut out = Vec::new();
    shell(&mut out);
    wheel(&mut out);
    controls(&mut out);
    let plate = out.len();
    underside(&mut out);
    for vertex in &mut out[plate..] {
        let z = vertex[2];
        vertex[1] += plate_y(z) + 19.;
        let slope = (plate_y(z + 0.05) - plate_y(z - 0.05)) * 10.;
        vertex[5] -= slope * vertex[4];
    }
    // Drawn last: seen from below it is transparent but still writes depth.
    let corner = |x: f32, z: f32| [x, FLOOR, z, 0., 1., 0., 14., 1.];
    let [a, b, c, d] = [
        corner(-80., -110.),
        corner(80., -110.),
        corner(80., 110.),
        corner(-80., 110.),
    ];
    out.extend([a, b, c, a, c, d]);
    out
}
