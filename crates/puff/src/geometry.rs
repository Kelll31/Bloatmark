//! Puff 1.1 uses real changes of geometry, including independently growing
//! spines. The outer viewBox stays fixed unless a compact icon is requested.
use crate::{INK, Reading, SUN, VIEW_BOX};
use std::fmt::{self, Write};

// (degrees, sin, cos) of the ten fixed Puff anchors. Precomputed once so
// platform libm differences cannot shift a decimal in the golden SVGs.
const ANGLES: [(i32, f64, f64); 10] = [
    (-144, -0.5877852522924732, -0.8090169943749473),
    (-115, -0.90630778703665, -0.42261826174069933),
    (-90, -1.0, 6.123233995736766e-17),
    (-60, -0.8660254037844386, 0.5000000000000001),
    (-31, -0.5150380749100542, 0.8571673007021123),
    (31, 0.5150380749100542, 0.8571673007021123),
    (60, 0.8660254037844386, 0.5000000000000001),
    (90, 1.0, 6.123233995736766e-17),
    (120, 0.8660254037844387, -0.4999999999999998),
    (149, 0.5150380749100544, -0.8571673007021122),
];
const PAD: f64 = 6.0;

#[derive(Clone, Copy)]
struct Body {
    t: f64,
    x: f64,
    y: f64,
    tail: f64,
}

impl Body {
    fn new(t: f64) -> Self {
        Self {
            t,
            x: 58.0 + 40.0 * t + 41.0 * t * t,
            y: 22.0 + 85.0 * t + 31.0 * t * t,
            tail: 29.0 + 12.0 * t,
        }
    }

    fn spines(self) -> impl Iterator<Item = Spine> {
        let swell = 34.0 * ((self.t - 0.12) / 0.88).clamp(0.0, 1.0);
        let extra = 33.0 * ((self.t - 0.67) / 0.33).clamp(0.0, 1.0);
        ANGLES.into_iter().filter_map(move |(angle, sin, cos)| {
            let h = match angle {
                -144 | -90 | -31 | 31 | 149 => extra,
                _ => swell,
            };
            if h < 0.2 {
                return None;
            }
            Some(Spine {
                angle,
                sin,
                cos,
                x: self.x * cos,
                y: self.y * sin,
                w: 6.0 + 8.0 * self.t + 2.0,
                h,
            })
        })
    }

    fn bounds(self) -> [f64; 4] {
        // The stationary tail's outer edge lies exactly one tail length to
        // the left of the ellipse. The face fits inside these initial bounds.
        let mut horizontal = Span(-self.x - self.tail, self.x);
        let mut vertical = Span(-self.y, self.y);
        for spine in self.spines() {
            spine.project(&mut horizontal, spine.x, spine.cos, -spine.sin);
            spine.project(&mut vertical, spine.y, spine.sin, spine.cos);
        }
        [
            horizontal.0 + self.tail * 0.5 - PAD,
            vertical.0 - PAD,
            horizontal.1 - horizontal.0 + 2.0 * PAD,
            vertical.1 - vertical.0 + 2.0 * PAD,
        ]
    }
}

struct Spine {
    angle: i32,
    sin: f64,
    cos: f64,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

struct Span(f64, f64);

impl Span {
    fn add(&mut self, value: f64) {
        self.0 = self.0.min(value);
        self.1 = self.1.max(value);
    }
}

impl Spine {
    /// Include the true extremum of the rotated quadratic tip. A rectangular
    /// control-point hull would add different margins to different shapes.
    fn project(&self, span: &mut Span, base: f64, dx: f64, dy: f64) {
        let project = |x: f64, y: f64| base + dx * x + dy * y;
        span.add(project(-6.0, -self.w));
        span.add(project(-6.0, self.w));
        let a = project(self.h - 3.0, -2.0);
        let b = project(self.h + 1.0, 0.0);
        let c = project(self.h - 3.0, 2.0);
        span.add(a);
        span.add(c);
        let divisor = a - 2.0 * b + c;
        if divisor != 0.0 {
            let u = (a - b) / divisor;
            if (0.0..1.0).contains(&u) {
                let v = 1.0 - u;
                span.add(v * v * a + 2.0 * v * u * b + u * u * c);
            }
        }
    }
}

// Use short decimal notation for the near-zero anchors on vertical spines.
struct Number(f64);

impl fmt::Display for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0 == 0.0 {
            f.write_str("0")
        } else if self.0.abs() < 1e-6 {
            write!(f, "{:e}", self.0)
        } else {
            self.0.fmt(f)
        }
    }
}

pub(super) fn svg(reading: Reading, seconds: f64, tight: bool) -> String {
    let mut out = String::with_capacity(2560);
    out.push_str(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox=""#);
    if tight {
        let [x, y, width, height] = Body::new(reading.level).bounds();
        write!(out, "{x} {y} {width} {height}").unwrap();
    } else {
        out.push_str(VIEW_BOX);
    }
    write!(
        out,
        r#"" role="img" aria-label="{} MiB">"#,
        Number(reading.mib)
    )
    .unwrap();
    draw(&mut out, reading.level, seconds);
    out.push_str("</svg>");
    out
}

pub(super) fn draw(out: &mut String, t: f64, seconds: f64) {
    let body = Body::new(t);
    let Body { x, y, tail, .. } = body;
    let tail_height = 15.0 + 16.0 * t;
    let (wave, bob, blink) = if seconds == 0.0 {
        (0.0, 0.0, 1.0)
    } else {
        (
            (seconds * 5.0).sin() * 4.0,
            (seconds * 2.0).sin() * 3.0,
            1.0 - 0.96 * (seconds * 1.6).sin().max(0.0).powi(150),
        )
    };
    write!(
        out,
        r#"<g transform="translate({} {bob})" fill="{SUN}">
 <path transform="translate({} 0) rotate({wave})" d="M6 -5 L{} {} q-6 -2 -6 5 v{} q0 7 6 5 L6 5Z"/>
 "#,
        tail * 0.5,
        -x + 7.0,
        -tail - 1.0,
        -tail_height,
        2.0 * tail_height - 10.0
    )
    .unwrap();
    for spine in body.spines() {
        let tip = spine.h - 3.0;
        write!(out, r#"<path transform="translate({} {}) rotate({})" d="M-6 {} L{tip} -2 Q{} 0 {tip} 2 L-6 {}Z"/>"#,
            Number(spine.x), Number(spine.y), spine.angle, -spine.w, spine.h + 1.0, spine.w).unwrap();
    }
    let gill = x * 0.14;
    let gy = y * 0.29;
    let e = x * 0.55;
    let ey = -y * 0.33;
    let eye = 6.0 + 6.0 * t;
    let mouth = x * 0.8;
    let my = y * (0.1 - 0.24 * t);
    let mw = 7.0 + 5.0 * t;
    let sweat = ((t - 0.82) / 0.12).clamp(0.0, 1.0);
    write!(out, r#"<ellipse rx="{x}" ry="{y}"/>
 <g stroke="{INK}" stroke-width="{}" stroke-linecap="round" fill="none">
 <path d="M{} {} Q{} 0 {} {gy}"/>
 <path d="M{} {my} q{mw} {} {} 0"/></g>
 <ellipse cx="{e}" cy="{ey}" rx="{eye}" ry="{}" fill="{INK}"/>
 <path fill="{INK}" transform="translate({} {}) scale({sweat})" d="M0 -12 Q-16 9 0 10 Q16 9 0 -12Z"/></g>"#,
        4.0 + 4.0 * t, -gill, -gy, -gill - 12.0 - 15.0 * t, -gill,
        mouth - mw, 8.0 - 21.0 * t, mw * 2.0, eye * blink, e - 32.0, ey - 21.0 + wave).unwrap();
}
