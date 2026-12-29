//! Auto clip for Valorant. A thread looks at the kill feed 4 times per second while the game is in
//! front, and asks the recorder for a clip at the end of a good round. It only reads the screen and
//! the local status of the Riot Client. It sends nothing to the game.

use crate::killfeed::{self, Picture, Round};
use crate::recorder::Request;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Posted to the recorder window: there is something in `CLIPS`.
pub const WM_APP_AUTO: u32 = WM_APP + 40;
/// The clips of good rounds that the recorder does not know yet.
pub static CLIPS: Mutex<Vec<Request>> = Mutex::new(Vec::new());

/// The settings, as the thread reads them.
pub static MASK: AtomicU32 = AtomicU32::new(0);
pub static RANKED_ONLY: AtomicU32 = AtomicU32::new(0);
pub static PICTURES: AtomicU32 = AtomicU32::new(0);

pub fn set(mask: u32, ranked: bool, pictures: bool) {
    MASK.store(mask, Ordering::Relaxed);
    RANKED_ONLY.store(ranked as u32, Ordering::Relaxed);
    PICTURES.store(pictures as u32, Ordering::Relaxed);
}

pub fn start(window: isize) {
    std::thread::spawn(move || run(window));
}

/// The size of the game picture and its place on the desktop, when Valorant is in front.
unsafe fn game() -> Option<RECT> {
    let front = GetForegroundWindow();
    let mut id = 0;
    GetWindowThreadProcessId(front, Some(&mut id));
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
    let mut name = [0u16; 1024];
    let mut n = name.len() as u32;
    let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut n);
    let _ = CloseHandle(process);
    ok.ok()?;
    if !String::from_utf16_lossy(&name[..n as usize]).to_ascii_lowercase().ends_with("valorant-win64-shipping.exe") {
        return None;
    }
    let mut size = RECT::default();
    GetClientRect(front, &mut size).ok()?;
    let mut at = POINT::default();
    let _ = ClientToScreen(front, &mut at);
    Some(RECT { left: at.x, top: at.y, right: at.x + size.right, bottom: at.y + size.bottom })
}

/// Copy the part of the screen with the kill feed: the upper right corner of the game.
unsafe fn grab(game: RECT) -> Option<(Vec<u8>, usize, usize, f32)> {
    let scale = (game.bottom - game.top) as f32 / 1080.0;
    let w = ((700.0 * scale) as i32).min(game.right - game.left);
    let (y, h) = ((60.0 * scale) as i32, (420.0 * scale) as i32);
    if w <= 0 || h <= 0 {
        return None;
    }
    let screen = GetDC(None);
    let dc = CreateCompatibleDC(screen);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let mut out = None;
    if let Ok(picture) = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0) {
        let old = SelectObject(dc, picture);
        if BitBlt(dc, 0, 0, w, h, screen, game.right - w, game.top + y, SRCCOPY).is_ok() && !bits.is_null() {
            let _ = GdiFlush();
            let px = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
            out = Some((px, w as usize, h as usize, scale));
        }
        SelectObject(dc, old);
        let _ = DeleteObject(picture);
    }
    let _ = DeleteDC(dc);
    ReleaseDC(None, screen);
    out
}

/// One picture of the detector as a BMP file, to find out why it counts wrong.
fn keep(px: &[u8], w: usize, h: usize, nr: u32) {
    let Ok(exe) = std::env::current_exe() else { return };
    let dir = exe.with_file_name("autoclip-pictures");
    let _ = std::fs::create_dir_all(&dir);
    let mut f = b"BM".to_vec();
    for v in [54 + px.len() as u32, 0, 54, 40, w as u32, (h as i32).wrapping_neg() as u32, 0x0020_0001, 0, px.len() as u32, 0, 0, 0, 0] {
        f.extend(v.to_le_bytes());
    }
    f.extend(px);
    let _ = std::fs::write(dir.join(format!("{nr:03}.bmp")), f);
}

/// Ask the Riot Client on this PC. Its certificate is self-made, so it is not checked. The address is always 127.0.0.1.
unsafe fn ask(port: u16, password: &str, path: &str) -> Option<String> {
    struct Net(*mut core::ffi::c_void);
    impl Drop for Net {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = WinHttpCloseHandle(self.0);
                }
            }
        }
    }
    let net = Net(WinHttpOpen(w!("Reika"), WINHTTP_ACCESS_TYPE_NO_PROXY, None, None, 0));
    WinHttpSetTimeouts(net.0, 500, 500, 500, 1000).ok()?;
    let con = Net(WinHttpConnect(net.0, w!("127.0.0.1"), port, 0));
    let req = Net(WinHttpOpenRequest(con.0, w!("GET"), &HSTRING::from(path), None, None, std::ptr::null(), WINHTTP_FLAG_SECURE));
    if req.0.is_null() {
        return None;
    }
    let ignore = SECURITY_FLAG_IGNORE_UNKNOWN_CA | SECURITY_FLAG_IGNORE_CERT_CN_INVALID | SECURITY_FLAG_IGNORE_CERT_DATE_INVALID;
    WinHttpSetOption(Some(req.0), WINHTTP_OPTION_SECURITY_FLAGS, Some(&ignore.to_le_bytes())).ok()?;
    WinHttpSetCredentials(req.0, WINHTTP_AUTH_TARGET_SERVER, WINHTTP_AUTH_SCHEME_BASIC.0, w!("riot"), &HSTRING::from(password), std::ptr::null_mut()).ok()?;
    WinHttpSendRequest(req.0, None, None, 0, 0, 0).ok()?;
    WinHttpReceiveResponse(req.0, std::ptr::null_mut()).ok()?;
    let mut out = vec![];
    let mut part = [0u8; 8192];
    loop {
        let mut n = 0;
        WinHttpReadData(req.0, part.as_mut_ptr() as *mut _, part.len() as u32, &mut n).ok()?;
        if n == 0 || out.len() > 4 << 20 {
            break;
        }
        out.extend(&part[..n as usize]);
    }
    String::from_utf8(out).ok()
}

/// What the Riot Client says about the player: in a match or not, the queue, and the rounds played.
struct Status {
    in_match: bool,
    queue: String,
    rounds: Option<u32>,
}

fn status() -> Option<Status> {
    let lock = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Riot Games\Riot Client\Config\lockfile");
    // name:process:port:password:protocol
    let lock = std::fs::read_to_string(lock).ok()?;
    let mut parts = lock.split(':').skip(2);
    let (port, password) = (parts.next()?.parse().ok()?, parts.next()?);
    let (session, all) = unsafe { (ask(port, password, "/chat/v1/session")?, ask(port, password, "/chat/v4/presences")?) };
    let me = killfeed::value(&session, "puuid")?;
    let mine = killfeed::objects(&all).into_iter().find(|o| killfeed::value(o, "puuid") == Some(me) && killfeed::value(o, "product") == Some("valorant"))?;
    let private = String::from_utf8(killfeed::base64(killfeed::value(mine, "private")?)).ok()?;
    let number = |name: &str| killfeed::value(&private, name).and_then(|v| v.parse::<u32>().ok());
    Some(Status {
        in_match: killfeed::value(&private, "sessionLoopState")? == "INGAME",
        queue: killfeed::value(&private, "queueId").unwrap_or_default().to_string(),
        rounds: number("partyOwnerMatchScoreAllyTeam").zip(number("partyOwnerMatchScoreEnemyTeam")).map(|(a, b)| a + b),
    })
}

fn run(window: isize) {
    let start = Instant::now();
    let mut round = Round::default();
    let (mut rounds, mut ranked, mut known) = (None, true, None);
    // When to close the round, after its end was seen.
    let mut close_at = None;
    let (mut asked, mut pictured, mut pictures) = (0u64, 0u64, 0u32);
    // For the log: the mode of the match (None = not in a match), since when the picture is black, and the last line.
    let (mut mode, mut dark, mut said) = (None, None, String::new());
    loop {
        std::thread::sleep(Duration::from_millis(250));
        let mask = MASK.load(Ordering::Relaxed);
        if mask == 0 {
            round = Round::default();
            close_at = None;
            continue;
        }
        let now = start.elapsed().as_millis() as u64;
        let front = unsafe { game() };
        if now >= asked + 1000 && (front.is_some() || round.kills() > 0) {
            asked = now;
            let s = status();
            if known != Some(s.is_some()) {
                known = Some(s.is_some());
                crate::log::note(if s.is_some() {
                    "Auto clip: the Riot Client tells the rounds"
                } else {
                    "Auto clip: no status from the Riot Client. A round ends 45 s after the last kill, and all modes count"
                });
            }
            let was = std::mem::replace(&mut mode, match &s {
                Some(s) => s.in_match.then(|| Some(s.queue.clone())),
                None => Some(None),
            });
            // Each match gets its line.
            if was != mode {
                (dark, said) = (None, String::new());
            }
            match &s {
                Some(s) => {
                    ranked = s.queue == "competitive";
                    let over = !s.in_match || (rounds.is_some() && s.rounds.is_some() && s.rounds != rounds);
                    if over && round.kills() > 0 && close_at.is_none() {
                        close_at = Some(now + killfeed::TAIL);
                    }
                    rounds = s.rounds;
                }
                None => (ranked, rounds) = (true, None),
            }
        }
        let picture = front.and_then(|g| unsafe { grab(g) });
        if front.is_some() {
            if picture.as_ref().map_or(true, |(px, w, h, _)| killfeed::black(&Picture { px, w: *w, h: *h })) {
                dark.get_or_insert(now);
            } else {
                dark = None;
            }
            if let Some(queue) = &mode {
                let text = killfeed::doing(queue.as_deref(), RANKED_ONLY.load(Ordering::Relaxed) == 1, dark.map_or(0, |t| now - t));
                if text != said {
                    crate::log::note(format!("Auto clip: {text}"));
                    said = text;
                }
            }
        } else {
            // The user is in another window. That time says nothing about the game.
            dark = None;
        }
        if let Some((px, w, h, scale)) = picture {
            let found = if RANKED_ONLY.load(Ordering::Relaxed) == 1 && !ranked { vec![] } else { killfeed::own_kills(&Picture { px: &px, w, h }, scale) };
            let new = round.scan(found, now);
            if new {
                crate::log::note(format!("Auto clip: kill {} of this round", round.kills()));
                if round.kills() >= 5 {
                    close_at.get_or_insert(now + killfeed::TAIL);
                }
            }
            if PICTURES.load(Ordering::Relaxed) == 1 && pictures < 300 && (new || now >= pictured + 2000) {
                pictured = now;
                keep(&px, w, h, pictures);
                pictures += 1;
            }
        }
        // Without the status of the client, or if it never changes, a quiet time ends the round.
        let quiet = if rounds.is_some() { 150_000 } else { 45_000 };
        // A kill after the end of the round counts too, and the clip needs the time after it.
        if close_at.map_or(false, |t| now >= t && round.quiet_for(now) >= killfeed::AFTER) || round.quiet_for(now) >= quiet {
            close_at = None;
            if let Some(part) = round.end(now) {
                let kills = part.kills.len() as u32;
                if killfeed::wanted(mask, kills) {
                    crate::log::note(format!("Auto clip: {kills} kills, saving {:.1} s", (part.end - part.start) as f64 / 1000.0));
                    let kills = part.kills.iter().map(|t| now - t).collect();
                    CLIPS.lock().unwrap().push(Request { made: start + Duration::from_millis(now), start: now - part.start, end: now - part.end, kills });
                    unsafe {
                        let _ = PostMessageW(HWND(window as *mut _), WM_APP_AUTO, WPARAM(0), LPARAM(0));
                    }
                }
            }
        }
    }
}
