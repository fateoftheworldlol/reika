//! Snow that falls slowly in the window. It lies over a copy of the finished window (`Canvas::base`), so one
//! step is one picture and some dots, and not the whole window again.

use crate::gfx::{wa, Canvas};
use std::time::Instant;

/// One flake for so many square pixels of the window, and never more than `MOST`.
const ROOM: f32 = 14_000.0;
const MOST: usize = 140;

struct Flake {
    /// The place in the window, 0 to 1.
    x: f32,
    y: f32,
    /// 0 = far away: small, slow and dark. 1 = near.
    near: f32,
    /// Where it is in its way from side to side.
    sway: f32,
}

pub struct Snow {
    flakes: Vec<Flake>,
    last: Instant,
}

impl Snow {
    pub fn new() -> Snow {
        let mut s = 0x9e37_79b9u32;
        let mut random = || {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            (s >> 8) as f32 / (1 << 24) as f32
        };
        Snow { flakes: (0..MOST).map(|_| Flake { x: random(), y: random(), near: random(), sway: random() * std::f32::consts::TAU }).collect(), last: Instant::now() }
    }

    /// How many flakes a window of this size has.
    fn count(w: f32, h: f32) -> usize {
        ((w * h / ROOM) as usize).min(MOST)
    }

    /// Go on by the time since the last step. After a rest the flakes go on from their places.
    pub fn go(&mut self, w: f32, h: f32) {
        let dt = self.last.elapsed().as_secs_f32().min(0.07);
        self.last = Instant::now();
        self.step(dt, w, h);
    }

    fn step(&mut self, dt: f32, w: f32, h: f32) {
        for f in &mut self.flakes {
            f.sway = (f.sway + dt * (0.5 + 0.5 * f.near)) % std::f32::consts::TAU;
            // What leaves at one side comes in at the other one.
            f.x = (f.x + dt * 9.0 * f.sway.sin() / w.max(1.0)).rem_euclid(1.0);
            f.y = (f.y + dt * (14.0 + 26.0 * f.near) / h.max(1.0)).rem_euclid(1.0);
        }
    }

    pub unsafe fn draw(&self, c: &Canvas, w: f32, h: f32) {
        for f in &self.flakes[..Self::count(w, h)] {
            let rad = 0.9 + 1.5 * f.near;
            // A little more room than the window, so no flake appears or goes in the middle of its way.
            c.dot(f.x * (w + 6.0) - 3.0, f.y * (h + 6.0) - 3.0, rad, wa(0.14 + 0.34 * f.near));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_and_comes_back() {
        let mut s = Snow::new();
        let was: Vec<f32> = s.flakes.iter().map(|f| f.y).collect();
        s.step(0.03, 1280.0, 770.0);
        // All go down, near ones faster.
        let way: Vec<f32> = s.flakes.iter().zip(&was).map(|(f, y)| (f.y - y).rem_euclid(1.0) * 770.0).collect();
        assert!(way.iter().all(|d| *d > 0.4 && *d < 1.3), "{way:?}");
        // Also after an hour every flake is in the window.
        (0..108_000).for_each(|_| s.step(0.033, 1280.0, 770.0));
        assert!(s.flakes.iter().all(|f| (0.0..=1.0).contains(&f.x) && (0.0..=1.0).contains(&f.y)));
        assert_eq!([(1280.0, 770.0), (0.0, 0.0), (3840.0, 2160.0)].map(|q| Snow::count(q.0, q.1)), [70, 0, MOST]);
    }
}