//! The logic of the auto clip, without any Windows calls: find the player's own kills in a picture of
//! the kill feed, and count them for each round.
//!
//! What Valorant shows (seen in a real game on 2026-12-28, 1080p): each entry is 34 pixels high and ends 20
//! pixels before the right side. The killer is left, the victim right, teal for the own team and red for the
//! enemy. The side of the player starts (killer) or ends (victim) with a solid yellow bar. The scoreboard has a
//! teal row with a yellow outline too, so an outline alone means nothing.
/// Bits of the setting `auto`, one for each menu line.
pub const EVENTS: [&str; 5] = ["Kill", "2K", "3K", "4K", "Ace"];

/// Time before the first kill that is part of the clip.
pub const BEFORE: u64 = 3_000;
/// Time after the last kill that is part of the clip.
pub const AFTER: u64 = 4_000;
/// How long to wait after the end of a round. A kill of the last moment still counts.
pub const TAIL: u64 = 4_000;
/// The longest automatic clip, and so the length that the buffer needs.
pub const LONGEST: u32 = 180;

/// A picture: 4 bytes for each pixel in the order blue, green, red, unused. Rows from the top.
pub struct Picture<'a> {
    pub px: &'a [u8],
    pub w: usize,
    pub h: usize,
}

impl Picture<'_> {
    fn rgb(&self, x: usize, y: usize) -> (i32, i32, i32) {
        let p = &self.px[(y * self.w + x) * 4..];
        (p[2] as i32, p[1] as i32, p[0] as i32)
    }
}

fn yellow((r, g, b): (i32, i32, i32)) -> bool {
    r > 180 && g > 190 && r - b > 55 && g - b > 60 && (r - g).abs() < 55
}

/// No light at all: Windows gives no picture of a game in exclusive fullscreen.
pub fn black(p: &Picture) -> bool {
    // Not each pixel: this runs 4 times per second.
    p.px.chunks_exact(4).step_by(7).all(|c| c[..3].iter().all(|v| *v < 6))
}

/// A loading screen is black too, so only a longer time says something.
const BLACK: u64 = 30_000;

/// For the log: what the detector does in this match, or why it counts no kills.
/// `queue`: None = the Riot Client says nothing. `dark`: how long the picture is black, in ms.
pub fn doing(queue: Option<&str>, only_ranked: bool, dark: u64) -> String {
    let mode = match queue {
        None => "unknown mode".to_string(),
        Some("") => "custom game".to_string(),
        Some(q) => format!("mode \"{q}\""),
    };
    if only_ranked && queue.map_or(false, |q| q != "competitive") {
        format!("kills do not count, {mode}: \"Competitive only\" is on")
    } else if dark >= BLACK {
        "no kills, the picture of the game is black. Valorant needs \"Windowed Fullscreen\"".into()
    } else {
        format!("looks for kills, {mode}")
    }
}

/// One entry, to know it again in the next scan.
#[derive(Clone)]
pub struct Mark {
    /// An entry ends always at the same place, so another name or weapon gives another width.
    width: usize,
    /// The face of the victim. The rest of an entry is partly transparent: with it, a kill counted again when the player
    /// turned from the sky to a dark wall.
    px: [u8; 12 * 8],
}

fn same(a: &Mark, b: &Mark) -> bool {
    a.width.abs_diff(b.width) <= 3 && a.px.iter().zip(b.px.iter()).map(|(a, b)| a.abs_diff(*b) as u32).sum::<u32>() < 24 * a.px.len() as u32
}

/// The solid yellow bars with the height of an entry: (left, top, bottom).
fn bars(p: &Picture, low: usize, high: usize, wide: usize) -> Vec<(usize, usize, usize)> {
    let mut out = vec![];
    // Bars that still grow to the right: left, top, bottom, last column.
    let mut open: Vec<(usize, usize, usize, usize)> = vec![];
    for x in 0..p.w {
        let mut run = 0;
        for y in 0..=p.h {
            if y < p.h && yellow(p.rgb(x, y)) {
                run += 1;
                continue;
            }
            if run >= low && run <= high {
                let top = y - run;
                match open.iter_mut().find(|o| o.3 + 1 == x && o.1.abs_diff(top) <= 1 && o.2.abs_diff(y) <= 1) {
                    Some(o) => o.3 = x,
                    None => open.push((x, top, y, x)),
                }
            }
            run = 0;
        }
        open.retain(|&(l, top, bottom, last)| {
            if last < x && last + 1 - l >= wide {
                out.push((l, top, bottom));
            }
            last == x
        });
    }
    out
}

/// The entries of the player's own kills. `scale` is the height of the game picture / 1080.
pub fn own_kills(p: &Picture, scale: f32) -> Vec<Mark> {
    let px = |v: f32| ((v * scale).round() as usize).max(1);
    let right = p.w.saturating_sub(px(20.0));
    let mut out = vec![];
    for (l, top, bottom) in bars(p, px(31.0), px(37.0), px(6.0)) {
        // Too near to the right side: the player is the victim.
        if l + px(200.0) > right {
            continue;
        }
        let count = |from: usize, to: usize| {
            let (mut teal, mut red) = (0, 0);
            for y in top + 3..bottom - 3 {
                for x in from..to {
                    let (cr, cg, cb) = p.rgb(x, y);
                    if cg > cr + 25 && cb > cr {
                        teal += 1;
                    } else if cr > cg + 45 && cr > cb + 30 {
                        red += 1;
                    }
                }
            }
            (teal, red)
        };
        // Teal is behind the weapon, and at the end is a red victim. Behind the name the teal is almost transparent, so
        // the whole length counts. Teal at the end means a teammate, or the player who came back to life: that is an
        // entry of the player with the player.
        let (killer, victim) = (count(l + px(60.0), right - px(100.0)), count(right - px(100.0), right));
        let columns = |v: usize| v / (bottom - top - 6);
        if columns(killer.0) < px(35.0) || columns(victim.1) < px(15.0) || victim.0 > victim.1 {
            continue;
        }
        let mut mark = Mark { width: right - l, px: [0; 12 * 8] };
        let (from, w, h) = (right - px(48.0), px(36.0), bottom - top);
        for (n, m) in mark.px.iter_mut().enumerate() {
            let (r, g, b) = p.rgb(from + (n % 12) * w / 12 + w / 24, top + (n / 12) * h / 8 + h / 16);
            *m = ((r * 3 + g * 6 + b) / 10) as u8;
        }
        out.push(mark);
    }
    out
}
/// Should a round with this many kills become a clip? A chosen "3K" also means more than 3.
pub fn wanted(mask: u32, kills: u32) -> bool {
    (0..kills.min(5)).any(|i| mask >> i & 1 == 1)
}

/// The part of a round for a clip, and when the kills were. All times are in ms.
#[derive(PartialEq, Debug)]
pub struct Part {
    pub start: u64,
    pub end: u64,
    pub kills: Vec<u64>,
}

/// Counts the kills of one round. All times are in ms.
#[derive(Default)]
pub struct Round {
    /// Entries that are counted, with the time when each was on screen last.
    seen: Vec<(Mark, u64)>,
    /// Entries of the last scan that are not counted yet, with its time. An entry counts when two scans have it.
    fresh: Vec<(Mark, u64)>,
    /// When each kill was on screen first.
    times: Vec<u64>,
}

impl Round {
    /// The entries of one scan. True when the number of kills went up.
    pub fn scan(&mut self, found: Vec<Mark>, now: u64) -> bool {
        let before = self.times.len();
        let mut fresh = vec![];
        // An entry stays some seconds. After this time it is a new kill of the same enemy.
        self.seen.retain(|s| now.saturating_sub(s.1) < 10_000);
        for m in found {
            // Two entries in one picture are two kills, also when they look the same.
            if let Some(s) = self.seen.iter_mut().find(|s| s.1 != now && same(&s.0, &m)) {
                s.1 = now;
            } else if let Some(i) = self.fresh.iter().position(|f| same(&f.0, &m)) {
                self.times.push(self.fresh.remove(i).1);
                self.seen.push((m, now));
            } else {
                fresh.push((m, now));
            }
        }
        self.fresh = fresh;
        self.times.len() > before
    }

    pub fn kills(&self) -> u32 {
        self.times.len() as u32
    }

    /// Nothing happened for this long since the last kill.
    pub fn quiet_for(&self, now: u64) -> u64 {
        self.times.last().map_or(0, |t| now.saturating_sub(*t))
    }

    /// The round is over. Gives the part of it for the clip.
    pub fn end(&mut self, now: u64) -> Option<Part> {
        let kills = std::mem::take(&mut self.times);
        let done = kills.first().zip(kills.last()).map(|(first, last)| (first.saturating_sub(BEFORE), (last + AFTER).min(now)));
        let done = done.map(|(start, end)| Part { start, end, kills });
        // An entry that is still on screen must not count again in the next round.
        self.seen.retain(|s| now.saturating_sub(s.1) < 1500);
        self.fresh.clear();
        done
    }
}

/// The text after `"name":` in a piece of JSON: a text without its quotes, or a number.
pub fn value<'a>(json: &'a str, name: &str) -> Option<&'a str> {
    let at = json.find(&format!("\"{name}\""))? + name.len() + 2;
    let rest = json[at..].trim_start().strip_prefix(':')?.trim_start();
    match rest.strip_prefix('"') {
        Some(text) => text.split('"').next(),
        None => rest.split([',', '}', ']']).next().map(str::trim),
    }
}

/// The objects of the list `"presences":[{..},{..}]`.
pub fn objects(json: &str) -> Vec<&str> {
    let Some(at) = json.find("\"presences\"") else { return vec![] };
    let (mut out, mut depth, mut from, mut text, mut skip) = (vec![], 0, 0, false, false);
    for (i, c) in json[at..].char_indices() {
        if skip {
            skip = false;
        } else if text {
            skip = c == '\\';
            text = c != '"';
        } else if c == '"' {
            text = true;
        } else if c == '{' {
            if depth == 0 {
                from = at + i;
            }
            depth += 1;
        } else if c == '}' && depth > 0 {
            depth -= 1;
            if depth == 0 {
                out.push(&json[from..at + i + 1]);
            }
        } else if c == ']' && depth == 0 {
            break;
        }
    }
    out
}

pub fn base64(text: &str) -> Vec<u8> {
    let (mut out, mut bits, mut n) = (vec![], 0u32, 0);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        bits = bits << 6 | v as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 700;
    const H: usize = 420;

    fn fill(px: &mut [u8], x: usize, y: usize, w: usize, h: usize, rgb: (u8, u8, u8)) {
        for y in y..y + h {
            for x in x..x + w {
                px[(y * W + x) * 4..][..3].copy_from_slice(&[rgb.2, rgb.1, rgb.0]);
            }
        }
    }

    const TEAL: (u8, u8, u8) = (90, 160, 148);
    const RED: (u8, u8, u8) = (201, 80, 81);
    const YELLOW: (u8, u8, u8) = (231, 236, 119);

    /// A drawn entry with the sizes and colours of a real one. `me`: 0 = the player is not in it, 1 = the killer, 2 = the victim, 3 = both.
    fn entry(px: &mut [u8], y: usize, left: (u8, u8, u8), right: (u8, u8, u8), me: usize, name: usize) {
        let l = 330 - name * 9;
        fill(px, l, y, 560 - l, 34, left);
        fill(px, 560, y, 120, 34, right);
        for x in [l + 12, 622] {
            fill(px, x, y + 2, 46, 32, (150, 110, 100));
        }
        for i in 0..5 {
            fill(px, l + 70 + i * 14, y + 10 + (i + name) % 3 * 4, 8, 8, (255, 255, 255));
        }
        if me & 1 == 1 {
            fill(px, l, y, 12, 34, YELLOW);
            fill(px, l, y, 100, 2, YELLOW);
            fill(px, l, y + 32, 100, 2, YELLOW);
        }
        if me & 2 == 2 {
            fill(px, 668, y, 12, 34, YELLOW);
        }
    }
    fn scan(px: &[u8]) -> Vec<Mark> {
        own_kills(&Picture { px, w: W, h: H }, 1.0)
    }

    #[test]
    fn only_own_kills_count() {
        let mut px = vec![30; W * H * 4];
        entry(&mut px, 38, TEAL, RED, 1, 1);
        entry(&mut px, 77, TEAL, RED, 0, 2); // a teammate
        entry(&mut px, 116, RED, TEAL, 2, 3); // the player died
        entry(&mut px, 155, TEAL, TEAL, 3, 4); // the player came back to life
        entry(&mut px, 194, TEAL, RED, 1, 5);
        // The row of the player in the scoreboard: this made kills out of nothing.
        fill(&mut px, 0, 313, 128, 34, TEAL);
        fill(&mut px, 0, 313, 128, 2, YELLOW);
        fill(&mut px, 0, 345, 128, 2, YELLOW);
        // Something yellow and large in the game.
        fill(&mut px, 0, 100, 200, 180, YELLOW);        assert_eq!(scan(&px).len(), 2);
    }

    #[test]
    fn a_round_counts_each_entry_once_also_when_it_moves() {
        let mut round = Round::default();
        let mut px = vec![30; W * H * 4];
        entry(&mut px, 77, TEAL, RED, 1, 1);
        assert!(!round.scan(scan(&px), 1000), "one scan is not enough");
        assert!(round.scan(scan(&px), 1250));
        let mut px = vec![30; W * H * 4];
        entry(&mut px, 38, TEAL, RED, 1, 1); // the same one, higher up
        entry(&mut px, 77, TEAL, RED, 1, 6);
        round.scan(scan(&px), 5000);
        round.scan(scan(&px), 5250);
        assert_eq!((round.kills(), round.quiet_for(8000)), (2, 3000));
        // 3 s before the first kill, 4 s after the last one, and not the rest of the round.
        assert_eq!(round.end(21_250), Some(Part { start: 0, end: 9000, kills: vec![1000, 5000] }));
        assert_eq!((round.end(21_250), round.quiet_for(21_250)), (None, 0));
        round.scan(scan(&px), 21_500);
        round.scan(scan(&px), 21_750);
        assert_eq!(round.kills(), 2, "entries that left the screen long ago are new again");
        assert_eq!(round.end(22_000), Some(Part { start: 18_500, end: 22_000, kills: vec![21_500, 21_500] }), "the clip cannot end later than now");
    }

    /// Behind an entry is the game, and most of the entry is partly transparent.
    #[test]
    fn a_new_background_is_no_new_kill() {
        let mut round = Round::default();
        for (i, back) in [30u8, 240, 120].into_iter().enumerate() {
            let mut px = vec![back; W * H * 4];
            entry(&mut px, 38, TEAL, RED, 1, 2);
            for y in 40..70 {
                for x in 370..450 {
                    let p = &mut px[(y * W + x) * 4..][..3];
                    p.iter_mut().for_each(|c| *c = (*c as u32 / 3 + back as u32 * 2 / 3) as u8);
                }
            }
            for n in 0..2 {
                round.scan(scan(&px), i as u64 * 1000 + n * 250);
            }
        }
        assert_eq!(round.kills(), 1);
    }

    /// The first two real games with the detector, 2026-12-28. The second one starts at 300. The pictures have names of players, so they are not in the repository.
    /// Set REIKA_TEST_FEED to their folder.
    #[test]
    #[ignore]
    fn real_game() {
        let dir = std::path::PathBuf::from(std::env::var("REIKA_TEST_FEED").expect("REIKA_TEST_FEED"));
        let (mut round, mut got) = (Round::default(), vec![]);
        let mut names: Vec<_> = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()).filter(|p| p.extension().map_or(false, |e| e == "bmp")).collect();
        names.sort();
        let mut counts = vec![];
        for (i, path) in names.iter().enumerate() {
            let nr: usize = path.file_stem().unwrap().to_str().unwrap().parse().unwrap();
            let f = std::fs::read(path).unwrap();
            let found = scan(&f[54..]);
            if !found.is_empty() {
                println!("{nr:03}: {:?}", found.iter().map(|m| m.width).collect::<Vec<_>>());
                got.push((nr, found.len()));
            }
            // The next round starts here.
            if [97, 132, 144, 167, 188, 225, 300, 335, 370, 400, 445].contains(&nr) {
                counts.push(round.end(i as u64 * 2000).map_or(0, |p| p.kills.len()));
            }
            let new = round.scan(found.clone(), i as u64 * 2000) | round.scan(found, i as u64 * 2000 + 250);
            if new {
                println!("{nr:03}: kill {}", round.kills());
            }
        }
        counts.push(round.kills() as usize);
        assert_eq!(got, [(58, 1), (59, 1), (86, 1), (87, 1), (88, 2), (89, 1), (115, 1), (116, 1), (161, 1), (162, 1), (180, 1), (181, 1), (182, 1),
            (292, 1), (293, 1), (319, 1), (320, 1), (321, 1), (323, 1), (324, 1), (325, 1), (359, 1), (360, 1), (361, 1),
            (387, 1), (388, 1), (389, 1), (433, 1), (434, 1), (435, 1), (475, 1), (476, 1)]);
        assert_eq!(counts, [3, 1, 0, 1, 1, 0, 1, 2, 1, 1, 1, 1]);
    }

    #[test]
    fn menu() {
        assert!(!wanted(0b00100, 2));
        assert!(wanted(0b00100, 3) && wanted(0b00100, 5));
        assert!(!wanted(0b10000, 4));
        assert!(wanted(0b10000, 6));
        assert!(!wanted(0, 5));
    }

    #[test]
    fn presence() {
        let json = r#"{"presences":[{"puuid":"a","private":"eyJ9"},{"puuid":"b","product":"valorant","x":{"y":"}"}}]}"#;
        let all = objects(json);
        assert_eq!(all.len(), 2);
        assert_eq!(value(all[1], "puuid"), Some("b"));
        assert_eq!(value(r#"{"partyOwnerMatchScoreAllyTeam": 12,"a":1}"#, "partyOwnerMatchScoreAllyTeam"), Some("12"));
        assert_eq!(base64("eyJxdWV1ZUlkIjoiY29tcGV0aXRpdmUifQ=="), br#"{"queueId":"competitive"}"#);
    }

    #[test]
    fn says_why() {
        assert_eq!(doing(Some("unrated"), true, 0), "kills do not count, mode \"unrated\": \"Competitive only\" is on");
        assert_eq!(doing(Some("unrated"), false, 0), "looks for kills, mode \"unrated\"");
        assert_eq!(doing(Some("competitive"), true, 5_000), "looks for kills, mode \"competitive\"");
        assert!(doing(Some("competitive"), true, 30_000).contains("Windowed Fullscreen"));
        // Without the status all modes count.
        assert_eq!(doing(None, true, 0), "looks for kills, unknown mode");
        let mut px = vec![0u8; 700 * 4 * 10];
        // The fourth byte means nothing.
        px.iter_mut().skip(3).step_by(4).for_each(|v| *v = 255);
        assert!(black(&Picture { px: &px, w: 700, h: 10 }));
        px[7 * 4 * 50] = 90;
        assert!(!black(&Picture { px: &px, w: 700, h: 10 }));
    }
}