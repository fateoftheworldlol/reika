//! The installer and the uninstaller. They are this same program: a copy with "setup" in its file name
//! (`ReikaSetup.exe`) shows the steps and puts itself into a folder as `reika.exe`. So there is no second program to
//! build, and nothing to unpack. `reika.exe --uninstall` takes everything away again. Clips always stay.
//! It needs no administrator: all of it belongs to the user.

use crate::app::{self, wide, CMD_QUIT, UI_CLASS, WINDOW_CLASS, WM_APP_COMMAND};
use crate::gfx::*;
use crate::icons;
use crate::motion::Motion;
use crate::settings::Settings;
use crate::update::VERSION;
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, Interface, GUID, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("reika_setup");
const NAME: &str = "Reika";
const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
/// The list "Installed apps" of Windows.
const APPS: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
/// The copy of the program that takes the installed one away. A program cannot delete its own file.
const HELPER: &str = "reika-uninstall-";
/// The licenses ask to be with each copy of the program.
const LICENSES: [&str; 3] = [include_str!("../LICENSE"), include_str!("../docs/funnel-display-license.txt"), include_str!("../docs/tabler-license.txt")];
const PROGRAM: [&str; 5] = ["reika.exe", "reika-new.exe", "reika-update.exe", "reika-before-update.exe", "licenses.txt"];
const DATA: [&str; 6] = ["reika.ini", "reika-favorites.txt", "reika-games.txt", "reika-covers.txt", "reika-recording.txt", "reika-log.txt"];

const W: f32 = 560.0;
const H: f32 = 400.0;
/// The work in the thread is done.
const WM_DONE: u32 = WM_APP + 1;

/// Is this copy of the program the installer? A browser or a chat can change the name a little: "Reika_Setup (1).exe".
pub fn is_setup(exe: &Path) -> bool {
    exe.file_stem().map_or(false, |n| n.to_string_lossy().to_lowercase().contains("setup"))
}

/// The folder for the program inside the one that the user chose.
fn inside(chosen: &Path) -> PathBuf {
    if chosen.file_name().map_or(false, |n| n.eq_ignore_ascii_case(NAME)) { chosen.into() } else { chosen.join(NAME) }
}

unsafe fn known(id: &GUID) -> Option<PathBuf> {
    let p = SHGetKnownFolderPath(id, KF_FLAG_CREATE, None).ok()?;
    let s = p.to_string().ok();
    CoTaskMemFree(Some(p.0 as *const _));
    s.map(PathBuf::from)
}

unsafe fn read(key: &str, name: &str) -> Option<String> {
    let (key, name, mut b) = (wide(key), wide(name), [0u16; 1024]);
    let mut n = std::mem::size_of_val(&b) as u32;
    RegGetValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as *mut _), Some(&mut n)).ok().ok()?;
    Some(String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]))
}

unsafe fn put(key: &str, name: &str, kind: REG_VALUE_TYPE, data: &[u8]) -> std::io::Result<()> {
    let (key, name) = (wide(key), wide(name));
    RegSetKeyValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()), kind.0, Some(data.as_ptr() as *const _), data.len() as u32).ok().map_err(Error::from)
}

unsafe fn put_text(key: &str, name: &str, text: &str) -> std::io::Result<()> {
    put(key, name, REG_SZ, &wide(text).iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<_>>())
}

/// The places outside the program folder. A test has its own ones.
#[derive(Clone)]
struct Places {
    /// The name of the shortcuts and in the registry.
    name: String,
    desktop: Option<PathBuf>,
    menu: Option<PathBuf>,
}

impl Places {
    unsafe fn real() -> Places {
        Places { name: NAME.into(), desktop: known(&FOLDERID_Desktop), menu: known(&FOLDERID_Programs) }
    }
    fn apps(&self) -> String {
        format!("{APPS}\\{}", self.name)
    }
    fn link(&self, folder: &Option<PathBuf>) -> Option<PathBuf> {
        folder.as_ref().map(|f| f.join(format!("{}.lnk", self.name)))
    }
    /// The folder of the program, when it is on this PC.
    unsafe fn installed(&self) -> Option<PathBuf> {
        read(&self.apps(), "InstallLocation").map(PathBuf::from).filter(|p| p.join("reika.exe").is_file())
    }
}

#[derive(Clone)]
struct Plan {
    dir: PathBuf,
    at: Places,
    desktop: bool,
    start: bool,
    /// OpenClip, as this program was called before: its settings come over and it does not start any more.
    old: Option<PathBuf>,
}

/// Try again for some seconds: a program that ends holds its file for a moment, and so does a virus scanner.
fn patient(mut f: impl FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
    let t = Instant::now();
    loop {
        match f() {
            Err(e) if e.kind() != ErrorKind::NotFound && t.elapsed().as_secs() < 8 => std::thread::sleep(Duration::from_millis(100)),
            r => return r,
        }
    }
}

/// End the recorder and the window. A clip that is on its way to the disk gets ready first.
unsafe fn close() {
    let find = |class| FindWindowW(class, None).ok().filter(|h| !h.is_invalid());
    if let Some(h) = find(WINDOW_CLASS) {
        let _ = PostMessageW(h, WM_APP_COMMAND, WPARAM(CMD_QUIT), LPARAM(0));
    }
    if let Some(h) = find(UI_CLASS) {
        let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    let t = Instant::now();
    while (find(WINDOW_CLASS).is_some() && t.elapsed() < app::LAST_SAVE) || (find(UI_CLASS).is_some() && t.elapsed().as_secs() < 10) {
        std::thread::sleep(Duration::from_millis(30));
    }
}

unsafe fn shortcut(at: &Path, exe: &Path) -> windows::core::Result<()> {
    let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
    let (target, dir) = (wide(&exe.display().to_string()), wide(&exe.with_file_name("").display().to_string()));
    l.SetPath(PCWSTR(target.as_ptr()))?;
    l.SetArguments(w!("--open"))?;
    l.SetWorkingDirectory(PCWSTR(dir.as_ptr()))?;
    l.SetIconLocation(PCWSTR(target.as_ptr()), 0)?;
    l.SetDescription(w!("Clips of your games"))?;
    let at = wide(&at.display().to_string());
    l.cast::<IPersistFile>()?.Save(PCWSTR(at.as_ptr()), true)
}

/// Put the program `from` on this PC. `close` ends the one that runs.
/// What can go wrong because of the folder comes first, so an error there changes nothing.
unsafe fn install(p: &Plan, from: &Path, close: &dyn Fn()) -> std::io::Result<()> {
    std::fs::create_dir_all(&p.dir)?;
    let (exe, new) = (p.dir.join("reika.exe"), p.dir.join("reika-new.exe"));
    // Not `copy`: that also takes the mark "from the internet", and Windows would ask again at each start.
    let data = std::fs::read(from)?;
    std::fs::write(&new, &data)?;
    close();
    patient(|| std::fs::rename(&new, &exe)).inspect_err(|_| drop(std::fs::remove_file(&new)))?;
    std::fs::write(p.dir.join("licenses.txt"), format!("Reika is made from OpenClip by m0r1s (https://github.com/m0r1s/openclip).\r\n\r\n{}\r\n\r\nFont: Funnel Display\r\n\r\n{}\r\n\r\nIcons: Tabler Icons\r\n\r\n{}", LICENSES[0], LICENSES[1], LICENSES[2]))?;
    if let Some(old) = &p.old {
        app::replace_old(old);
        Settings::adopt(&old.with_file_name(""), &p.dir);
    }
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    if let Some(l) = p.at.link(&p.at.menu) {
        shortcut(&l, &exe)?;
    }
    if let Some(l) = p.at.link(&p.at.desktop) {
        if p.desktop {
            shortcut(&l, &exe)?;
        } else {
            let _ = std::fs::remove_file(l);
        }
    }
    if p.start {
        put_text(RUN, &p.at.name, &format!("\"{}\"", exe.display()))?;
    } else {
        forget(RUN, &p.at.name);
    }
    let apps = p.at.apps();
    for (name, text) in [
        ("DisplayName", p.at.name.clone()),
        ("DisplayVersion", VERSION.into()),
        ("Publisher", NAME.into()),
        ("DisplayIcon", exe.display().to_string()),
        ("InstallLocation", p.dir.display().to_string()),
        ("UninstallString", format!("\"{}\" --uninstall", exe.display())),
    ] {
        put_text(&apps, name, &text)?;
    }
    for (name, v) in [("EstimatedSize", data.len() as u32 / 1024), ("NoModify", 1), ("NoRepair", 1)] {
        put(&apps, name, REG_DWORD, &v.to_le_bytes())?;
    }
    Ok(())
}

/// After an update: the list "Installed apps" shows this version. Only when the installer made the entry for this copy.
pub fn updated(exe: &Path) {
    unsafe { note_version(&Places::real(), exe) }
}

unsafe fn note_version(at: &Places, exe: &Path) {
    if at.installed().map_or(false, |d| Some(d.as_path()) == exe.parent()) {
        let _ = put_text(&at.apps(), "DisplayVersion", VERSION);
    }
}

unsafe fn forget(key: &str, name: &str) {
    let (key, name) = (wide(key), wide(name));
    let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()));
}

/// Take the program away. Only files that Reika made go: the user can have others in this folder.
/// `data` = the settings, the favorites and the log too.
unsafe fn uninstall(dir: &Path, at: &Places, data: bool, close: &dyn Fn()) -> std::io::Result<()> {
    close();
    let remove = |p: PathBuf| match patient(|| std::fs::remove_file(&p)) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    };
    for f in PROGRAM {
        remove(dir.join(f))?;
    }
    if data {
        for f in DATA {
            remove(dir.join(f))?;
        }
        // The pictures of the detector: 000.bmp and so on.
        let pictures = dir.join("autoclip-pictures");
        for f in std::fs::read_dir(&pictures).into_iter().flatten().flatten().map(|e| e.path()) {
            if f.extension().map_or(false, |e| e == "bmp") && f.file_stem().map_or(false, |n| n.to_string_lossy().bytes().all(|b| b.is_ascii_digit())) {
                remove(f)?;
            }
        }
        let _ = std::fs::remove_dir(pictures);
    }
    for l in [at.link(&at.desktop), at.link(&at.menu)].into_iter().flatten() {
        remove(l)?;
    }
    forget(RUN, &at.name);
    let key = wide(&at.apps());
    let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()));
    // It stays when something is left in it.
    let _ = std::fs::remove_dir(dir);
    Ok(())
}

/// What the user reads after an error.
fn reason(e: &Error) -> String {
    match e.kind() {
        ErrorKind::PermissionDenied => "Windows does not allow it. Close Reika, or choose another folder.".into(),
        ErrorKind::StorageFull => "The disk is full.".into(),
        _ => format!("{e}"),
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page {
    Welcome,
    Options,
    Working,
    Done,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Hash, Debug)]
enum Act {
    Next,
    Back,
    Folder,
    Desktop,
    Start,
    Old,
    Open,
    Data,
}

struct Setup {
    hwnd: HWND,
    /// This is the uninstaller.
    remove: bool,
    /// The program is on this PC already: only its files change.
    update: bool,
    page: Page,
    plan: Plan,
    /// OpenClip is here. The user can say no to `plan.old`.
    old: Option<PathBuf>,
    /// Open Reika at the end.
    open: bool,
    /// Remove the settings too.
    data: bool,
    error: String,
    /// The key for a clip, for the last page.
    key: String,
    result: Arc<Mutex<Option<std::io::Result<()>>>>,
    mo: Motion,
    logo: Option<(Vec<u8>, usize)>,
    hits: Vec<(R, Act)>,
    mouse: (f32, f32),
    down: Option<Act>,
    /// The thing that the Tab key chose.
    focus: Option<Act>,
}

impl Setup {
    fn new(plan: Plan, remove: bool, update: bool, old: Option<PathBuf>, still: bool) -> Setup {
        Setup { hwnd: HWND::default(), remove, update, page: Page::Welcome, plan, old, open: true, data: false, error: String::new(), key: String::new(), result: Default::default(), mo: Motion::new(still), logo: None, hits: vec![], mouse: (-1.0, -1.0), down: None, focus: None }
    }

    fn hit(&self) -> Option<Act> {
        self.hits.iter().find(|h| h.0.has(self.mouse.0, self.mouse.1)).map(|h| h.1)
    }

    /// The light of a thing under the mouse. Its place gets the clicks.
    unsafe fn lit(&mut self, c: &Canvas, b: R, a: Act) -> f32 {
        self.hits.push((b, a));
        if self.focus == Some(a) {
            c.ring(b.grow(2.5), 10.0, wa(0.6), 1.5);
        }
        let on = b.has(self.mouse.0, self.mouse.1);
        self.mo.to(("lit", a), 0.0, on as u32 as f32 * if self.down == Some(a) { 1.6 } else { 1.0 }, 26.0)
    }

    unsafe fn button(&mut self, c: &Canvas, b: R, text: &str, a: Act, white: bool) {
        let k = self.lit(c, b, a);
        if white {
            c.fill(b, 8.0, mix(C(0xe6e6e6, 1.0), if k > 1.0 { C(0xc4c4c4, 1.0) } else { WHITE }, k));
        } else {
            c.flat(b, 8.0, k);
        }
        c.text(text, r(b.x, b.y - 0.5, b.w, b.h), 13.0, true, Al::C, if white { INK } else { TEXT });
    }

    /// One line with a switch.
    unsafe fn switch(&mut self, c: &Canvas, y: f32, icon: &'static str, text: &str, sub: &str, on: bool, a: Act) {
        let q = r(40.0, y, W - 80.0, 44.0);
        let h = self.lit(c, q, a).min(1.0);
        c.fill(q, 8.0, wa(0.04 + 0.03 * h));
        c.icon_text(icon, r(q.x + 14.0, q.y, 20.0, q.h), 13.5, false, SUB);
        c.text(text, r(q.x + 44.0, q.y - 0.5, 200.0, q.h), 13.5, false, Al::L, TEXT);
        c.text(sub, r(q.x + 200.0, q.y - 0.5, q.w - 270.0, q.h), 12.0, false, Al::R, DIM);
        let k = self.mo.on(("switch", a), on, 36.0);
        let b = r(q.right() - 58.0, q.y + 10.0, 44.0, 24.0);
        c.sunk(b, 12.0);
        c.fill(b, 12.0, C(0xe6e6e6, k));
        c.fill(r(b.x + 4.0 + 20.0 * k, b.y + 4.0, 16.0, 16.0), 8.0, mix(C(0x6a6a6a, 1.0), INK, k));
    }

    unsafe fn draw(&mut self, c: &Canvas) {
        self.mo.frame();
        self.hits.clear();
        c.clear(FRAME);
        let page = self.page;
        let k = self.mo.enter(("page", page as u32), 0.0, 60.0);
        let all = r(0.0, 0.0, W, H);
        let me = self as *mut Setup;
        c.group(k, 8.0 * (1.0 - k), 1.0, all, || (*me).content(c));
        // The buttons do not move with the page.
        c.fill(r(0.0, H - 68.0, W, 1.0), 0.0, wa(0.08));
        let (next, white) = match page {
            Page::Welcome if self.remove => ("Uninstall", true),
            Page::Welcome if self.update => ("Update", true),
            Page::Welcome => ("Next", true),
            Page::Options => ("Install", true),
            Page::Working => return,
            Page::Done if self.remove || !self.open => ("Close", true),
            Page::Done => ("Finish", true),
            Page::Failed => ("Try again", true),
        };
        self.button(c, r(W - 40.0 - 120.0, H - 51.0, 120.0, 34.0), next, Act::Next, white);
        if page == Page::Options || (page == Page::Failed && !self.remove && !self.update) {
            self.button(c, r(W - 40.0 - 120.0 - 10.0 - 90.0, H - 51.0, 90.0, 34.0), "Back", Act::Back, false);
        }
    }

    unsafe fn content(&mut self, c: &Canvas) {
        let head = |title: &str, sub: &str| {
            c.text(title, r(40.0, 28.0, W - 80.0, 30.0), 21.0, true, Al::L, TEXT);
            c.text(sub, r(40.0, 58.0, W - 80.0, 22.0), 13.0, false, Al::L, SUB);
        };
        match self.page {
            Page::Welcome => {
                if let Some((px, n)) = &self.logo {
                    c.pixels(px, *n, *n, r(W / 2.0 - 40.0, 48.0, 80.0, 80.0));
                }
                let (title, lines) = if self.remove {
                    ("Remove Reika?".to_string(), ["The program and its shortcuts go. Your clips stay.", ""])
                } else if self.update {
                    (format!("Update to Reika {VERSION}"), ["Reika is on this PC already. Your settings and clips stay.", "Reika closes for a moment if it runs."])
                } else {
                    ("Welcome to Reika".to_string(), ["Reika records your game in the background. Press a key and", "the last seconds are a clip. It can clip Valorant kills by itself."])
                };
                c.text(&title, r(40.0, 146.0, W - 80.0, 34.0), 24.0, true, Al::C, TEXT);
                for (i, l) in lines.iter().enumerate() {
                    c.text(l, r(40.0, 186.0 + i as f32 * 20.0, W - 80.0, 20.0), 13.5, false, Al::C, SUB);
                }
                if self.remove {
                    self.switch(c, 240.0, icons::TRASH, "Remove settings too", "Settings, favorites and log", self.data, Act::Data);
                } else {
                    c.text(&format!("Version {VERSION}. Made from OpenClip by m0r1s (MIT license)."), r(40.0, H - 100.0, W - 80.0, 18.0), 11.5, false, Al::C, DIM);
                }
            }
            Page::Options => {
                head("Where and how", "You can change this later, except the folder.");
                let q = r(40.0, 96.0, W - 80.0, 44.0);
                c.fill(q, 8.0, wa(0.04));
                c.icon_text(icons::FOLDER, r(q.x + 14.0, q.y, 20.0, q.h), 13.5, false, SUB);
                let path = self.plan.dir.display().to_string();
                // The end of a long path says more than its start.
                let (room, mut show, mut from) = (q.w - 44.0 - 100.0, path.clone(), 0);
                while c.g.text_width(&show, 13.0, false) > room && from < path.chars().count() {
                    from += 1;
                    show = format!("…{}", path.chars().skip(from).collect::<String>());
                }
                c.text(&show, r(q.x + 44.0, q.y - 0.5, room + 4.0, q.h), 13.0, false, Al::L, TEXT);
                self.button(c, r(q.right() - 86.0, q.y + 7.0, 78.0, 30.0), "Change", Act::Folder, false);
                self.switch(c, 146.0, icons::DEVICE_DESKTOP, "Desktop shortcut", "", self.plan.desktop, Act::Desktop);
                self.switch(c, 196.0, icons::POWER, "Start with Windows", "So it is ready when you play", self.plan.start, Act::Start);
                if self.old.is_some() {
                    self.switch(c, 246.0, icons::REFRESH, "Replace OpenClip", "Keeps its settings and clips", self.plan.old.is_some(), Act::Old);
                }
            }
            Page::Working => {
                head(if self.remove { "Removing Reika" } else { "Installing Reika" }, "This takes only a moment.");
                let b = r(40.0, H / 2.0 - 3.0, W - 80.0, 6.0);
                c.sunk(b, 3.0);
                // Nobody knows how long the old program needs to end, so the bar only says that something happens.
                let t = self.mo.number() as f32 * 0.02;
                let x = (0.5 - 0.5 * t.cos()) * (b.w - 120.0);
                c.fill(r(b.x + x, b.y, 120.0, b.h), 3.0, C(0xe6e6e6, 1.0));
                self.mo.busy = !self.mo.still;
            }
            Page::Done if self.remove => head("Reika is removed", "Your clips are still in their folder."),
            Page::Done => {
                head(if self.update { "Reika is updated" } else { "Reika is installed" }, "It runs next to the clock, also when its window is closed.");
                for (i, (icon, text)) in [
                    (icons::KEYBOARD, format!("{} saves the last seconds as a clip.", self.key)),
                    (icons::SPARKLES, "For Valorant: Settings, \"Auto clip\", choose Kill to Ace.".into()),
                    (icons::DEVICE_GAMEPAD_2, "In Valorant, use \"Windowed Fullscreen\" for auto clips.".into()),
                ].into_iter().enumerate() {
                    let y = 104.0 + i as f32 * 34.0;
                    c.icon_text(icon, r(42.0, y, 20.0, 30.0), 13.5, false, SUB);
                    c.text(&text, r(74.0, y - 0.5, W - 114.0, 30.0), 13.5, false, Al::L, TEXT);
                }
                self.switch(c, 240.0, icons::EXTERNAL_LINK, "Open Reika now", "", self.open, Act::Open);
            }
            Page::Failed => {
                head(if self.remove { "Reika could not be removed" } else { "Reika could not be installed" }, "");
                // DirectWrite breaks a long line in this box.
                c.text(&self.error, r(40.0, 90.0, W - 80.0, 80.0), 13.5, false, Al::L, RED);
            }
        }
    }

    /// True: close the window.
    unsafe fn act(&mut self, a: Act) -> bool {
        match a {
            Act::Next => match self.page {
                Page::Welcome if !self.remove && !self.update => self.page = Page::Options,
                Page::Welcome | Page::Options | Page::Failed => self.work(),
                Page::Working => {}
                Page::Done => {
                    if !self.remove && self.open {
                        let _ = std::process::Command::new(self.plan.dir.join("reika.exe")).arg("--open").current_dir(&self.plan.dir).spawn();
                    }
                    return true;
                }
            },
            Act::Back => self.page = if self.page == Page::Failed { Page::Options } else { Page::Welcome },
            Act::Folder => self.browse(),
            Act::Desktop => self.plan.desktop = !self.plan.desktop,
            Act::Start => self.plan.start = !self.plan.start,
            Act::Old => self.plan.old = if self.plan.old.is_some() { None } else { self.old.clone() },
            Act::Open => self.open = !self.open,
            Act::Data => self.data = !self.data,
        }
        false
    }

    /// The work is in a thread: the old program can need some time to end.
    fn work(&mut self) {
        (self.page, self.focus) = (Page::Working, None);
        let (plan, remove, data, result, hwnd) = (self.plan.clone(), self.remove, self.data, self.result.clone(), self.hwnd.0 as isize);
        std::thread::spawn(move || unsafe {
            let done = if remove {
                uninstall(&plan.dir, &plan.at, data, &|| close())
            } else {
                app::exe().and_then(|exe| install(&plan, &exe, &|| close()))
            };
            *result.lock().unwrap() = Some(done);
            let _ = PostMessageW(HWND(hwnd as *mut _), WM_DONE, WPARAM(0), LPARAM(0));
        });
    }

    fn finished(&mut self) {
        match self.result.lock().unwrap().take() {
            Some(Err(e)) => (self.page, self.error) = (Page::Failed, reason(&e)),
            _ => self.page = Page::Done,
        }
        self.key = Settings::load_from(&self.plan.dir.join("reika.ini")).hotkey_name();
    }

    unsafe fn browse(&mut self) {
        let Ok(dialog) = CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) else { return };
        let _ = dialog.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM);
        if dialog.Show(self.hwnd).is_err() {
            return; // cancelled
        }
        let Ok(p) = dialog.GetResult().and_then(|i| i.GetDisplayName(SIGDN_FILESYSPATH)) else { return };
        if let Ok(path) = p.to_string() {
            self.plan.dir = inside(Path::new(&path));
        }
        CoTaskMemFree(Some(p.0 as *const _));
    }

    /// Tab goes from thing to thing, Space and Enter use it.
    fn next_focus(&mut self, back: bool) {
        let n = self.hits.len();
        if n > 0 {
            let at = self.focus.and_then(|f| self.hits.iter().position(|h| h.1 == f));
            let i = match at {
                Some(i) => (i + if back { n - 1 } else { 1 }) % n,
                None => if back { n - 1 } else { 0 },
            };
            self.focus = Some(self.hits[i].1);
        }
    }
}

struct Win {
    g: Gfx,
    s: Setup,
    surf: Option<Surface>,
    scale: f32,
}

static mut WIN: *mut Win = std::ptr::null_mut();

impl Win {
    unsafe fn paint(&mut self) {
        let mut q = RECT::default();
        let _ = GetClientRect(self.s.hwnd, &mut q);
        if self.surf.is_none() {
            self.surf = Surface::for_window(&self.g, self.s.hwnd, q.right as u32, q.bottom as u32, self.scale * 96.0).ok();
        }
        let Some(f) = self.surf.take() else { return };
        f.rt.BeginDraw();
        self.s.draw(&f.canvas(&self.g));
        // After an error (another graphics card) the next picture makes a new surface.
        if f.rt.EndDraw(None, None).is_ok() {
            self.surf = Some(f);
        } else {
            let _ = InvalidateRect(self.s.hwnd, None, false);
        }
    }

    unsafe fn act(&mut self, a: Act) {
        if self.s.act(a) {
            let _ = DestroyWindow(self.s.hwnd);
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if WIN.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let w = &mut *WIN;
    let mouse = || ((lp.0 & 0xffff) as i16 as f32 / w.scale, (lp.0 >> 16 & 0xffff) as i16 as f32 / w.scale);
    match msg {
        WM_PAINT => {
            let _ = ValidateRect(hwnd, None);
            w.paint();
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEMOVE => {
            w.s.mouse = mouse();
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut t);
        }
        // WM_MOUSELEAVE
        0x02A3 => w.s.mouse = (-1.0, -1.0),
        WM_LBUTTONDOWN => {
            w.s.mouse = mouse();
            (w.s.down, w.s.focus) = (w.s.hit(), None);
            SetCapture(hwnd);
        }
        WM_LBUTTONUP => {
            w.s.mouse = mouse();
            let _ = ReleaseCapture();
            if let Some(a) = w.s.down.take().filter(|a| w.s.hit() == Some(*a)) {
                w.act(a);
            }
        }
        WM_KEYDOWN => match VIRTUAL_KEY(wp.0 as u16) {
            VK_TAB => w.s.next_focus(GetKeyState(VK_SHIFT.0 as i32) < 0),
            // Not a key that is still down from the page before.
            VK_RETURN if lp.0 >> 30 & 1 == 0 => w.act(w.s.focus.unwrap_or(Act::Next)),
            VK_SPACE => {
                if let Some(a) = w.s.focus {
                    w.act(a);
                }
            }
            VK_ESCAPE => drop(PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0))),
            _ => {}
        },
        WM_DONE => w.s.finished(),
        // Not in the middle of the work.
        WM_CLOSE if w.s.page == Page::Working => return LRESULT(0),
        WM_DPICHANGED => {
            let q = &*(lp.0 as *const RECT);
            w.scale = (wp.0 & 0xffff) as f32 / 96.0;
            w.surf = None;
            w.s.logo = logo(&w.g, w.scale);
            let _ = SetWindowPos(hwnd, None, q.left, q.top, q.right - q.left, q.bottom - q.top, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    let _ = InvalidateRect(hwnd, None, false);
    LRESULT(0)
}

unsafe fn logo(g: &Gfx, scale: f32) -> Option<(Vec<u8>, usize)> {
    let icon = app::load_icon(app::Mark::App, (80.0 * scale).round() as i32);
    let px = g.icon_pixels(icon).ok();
    let _ = DestroyIcon(icon);
    px
}

/// `reika.exe --uninstall`: go on in a copy, because Windows does not delete a program that runs.
pub fn leave() {
    let go = || -> std::io::Result<()> {
        let exe = app::exe()?;
        let copy = std::env::temp_dir().join(format!("{HELPER}{}.exe", std::process::id()));
        std::fs::write(&copy, std::fs::read(&exe)?)?;
        std::process::Command::new(copy).arg("--uninstall-from").arg(exe.with_file_name("")).current_dir(std::env::temp_dir()).spawn()?;
        Ok(())
    };
    if let Err(e) = go() {
        let text = wide(&format!("Reika could not be removed. {}", reason(&e)));
        unsafe { MessageBoxW(None, PCWSTR(text.as_ptr()), w!("Reika"), MB_ICONERROR) };
    }
}

/// Show the steps. `from` = remove the program in this folder. `to` = install into this folder, for a test.
pub fn run(from: Option<&Path>, to: Option<&Path>) {
    // Copies of earlier times. The one that runs now stays.
    for f in std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
        if f.file_name().to_string_lossy().starts_with(HELPER) {
            let _ = std::fs::remove_file(f.path());
        }
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        // A second one shows the first.
        if let Ok(h) = FindWindowW(CLASS, None) {
            let _ = SetForegroundWindow(h);
            return;
        }
        let at = Places::real();
        let here = at.installed();
        let update = from.is_none() && to.is_none() && here.is_some();
        let old = if from.is_none() && !update { app::old_program() } else { None };
        let dir = from.or(to).map(PathBuf::from).or(here).unwrap_or_else(|| {
            known(&FOLDERID_UserProgramFiles).or_else(|| known(&FOLDERID_LocalAppData)).unwrap_or_else(|| "C:\\".into()).join(NAME)
        });
        // An update keeps what the user chose.
        let desktop = !update || at.link(&at.desktop).map_or(false, |l| l.exists());
        let start = !update || read(RUN, NAME).is_some();
        let Ok(g) = Gfx::new() else { return };
        let mut s = Setup::new(Plan { dir, at, desktop, start, old: old.clone() }, from.is_some(), update, old, !crate::ui::animations());

        let instance: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let scale = GetDpiForSystem() as f32 / 96.0;
        let class = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance, lpszClassName: CLASS, hIcon: app::load_icon(app::Mark::App, (32.0 * scale) as i32), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&class);
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let title = if from.is_some() { w!("Remove Reika") } else { w!("Reika Setup") };
        let Ok(hwnd) = CreateWindowExW(WS_EX_APPWINDOW, CLASS, title, style, CW_USEDEFAULT, CW_USEDEFAULT, 100, 100, None, None, instance, None) else { return };
        let scale = GetDpiForWindow(hwnd) as f32 / 96.0;
        let on = BOOL(1);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &on as *const _ as *const _, 4);
        // Windows 11 can make the title bar as black as the window.
        let black = COLORREF(0);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, &black as *const _ as *const _, 4);
        let mut q = RECT { left: 0, top: 0, right: (W * scale).round() as i32, bottom: (H * scale).round() as i32 };
        let _ = AdjustWindowRectExForDpi(&mut q, style, false, WS_EX_APPWINDOW, (scale * 96.0) as u32);
        let mut m = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut m);
        let (a, w, h) = (m.rcWork, q.right - q.left, q.bottom - q.top);
        let _ = SetWindowPos(hwnd, None, (a.left + a.right - w) / 2, (a.top + a.bottom - h) / 2, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        s.hwnd = hwnd;
        s.logo = logo(&g, scale);
        WIN = Box::into_raw(Box::new(Win { g, s, surf: None, scale }));
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let mut msg = MSG::default();
        loop {
            if (*WIN).s.mo.busy {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        return;
                    }
                    DispatchMessageW(&msg);
                }
                (*WIN).paint();
                crate::ui::next_frame();
            } else {
                if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    return;
                }
                DispatchMessageW(&msg);
            }
        }
    }
}

/// Development: draw all pages to PNG files, without a window.
pub fn shots(out: &Path) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _ = std::fs::create_dir_all(out);
        let g = Gfx::new().expect("gfx");
        let plan = Plan { dir: "C:\\Users\\Somebody\\AppData\\Local\\Programs\\Reika".into(), at: Places { name: NAME.into(), desktop: None, menu: None }, desktop: true, start: true, old: Some("C:\\old".into()) };
        for (name, page, remove, update) in [
            ("setup-1", Page::Welcome, false, false),
            ("setup-2", Page::Options, false, false),
            ("setup-3", Page::Working, false, false),
            ("setup-4", Page::Done, false, false),
            ("setup-failed", Page::Failed, false, false),
            ("setup-update", Page::Welcome, false, true),
            ("remove-1", Page::Welcome, true, false),
            ("remove-2", Page::Done, true, false),
        ] {
            let mut s = Setup::new(plan.clone(), remove, update, plan.old.clone(), true);
            (s.page, s.logo, s.key, s.error) = (page, logo(&g, 1.5), "F8".into(), reason(&ErrorKind::PermissionDenied.into()));
            let (bmp, f) = g.offscreen((W * 1.5) as u32, (H * 1.5) as u32, 1.5).expect("offscreen");
            f.rt.BeginDraw();
            s.draw(&f.canvas(&g));
            f.rt.EndDraw(None, None).expect("draw");
            g.save_png(&bmp, &out.join(format!("{name}.png"))).expect("png");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        for (n, yes) in [("ReikaSetup.exe", true), ("Reika_Setup (1).exe", true), ("reika.exe", false), ("reika-uninstall-12.exe", false)] {
            // The folder does not count.
            assert_eq!(is_setup(&Path::new("C:\\setup").join(n)), yes, "{n}");
        }
        assert_eq!(inside(Path::new("D:\\Games")), Path::new("D:\\Games\\Reika"));
        assert_eq!(inside(Path::new("D:\\reika")), Path::new("D:\\reika"));
        assert_eq!(inside(Path::new("D:\\")), Path::new("D:\\Reika"));
    }

    struct Scratch(PathBuf, Places);

    impl Scratch {
        fn new(n: &str) -> Scratch {
            let d = std::env::temp_dir().join(format!("reika-setup-{n}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            for f in ["desk", "menu"] {
                std::fs::create_dir_all(d.join(f)).unwrap();
            }
            let at = Places { name: format!("Reika test {n} {}", std::process::id()), desktop: Some(d.join("desk")), menu: Some(d.join("menu")) };
            Scratch(d, at)
        }
        fn links(&self) -> (bool, bool) {
            (self.1.link(&self.1.desktop).unwrap().exists(), self.1.link(&self.1.menu).unwrap().exists())
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            unsafe {
                forget(RUN, &self.1.name);
                let k = wide(&self.1.apps());
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()));
            }
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Install, update and remove, with own names in the registry and own folders for the shortcuts.
    #[test]
    fn comes_and_goes() {
        unsafe {
            let t = Scratch::new("all");
            let (from, dir) = (t.0.join("ReikaSetup.exe"), t.0.join("a place ü").join(NAME));
            std::fs::write(&from, "MZ one").unwrap();
            // The mark of a download must not come along.
            std::fs::write(format!("{}:Zone.Identifier", from.display()), "[ZoneTransfer]\r\nZoneId=3").unwrap();
            let mut p = Plan { dir: dir.clone(), at: t.1.clone(), desktop: true, start: true, old: None };
            let closed = std::cell::Cell::new(0);
            let close = || closed.set(closed.get() + 1);
            install(&p, &from, &close).unwrap();
            let exe = dir.join("reika.exe");
            assert_eq!(std::fs::read_to_string(&exe).unwrap(), "MZ one");
            assert!(std::fs::read(format!("{}:Zone.Identifier", exe.display())).is_err());
            assert!(std::fs::read_to_string(dir.join("licenses.txt")).unwrap().contains("Copyright (c) 2026 m0r1s"));
            assert_eq!((t.links(), closed.get()), ((true, true), 1));
            assert_eq!(read(RUN, &p.at.name), Some(format!("\"{}\"", exe.display())));
            assert_eq!(read(&p.at.apps(), "UninstallString"), Some(format!("\"{}\" --uninstall", exe.display())));
            assert_eq!(p.at.installed().as_deref(), Some(&*dir));
            // An update changes the version in the list, but not for a copy in another folder.
            for (file, version) in [(t.0.join("reika.exe"), "0.0.1"), (exe.clone(), VERSION)] {
                put_text(&p.at.apps(), "DisplayVersion", "0.0.1").unwrap();
                note_version(&p.at, &file);
                assert_eq!(read(&p.at.apps(), "DisplayVersion").as_deref(), Some(version));
            }
            // What the shortcut starts.
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            let lnk = wide(&t.1.link(&t.1.desktop).unwrap().display().to_string());
            l.cast::<IPersistFile>().unwrap().Load(PCWSTR(lnk.as_ptr()), STGM_READ).unwrap();
            let (mut a, mut b) = ([0u16; 300], [0u16; 300]);
            l.GetPath(&mut a, std::ptr::null_mut(), 0).unwrap();
            l.GetArguments(&mut b).unwrap();
            let text = |v: &[u16]| String::from_utf16_lossy(&v[..v.iter().position(|c| *c == 0).unwrap()]);
            assert!(text(&a).ends_with("a place ü\\Reika\\reika.exe") && text(&b) == "--open", "{} {}", text(&a), text(&b));

            // A newer one: the settings stay, and the user does not want the two things any more.
            std::fs::write(dir.join("reika.ini"), "fps=30").unwrap();
            std::fs::write(&from, "MZ two").unwrap();
            (p.desktop, p.start) = (false, false);
            install(&p, &from, &close).unwrap();
            assert_eq!((std::fs::read_to_string(&exe).unwrap().as_str(), std::fs::read_to_string(dir.join("reika.ini")).unwrap().as_str()), ("MZ two", "fps=30"));
            assert_eq!((t.links(), read(RUN, &p.at.name)), ((false, true), None));

            // Without the settings the folder stays. With them, a file of the user still keeps it.
            uninstall(&dir, &p.at, false, &close).unwrap();
            assert!(!exe.exists() && dir.join("reika.ini").exists() && p.at.installed().is_none() && t.links() == (false, false));
            assert_eq!(read(&p.at.apps(), "DisplayName"), None);
            std::fs::create_dir(dir.join("autoclip-pictures")).unwrap();
            std::fs::write(dir.join("autoclip-pictures").join("000.bmp"), "x").unwrap();
            std::fs::write(dir.join("my clip.mp4"), "x").unwrap();
            uninstall(&dir, &p.at, true, &close).unwrap();
            let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
            assert_eq!(left, ["my clip.mp4"]);
            std::fs::remove_file(dir.join("my clip.mp4")).unwrap();
            uninstall(&dir, &p.at, true, &close).unwrap();
            assert!(!dir.exists());
        }
    }

    /// The settings of OpenClip come from another folder. An error with the folder leaves the running program alone.
    #[test]
    fn takes_over() {
        unsafe {
            let t = Scratch::new("old");
            let (from, dir, old) = (t.0.join("ReikaSetup.exe"), t.0.join(NAME), t.0.join("old"));
            std::fs::create_dir(&old).unwrap();
            std::fs::write(&from, "MZ").unwrap();
            std::fs::write(old.join("openclip.ini"), "fps=120").unwrap();
            let p = Plan { dir: dir.clone(), at: t.1.clone(), desktop: false, start: false, old: Some(old.join("openclip.exe")) };
            install(&p, &from, &|| {}).unwrap();
            assert_eq!(std::fs::read_to_string(dir.join("reika.ini")).unwrap(), "fps=120");
            assert!(old.join("openclip.ini").exists());
            // A file is in the place of the folder.
            let bad = Plan { dir: from.join(NAME), ..p };
            assert!(install(&bad, &from, &|| panic!("closed for nothing")).is_err());
        }
    }

    /// The steps with the mouse and with the keyboard, without a window.
    #[test]
    fn steps() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let g = Gfx::new().unwrap();
            let t = Scratch::new("steps");
            let plan = Plan { dir: t.0.join(NAME), at: t.1.clone(), desktop: true, start: true, old: None };
            let mut s = Setup::new(plan, false, false, None, true);
            let draw = |s: &mut Setup| {
                g.picture(W, H, 1.0, |c| s.draw(c)).unwrap();
                s.hits.iter().map(|h| h.1).collect::<Vec<_>>()
            };
            assert_eq!(draw(&mut s), [Act::Next]);
            s.act(Act::Next);
            assert_eq!(draw(&mut s), [Act::Folder, Act::Desktop, Act::Start, Act::Next, Act::Back]);
            let b = s.hits[1].0;
            s.mouse = (b.x + 9.0, b.y + 9.0);
            assert_eq!(s.hit(), Some(Act::Desktop));
            s.act(Act::Desktop);
            assert!(!s.plan.desktop && s.plan.start);
            for want in [Act::Folder, Act::Desktop] {
                s.next_focus(false);
                assert_eq!(s.focus, Some(want));
            }
            s.act(Act::Back);
            assert_eq!(s.page, Page::Welcome);
            // Nothing to click while it works.
            s.page = Page::Working;
            assert_eq!(draw(&mut s), []);
            *s.result.lock().unwrap() = Some(Err(ErrorKind::PermissionDenied.into()));
            s.finished();
            assert_eq!((s.page, draw(&mut s)), (Page::Failed, vec![Act::Next, Act::Back]));
            *s.result.lock().unwrap() = Some(Ok(()));
            s.finished();
            assert_eq!((s.page, s.key.as_str()), (Page::Done, "F8"));
            s.act(Act::Open);
            assert!(s.act(Act::Next));
        }
    }
}
