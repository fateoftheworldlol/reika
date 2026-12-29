//! Uploads a clip and gets a link that Discord plays in the chat. For people without Nitro.
//!
//! Only the window runs this, and only when the user asks for it in the menu of a clip and chooses a host there.
//! Both hosts belong together and have an open API without an account: https://litterbox.catbox.moe/tools.php and
//! https://catbox.moe/tools.php. They get the video and nothing else: the name of the file on this PC is not sent.

use crate::app::wide;
use crate::update::Net;
use std::io::Read;
use std::path::Path;
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Networking::WinHttp::*;

pub struct Host {
    pub name: &'static str,
    pub icon: &'static str,
    /// How long the link works, for the menu and for the message.
    pub stays: &'static str,
    pub said: &'static str,
    url: &'static str,
    /// The value of the field "time". None = the host has no such field.
    time: Option<&'static str>,
}

pub const HOSTS: [Host; 2] = [
    Host { name: "Litterbox", icon: crate::icons::BOX, stays: "3 days", said: "works for 3 days", url: "https://litterbox.catbox.moe/resources/internals/api.php", time: Some("72h") },
    // Without an account nobody can delete a file there.
    Host { name: "Catbox", icon: crate::icons::CAT, stays: "For good", said: "stays online", url: "https://catbox.moe/user/api.php", time: None },
];

/// A website that takes no uploads from programs: Streamable has no such API, and the terms of pan.tools forbid it.
/// Reika makes the file, opens the page and the folder, and the user puts the file there.
pub struct Site {
    pub name: &'static str,
    pub icon: &'static str,
    pub page: &'static str,
    /// What the site takes without an account: MB, and seconds.
    pub mb: u32,
    pub seconds: f64,
}

/// Looked up on 2026-12-28: Streamable takes 250 MB and 10 minutes, pan.tools 1 GB.
pub const SITES: [Site; 2] = [
    Site { name: "Streamable", icon: crate::icons::PLAYER_PLAY, page: "https://streamable.com/", mb: 240, seconds: 600.0 },
    Site { name: "pan.tools", icon: crate::icons::PI, page: "https://pan.tools/tools/files", mb: 950, seconds: f64::MAX },
];

/// Discord shows larger videos as a plain link, and everybody who looks at one has to load it.
pub const MOST_MB: u32 = 95;

/// The host has a fault of its own (500 to 599). It is not about the clip, and the next try can work.
pub const HOST_FAULT: windows::core::HRESULT = windows::core::HRESULT(0x8019_01f4u32 as i32);

/// Do `f`, and up to two times more when the host has a fault. `wait` is the pause before the next try: false = stop.
pub fn again<T>(mut f: impl FnMut() -> Result<T>, wait: impl Fn() -> bool) -> Result<T> {
    for _ in 0..2 {
        match f() {
            Err(e) if e.code() == HOST_FAULT => {
                if !wait() {
                    return Err(E_ABORT.into());
                }
            }
            r => return r,
        }
    }
    f()
}

/// What comes before the file and after it in a form with one file.
fn form(mark: &str, time: Option<&str>) -> (String, String) {
    let field = |name: &str, value: &str| format!("--{mark}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n");
    let file = format!("--{mark}\r\nContent-Disposition: form-data; name=\"fileToUpload\"; filename=\"clip.mp4\"\r\nContent-Type: video/mp4\r\n\r\n");
    (field("reqtype", "fileupload") + &time.map_or(String::new(), |t| field("time", t)) + &file, format!("\r\n--{mark}--\r\n"))
}

/// The host answers with the link, or with an error as text. Only a link to a video may go to the clipboard.
fn link(answer: &str) -> Option<String> {
    let t = answer.trim();
    let host = t.strip_prefix("https://")?.split('/').next()?;
    let ok = (host == "catbox.moe" || host.ends_with(".catbox.moe")) && t.ends_with(".mp4") && t.len() < 200 && t.chars().all(|c| c.is_ascii_alphanumeric() || ":/.-_".contains(c));
    ok.then(|| t.to_string())
}

/// Send the file to `to` and return the link. `step` gets the part that is done and returns false to stop.
pub unsafe fn upload(to: &Host, file: &Path, step: &dyn Fn(f32) -> bool) -> Result<String> {
    let url = to.url;
    let (secure, rest) = match url.strip_prefix("https://") {
        Some(r) => (true, r),
        None => (false, url.strip_prefix("http://").ok_or(E_INVALIDARG)?),
    };
    let (host, path) = rest.split_once('/').ok_or(E_INVALIDARG)?;
    let (host, port) = host.split_once(':').map_or((host, if secure { 443 } else { 80 }), |(h, p)| (h, p.parse().unwrap_or(0)));
    let (host, path) = (wide(host), wide(&format!("/{path}")));

    let start = std::time::Instant::now();
    let mut f = std::fs::File::open(file)?;
    let len = f.metadata()?.len();
    let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let mark = format!("----Reika{time:x}");
    let (head, tail) = form(&mark, to.time);
    let all = u32::try_from(head.len() as u64 + len + tail.len() as u64).map_err(|_| E_INVALIDARG)?;

    let net = Net::new(WinHttpOpen(w!("Reika"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
    // The host needs a moment for the answer after the last byte.
    WinHttpSetTimeouts(net.0, 10_000, 10_000, 60_000, 120_000)?;
    let con = Net::new(WinHttpConnect(net.0, PCWSTR(host.as_ptr()), port, 0))?;
    let flags = if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
    let req = Net::new(WinHttpOpenRequest(con.0, w!("POST"), PCWSTR(path.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags))?;
    let kind: Vec<u16> = format!("Content-Type: multipart/form-data; boundary={mark}").encode_utf16().collect();
    WinHttpSendRequest(req.0, Some(&kind), None, 0, all, 0)?;

    let send = |mut b: &[u8]| -> Result<()> {
        while !b.is_empty() {
            let mut n = 0;
            WinHttpWriteData(req.0, Some(b.as_ptr() as *const _), b.len() as u32, &mut n)?;
            if n == 0 {
                return Err(E_FAIL.into());
            }
            b = &b[n as usize..];
        }
        Ok(())
    };
    send(head.as_bytes())?;
    let (mut part, mut done) = (vec![0u8; 64 << 10], 0u64);
    while done < len {
        let n = f.read(&mut part)?;
        // Somebody else made the file shorter. The host still waits for the rest.
        if n == 0 {
            return Err(E_FAIL.into());
        }
        let n = n.min((len - done) as usize);
        send(&part[..n])?;
        done += n as u64;
        if !step(done as f32 / len as f32) {
            return Err(E_ABORT.into());
        }
    }
    send(tail.as_bytes())?;
    WinHttpReceiveResponse(req.0, std::ptr::null_mut())?;

    let (mut code, mut n) = (0u32, 4u32);
    WinHttpQueryHeaders(req.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut code as *mut _ as *mut _), &mut n, std::ptr::null_mut())?;
    let mut answer = vec![];
    while answer.len() < 4096 {
        let (mut b, mut n) = ([0u8; 1024], 0);
        WinHttpReadData(req.0, b.as_mut_ptr() as *mut _, b.len() as u32, &mut n)?;
        if n == 0 {
            break;
        }
        answer.extend(&b[..n as usize]);
    }
    let answer = String::from_utf8_lossy(&answer).into_owned();
    link(&answer).filter(|_| code == 200).ok_or_else(|| {
        let text: String = answer.chars().filter(|c| !c.is_control()).take(120).collect();
        crate::log::note(format!("{} answered {code} after {:.0} s and {:.1} MB: {text}", to.name, start.elapsed().as_secs_f32(), len as f64 / 1e6));
        if code / 100 == 5 { HOST_FAULT.into() } else { E_FAIL.into() }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn only_links_to_videos() {
        assert_eq!(link(" https://litter.catbox.moe/ab12cd.mp4\n").as_deref(), Some("https://litter.catbox.moe/ab12cd.mp4"));
        for bad in ["", "No file given", "http://litter.catbox.moe/a.mp4", "https://catbox.moe.evil.com/a.mp4", "https://evilcatbox.moe/a.mp4", "https://litter.catbox.moe/a.exe", "https://litter.catbox.moe/a b.mp4", "<html>https://litter.catbox.moe/a.mp4"] {
            assert_eq!(link(bad), None, "{bad}");
        }
    }

    #[test]
    fn tries_again() {
        let run = |answers: &[Option<windows::core::HRESULT>], go: bool| {
            let mut n = 0;
            let r = again(|| { n += 1; answers[n - 1].map_or(Ok(n), |e| Err(e.into())) }, || go);
            (r.map_err(|e| e.code()), n)
        };
        let bad = Some(HOST_FAULT);
        assert_eq!(run(&[bad, None], true), (Ok(2), 2));
        assert_eq!(run(&[bad, bad, bad], true), (Err(HOST_FAULT), 3));
        assert_eq!(run(&[Some(E_FAIL)], true), (Err(E_FAIL), 1));
        assert_eq!(run(&[bad], false), (Err(E_ABORT), 1));
    }

    /// A host on this PC gets exactly the file, and the name on the disk stays here.
    #[test]
    fn sends_the_file() {
        let file = std::env::temp_dir().join(format!("reika-secret-name-{}.mp4", std::process::id()));
        let data: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect();
        std::fs::write(&file, &data).unwrap();
        for (status, answer) in [("200 OK", "https://litter.catbox.moe/ab12cd.mp4"), ("500 Broken", "https://litter.catbox.moe/ab12cd.mp4"), ("200 OK", "too large")] {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url: &'static str = format!("http://127.0.0.1:{}/api", l.local_addr().unwrap().port()).leak();
            // Catbox has no field for the time.
            let time = status.starts_with('2').then_some("72h");
            let host = std::thread::spawn(move || {
                let (mut s, _) = l.accept().unwrap();
                s.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
                let (mut got, mut b) = (vec![], [0u8; 8192]);
                let find = |v: &[u8], x: &[u8]| v.windows(x.len()).position(|w| w == x);
                loop {
                    let n = s.read(&mut b).unwrap();
                    got.extend(&b[..n]);
                    if let Some(p) = find(&got[..got.len().min(2000)], b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&got[..p]).to_lowercase();
                        let len: usize = head.split("content-length: ").nth(1).unwrap().lines().next().unwrap().trim().parse().unwrap();
                        if got.len() >= p + 4 + len || n == 0 {
                            assert_eq!(got.len(), p + 4 + len);
                            break;
                        }
                    }
                }
                write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len()).unwrap();
                got
            });
            let steps = std::cell::Cell::new(0.0);
            let r = unsafe { upload(&Host { url, time, ..HOSTS[0] }, &file, &|x| { steps.set(x); true }) };
            let got = host.join().unwrap();
            assert_eq!(r.as_ref().ok().map(|s| s.as_str()), (status == "200 OK" && answer.starts_with("https")).then_some(answer));
            assert_eq!(r.as_ref().err().map(|e| e.code() == HOST_FAULT), (answer.len() < 10 || status != "200 OK").then_some(status != "200 OK"));
            assert_eq!(steps.get(), 1.0);
            assert!(got.windows(data.len()).any(|w| w == data), "the file arrived");
            let text = String::from_utf8_lossy(&got);
            assert_eq!(text.contains("name=\"time\"\r\n\r\n72h\r\n"), time.is_some());
            assert!(text.contains("name=\"reqtype\"\r\n\r\nfileupload\r\n") && !text.contains("secret"));
        }
        std::fs::remove_file(&file).unwrap();
    }
}