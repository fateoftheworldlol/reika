//! Two short sounds: a key saves a clip (or a recording was saved), and a clip was not saved. They are calculated here, so there is no sound file.
//! The popup process plays them. The recorder itself loads nothing for them.

use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT, SND_SYNC};

const RATE: usize = 48_000;

/// Start in seconds, pitch in Hz, time until the note is quiet.
type Note = (f32, f32, f32);

/// Two light notes that go up: it worked.
const SAVED: [Note; 2] = [(0.0, 659.3, 0.075), (0.080, 987.8, 0.120)];
/// Two low notes that go down: it did not work.
const FAILED: [Note; 2] = [(0.0, 311.1, 0.080), (0.130, 207.7, 0.150)];

fn samples(notes: &[Note]) -> Vec<i16> {
    let end = notes.iter().map(|n| n.0 + 5.5 * n.2).fold(0.0, f32::max);
    let mut v = vec![0f32; (end * RATE as f32) as usize];
    for (at, hz, long) in notes {
        for (i, s) in v.iter_mut().enumerate().skip((at * RATE as f32) as usize) {
            let t = i as f32 / RATE as f32 - at;
            // Like a small wooden bar: the high parts are gone sooner. A soft start, so there is no click.
            let part = |k: f32, loud: f32, fast: f32| loud * (std::f32::consts::TAU * hz * k * t).sin() * (-t * fast / long).exp();
            *s += (t / 0.003).min(1.0) * (part(1.0, 1.0, 1.0) + part(2.0, 0.22, 2.2) + part(3.9, 0.16, 5.0));
        }
    }
    let top = v.iter().fold(0f32, |a, b| a.max(b.abs()));
    let n = v.len();
    // The end goes to zero.
    v.iter().enumerate().map(|(i, s)| (s / top * 0.34 * ((n - i) as f32 / 480.0).min(1.0) * 32767.0) as i16).collect()
}

/// Where the sound of a key is in a recording (one channel), and how much it is like it there: 1 = the same.
/// The first 50 ms are enough, so it also finds a sound that is cut off.
#[cfg(test)]
pub fn find(sound: &[f32]) -> (usize, f32) {
    let key: Vec<f32> = samples(&SAVED)[..RATE / 20].iter().map(|v| *v as f32).collect();
    let size = |v: &[f32]| v.iter().map(|x| x * x).sum::<f32>().sqrt();
    let all = size(&key);
    let like = |w: &[f32]| w.iter().zip(&key).map(|(a, b)| a * b).sum::<f32>() / (all * size(w)).max(1e-9);
    sound.windows(key.len()).map(like).enumerate().fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a })
}

/// A complete WAV file, one channel.
fn wav(ok: bool) -> Vec<u8> {
    let data: Vec<u8> = samples(if ok { &SAVED } else { &FAILED }).iter().flat_map(|s| s.to_le_bytes()).collect();
    let mut f = Vec::with_capacity(44 + data.len());
    f.extend(b"RIFF");
    f.extend((36 + data.len() as u32).to_le_bytes());
    f.extend(b"WAVEfmt ");
    f.extend(16u32.to_le_bytes());
    for v in [1u16, 1] {
        f.extend(v.to_le_bytes());
    }
    f.extend((RATE as u32).to_le_bytes());
    f.extend((RATE as u32 * 2).to_le_bytes());
    for v in [2u16, 16] {
        f.extend(v.to_le_bytes());
    }
    f.extend(b"data");
    f.extend((data.len() as u32).to_le_bytes());
    f.extend(data);
    f
}

/// `wait`: return when the sound is over. Else it plays while the popup is there.
pub fn play(ok: bool, wait: bool) {
    // Windows reads the memory until the end of the sound. The process is short, so nobody frees it.
    let f: &'static [u8] = Box::leak(wav(ok).into_boxed_slice());
    unsafe {
        let _ = PlaySoundW(PCWSTR(f.as_ptr() as *const u16), None, SND_MEMORY | SND_NODEFAULT | if wait { SND_SYNC } else { SND_ASYNC });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Short, not too loud, quiet at both ends. Nothing is played. `REIKA_SOUNDS` = folder for the two files.
    #[test]
    fn sounds() {
        for (ok, name) in [(true, "saved.wav"), (false, "failed.wav")] {
            let s = samples(if ok { &SAVED } else { &FAILED });
            let top = s.iter().map(|v| v.unsigned_abs()).max().unwrap();
            println!("{name}: {} ms, top {top}", s.len() * 1000 / RATE);
            assert!(s.len() < RATE && (10_000..12_000).contains(&top));
            assert!(s[0].abs() < 50 && s[s.len() - 1].abs() < 50);
            let f = wav(ok);
            assert_eq!(f.len(), 44 + s.len() * 2);
            if let Ok(d) = std::env::var("REIKA_SOUNDS") {
                std::fs::write(std::path::Path::new(&d).join(name), f).unwrap();
            }
        }
    }
}
