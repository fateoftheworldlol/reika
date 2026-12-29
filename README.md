<h1 align="center">
  <img src="docs/readme/logo.webp" width="84" alt=""><br>
  Reika
</h1>

<p align="center">
  A small replay clipper for Windows. It records in the background,<br>
  and when you press <kbd>F8</kbd> it saves the last 30 seconds as a video.
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-e8e8e8?labelColor=1c1c1e" alt="License: MIT"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-e8e8e8?labelColor=1c1c1e" alt="Windows 10 and 11">
  <img src="https://img.shields.io/badge/made%20with-Rust-e8e8e8?labelColor=1c1c1e" alt="Made with Rust">
  <img src="https://img.shields.io/badge/status-early-e8e8e8?labelColor=1c1c1e" alt="Status: early">
</p>

<p align="center">
  A fork of <a href="https://github.com/m0r1s/openclip">OpenClip</a> by m0r1s, with automatic clips for Valorant and a setup.
</p>

<p align="center">
  <picture>
    <source srcset="docs/readme/demo.avif" type="image/avif">
    <img src="docs/readme/demo.webp" width="960" alt="A Rocket League clip is opened, cut down to the goal and saved as a new clip">
  </picture>
</p>

The whole program is one file of 1.5 MB, and the setup is the same file. There is no account, and no clip gets uploaded unless you click "Create Link". The last few seconds of your screen sit in memory until you press the key, and none of it is written to the disk before that, unless you choose the disk in the settings.

## Getting started

> [!NOTE]
> Reika is early, and automatic clips for Valorant even more. The numbers and the pictures below are from OpenClip.

1. Load `ReikaSetup.exe` from the [newest release](https://github.com/fateoftheworldlol/reika/releases/latest), start it and follow the steps. If Windows warns you, [this is why](#questions). It needs no administrator.
2. Reika opens, and an icon shows up next to the clock.
3. For automatic clips in Valorant, open the settings and choose the events under "Auto clip (Valorant)".
4. Press <kbd>F8</kbd>. The clip lands in `Reika` in your Videos folder.

You need 64-bit Windows 10 or 11 and a graphics card that can encode H.264.

## What it does

### Library

All your clips on one page, with search, favorites, sorting and a filter per game. MP4, MKV and MOV clips from other programs open too: choose their folder in the settings, and nothing gets moved. If you delete the wrong one, you can undo it.

<img src="docs/readme/library.webp" alt="The library with clips from Rocket League, Minecraft, Counter-Strike 2, Rainbow Six Siege and the desktop">

### Editor

Drag the two ends to the part you want and save it as a new clip, or overwrite the old one. The video is copied, not re-encoded, so a cut looks like the original. Only the first moment is encoded again, so nothing from before the start stays in the file. If that is not possible, the window tells you.

A clip can also lose parts in the middle: "Split" (<kbd>S</kbd>) cuts it at the marker, and "Remove" (<kbd>Delete</kbd>) takes out the piece at the marker or puts it back. <kbd>Ctrl</kbd>+<kbd>Z</kbd> goes one step back. Playback jumps over the gaps, and "Save" makes one clip from the rest.

<img src="docs/readme/editor.webp" alt="The editor, with a Rocket League goal cut to four seconds">

If your friend was too loud, turn them down afterwards. Reika can record the game, the voice chat and your microphone as separate tracks. The voice chat gets its own track only while "Sound device" is "Same as Windows".

<p align="center"><img src="docs/readme/sounds.webp" width="348" alt="Sliders for game, voice and microphone"></p>

"Copy for Discord" makes a copy that fits under your upload limit and puts it on the clipboard.

### Recording

For more than a clip, press <kbd>Ctrl</kbd> + <kbd>F8</kbd> or click "Record", and do the same to stop. The replay goes on, so you can still save clips in the middle. The recording goes straight to the disk. If the PC crashes or loses power, Reika saves the recording at the next start. Only the last seconds can be missing.

### Player

<img src="docs/readme/viewer.webp" alt="A Minecraft clip in the player">

### Popup and tray menu

You get a short sound and this popup when a clip is saved. You can turn both off, and you can choose the corner for the popup.

<p align="center"><img src="docs/readme/popup.webp" width="312" alt="Popup: Clip saved"></p>

While you play, Reika is only an icon in the tray. If the recording ever stops, it starts again by itself and tells you.

<p align="center"><img src="docs/readme/tray.webp" width="304" alt="The tray menu"></p>

### Settings

You can set up to four keys, each with its own clip length. "Custom" takes any length from 5 seconds to 10 minutes: move the slider or type it, for example `45` or `1:30`. The middle button and the side buttons of a mouse work too.

With more than one screen, click the one you want to record, or leave it on "Automatic". Then Reika records the screen with your game, also while you look at a chat on another one for a short time. Without a game it follows the window you work in.

If your clips fill the disk, set a "Storage limit". After each new clip, the oldest ones go to the recycle bin until the rest fits. Favorites and everything from the last 24 hours always stay. Files in the recycle bin still need space until you empty it.

<img src="docs/readme/settings.webp" alt="The settings page">

## How light is it?

| | |
|---|---|
| Program | 1.5 MB |
| RAM on a still screen, with an almost empty buffer | 3 MB |
| Replay in memory (30 seconds, 1080p60, default quality) | 46 MB at most |
| CPU with full-screen motion and sound at 1080p60 | 2.3 % of one core |

I measured this on Windows 10 with an RTX 4060 Ti and a 1920 x 1080 screen. Longer clips and higher quality need more memory. If that is too much, put the replay on the disk in the settings: then about 6 MB of those 46 stay in memory.

It gets there by leaving the picture on the graphics card until it is encoded, and by encoding nothing while the screen doesn't change. The window is a separate process, so closing it frees its memory.

## Keys

| Key | What it does |
|---|---|
| <kbd>F8</kbd> | Save a clip (you can change this key) |
| <kbd>Ctrl</kbd> + <kbd>F8</kbd> | Start and stop a recording (you can change this key) |
| <kbd>Ctrl</kbd> + <kbd>1</kbd> / <kbd>2</kbd> / <kbd>3</kbd> | Library, editor, settings |
| <kbd>Ctrl</kbd> + <kbd>F</kbd> | Search |
| <kbd>Space</kbd> | Play and pause |
| <kbd>←</kbd> <kbd>→</kbd> | Jump 5 seconds in the player, 1 second in the editor |
| <kbd>↑</kbd> <kbd>↓</kbd> | Next or previous clip in the player, loudness in the editor |
| <kbd>E</kbd> | Open the clip in the editor |
| <kbd>F</kbd> | Full screen |
| <kbd>Ctrl</kbd> + <kbd>S</kbd> | Save the cut |
| <kbd>Ctrl</kbd> + click | Select clips |
| <kbd>Del</kbd> | Delete (it asks first) |
| <kbd>Ctrl</kbd> + <kbd>Z</kbd> | Undo the delete |

## Questions

<details>
<summary>Windows says "Windows protected your PC". Is that normal?</summary><br>

Yes. "Unknown publisher" means I haven't paid for a certificate, and many small programs show the same message.

Only continue if you got the file from somebody you trust or built it yourself. Then click "More info" and "Run anyway".
</details>

<details>
<summary>Why does my antivirus ask about the microphone?</summary><br>

Reika records the sound of your PC, and some antivirus programs report that as microphone use. The microphone itself is off until you turn it on in the settings.
</details>

<details>
<summary>What does it keep, and where?</summary><br>

The last seconds of the recorded screen and the desktop sound, in memory. They are gone when you pause or quit. If you choose "On the disk" for the replay, the video goes to a temporary file that Windows deletes when Reika ends. A saved clip shows everything that was on the screen, including private messages.
</details>

<details>
<summary>What is in the log?</summary><br>

Reika writes what it does and what goes wrong to `reika-log.txt`, next to the program. For example: a clip was saved, a sound device went away, the recorder stopped and why. At the top are the things that explain a fault: Windows version, processor, RAM, graphics card and driver, screens and settings.

The names of your games and sound devices are in it. The names of your clips, your folders and your Windows user name are not. The file stays on your PC and never gets larger than about 1 MB. You can turn it off in the settings with "Log", and "Open folder" next to it shows the file.
</details>

<details>
<summary>What does the Discord status show?</summary><br>

It is off until you turn it on in the settings. Then your Discord profile shows the game that you play, with "Clipping with Reika" below it. To find the picture of a game, Reika loads the public list of games from Discord, once for each new game. The name of your game is not sent with that question.
</details>

<details>
<summary>Reika does not find my game</summary><br>

Start the game, open the settings and click "Add a missing game" in the box "Games". Choose the game there, or choose its file. You can change the name too. New clips then get this name.

Reika knows the games of Steam, Epic and other stores, and a list of about 9000 game programs. The list comes from Discord, once per week together with the question for a new version. Your games are not sent. With "Look for updates" off, Reika does not load the list.
</details>

<details>
<summary>How do I get a new version?</summary><br>

Start the newer `ReikaSetup.exe`. It finds the program, closes it for a moment and puts the new one in its place. Your settings and clips stay. Reika does not look for new versions by itself.
</details>

<details>
<summary>Why is a clip up to 2 seconds longer than I set?</summary><br>

A video can only start at a complete picture, and there is one every 2 seconds. Reika gives you a little more so you never get less. You can cut it to the exact length in the editor.
</details>

<details>
<summary>How do I remove it?</summary><br>

Open "Installed apps" in the settings of Windows and uninstall Reika. Your clips stay. Your settings stay too, unless you turn on "Remove settings too".
</details>

## Building it yourself

You only need this if you want to change the code. Install [Rust](https://rustup.rs) with the MSVC tools, then:

```powershell
cargo build --release   # the program
.\make-setup.ps1        # the setup, target\ReikaSetup.exe
```

The program is `target\release\reika.exe`. With "setup" in its file name, the same file is the installer.

## License

[MIT](LICENSE). Reika is made from [OpenClip](https://github.com/m0r1s/openclip) by m0r1s. The font is Funnel Display ([license](docs/funnel-display-license.txt)) and the icons are Tabler Icons ([license](docs/tabler-license.txt)).

<sub>The clips in the pictures are recordings of m0r1s. The games belong to their owners, and Reika has no connection with them.</sub>
