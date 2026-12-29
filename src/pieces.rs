//! The pieces of a clip in the editor: the user splits it at some places and takes pieces out.
//! Only the numbers. `ui.rs` draws them, and `media.rs` makes the new clip from what stays.

/// No piece is shorter, in seconds: it could not be hit with the mouse.
const LEAST: f64 = 0.3;
/// What the ends of the cut leave of a piece can be shorter. Below this it is not worth a cut.
const CRUMB: f64 = 0.1;

/// Where each piece starts, and true when it stays. The first one starts at 0, and each one ends at the next.
#[derive(Clone, PartialEq, Debug)]
pub struct Pieces(Vec<(f64, bool)>);

impl Pieces {
    pub fn new() -> Pieces {
        Pieces(vec![(0.0, true)])
    }
    /// The number of the piece at second `t`.
    pub fn at(&self, t: f64) -> usize {
        self.0.iter().rposition(|p| p.0 <= t).unwrap_or(0)
    }
    /// Start, end and "stays" of each piece of a clip with this length.
    pub fn list(&self, len: f64) -> Vec<(f64, f64, bool)> {
        (0..self.0.len()).map(|i| (self.0[i].0, self.0.get(i + 1).map_or(len, |n| n.0), self.0[i].1)).collect()
    }
    pub fn is_split(&self) -> bool {
        self.0.len() > 1
    }
    /// Split at second `t`. False = too near to another end.
    pub fn split(&mut self, t: f64, len: f64) -> bool {
        let i = self.at(t);
        let (a, b, stays) = self.list(len)[i];
        let ok = t - a >= LEAST && b - t >= LEAST;
        if ok {
            self.0.insert(i + 1, (t, stays));
        }
        ok
    }
    /// Take the piece at second `t` out, or put it back. False = nothing would be left between `from` and `to`.
    pub fn turn(&mut self, t: f64, from: f64, to: f64) -> bool {
        let i = self.at(t);
        self.0[i].1 = !self.0[i].1;
        let ok = !self.kept(from, to).is_empty();
        if !ok {
            self.0[i].1 = !self.0[i].1;
        }
        ok
    }
    /// What stays between the two ends of the cut. Pieces that touch are one.
    pub fn kept(&self, from: f64, to: f64) -> Vec<(f64, f64)> {
        let mut v: Vec<(f64, f64)> = vec![];
        for (a, b, _) in self.list(f64::MAX).into_iter().filter(|p| p.2) {
            let (a, b) = (a.max(from), b.min(to));
            match v.last_mut() {
                _ if b <= a => {}
                Some(l) if l.1 == a => l.1 = b,
                _ => v.push((a, b)),
            }
        }
        v.retain(|p| p.1 - p.0 >= CRUMB);
        v
    }
}

/// The length of the new clip.
pub fn length(kept: &[(f64, f64)]) -> f64 {
    kept.iter().map(|p| p.1 - p.0).sum()
}

/// Playback is at `t`, where nothing stays: the place where it goes on.
pub fn skip(kept: &[(f64, f64)], t: f64) -> Option<f64> {
    // The player can stop a little before the place of a jump.
    if kept.iter().any(|p| t >= p.0 - 0.05 && t < p.1 - 0.02) {
        return None;
    }
    kept.iter().map(|p| p.0).find(|a| *a > t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_and_take_out() {
        let mut p = Pieces::new();
        assert_eq!((p.kept(0.0, 10.0), p.is_split()), (vec![(0.0, 10.0)], false));
        // The only piece cannot go.
        assert!(!p.turn(5.0, 0.0, 10.0));
        assert!(p.split(3.0, 10.0) && p.split(6.0, 10.0));
        assert!(!p.split(3.1, 10.0) && !p.split(5.9, 10.0) && !p.split(9.9, 10.0) && !p.split(0.1, 10.0));
        // A split alone changes nothing.
        assert_eq!(p.kept(0.0, 10.0), [(0.0, 10.0)]);
        assert!(p.turn(4.0, 0.0, 10.0));
        assert_eq!(p.kept(0.0, 10.0), [(0.0, 3.0), (6.0, 10.0)]);
        assert_eq!(length(&p.kept(0.0, 10.0)), 7.0);
        // The ends of the cut count too, and a crumb goes away.
        assert_eq!(p.kept(1.0, 8.0), [(1.0, 3.0), (6.0, 8.0)]);
        assert_eq!(p.kept(2.95, 8.0), [(6.0, 8.0)]);
        assert!(p.kept(3.5, 5.0).is_empty());
        // The last one that is left stays.
        assert!(p.turn(1.0, 0.0, 10.0) && !p.turn(7.0, 0.0, 10.0));
        assert_eq!(p.kept(0.0, 10.0), [(6.0, 10.0)]);
        // Both parts of a piece that is out are out.
        assert!(p.split(4.0, 10.0) && p.turn(5.0, 0.0, 10.0));
        assert_eq!(p.kept(0.0, 10.0), [(4.0, 10.0)]);
    }

    #[test]
    fn playback_skips() {
        let k = [(0.0, 3.0), (6.0, 10.0)];
        assert_eq!([0.0, 2.9, 2.99, 4.0, 5.97, 6.0, 9.0].map(|t| skip(&k, t)), [None, None, Some(6.0), Some(6.0), None, None, None]);
        assert_eq!(skip(&k, 10.0), None);
    }
}