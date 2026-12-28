# MPC-HC parity checklist

How far mormiPlayer is from MPC-HC (clsid2/mpc-hc). Sources for the MPC-HC side: the main menu
(`IDR_MAINFRAME`) and option pages (`IDD_PPAGE*`) in `src/mpc-hc/mpc-hc.rc`, the default
shortcuts in `src/mpc-hc/AppSettings.cpp` (`default_wmcmds`), and the panels and dialogs in
`src/mpc-hc/*Bar.h`, `*Dlg.h`. Every missing feature has a ticket, labelled
[`mpc-hc parity`](https://github.com/mormitech/mormiPlayer/issues?q=label%3A%22mpc-hc+parity%22).

MPC-BE (Aleksoid1978/MPC-BE), the newer and more modern fork, is the reference to compare against
first: where MPC-BE differs from MPC-HC, MPC-BE's behaviour and look win.

Shortcuts are MPC-HC's; on macOS Ctrl is ⌘ and Alt is ⌥.

Status: ✅ done · 🟡 partial · ⬜ not yet · ➖ not planned (DirectShow/Windows-renderer only, #89)

"Verified" means checked on macOS (arm64) with `--smoke-test` (playback, tracks, rendering) and
the codec matrix, and in CI on Linux (Xvfb + Mesa). The other ✅ items are built and wired to
mpv but were not exercised by hand.

## Main window

| MPC-HC | mormiPlayer | Status | Ticket |
|---|---|---|---|
| Menu bar | egui menu bar on Linux and Windows, the system menu bar on macOS (application menu with Settings ⌘, and Quit ⌘Q); same menus in the same order | ✅ | #87 |
| Right-click menu with the whole menu tree | Play/Pause, Full Screen, then File … Help | ✅ | #1 |
| Video area, letterboxed, black | libmpv render API (verified) | ✅ | |
| Logo when nothing is open | text prompt | 🟡 | #2 |
| Seek bar: click/drag, time tooltip | keyframe seek while dragging, exact on release | ✅ | |
| Seek bar preview thumbnail, chapter marks | a picture of the time under the pointer (local files; a hidden second mpv), chapter notches, the chapter name with the time; Options → Tweaks | ✅ | #12 |
| Toolbar: Play, Pause, Stop, Prev, Rewind, Forward, Next, Frame Step, volume, mute | drawn shapes | 🟡 | #3 (MPC-HC images) |
| Status bar: state, rate, time / duration | ✅ | ✅ | |
| Caption & Menu (Ctrl+0) | hides menu bar and title bar; dragging the video moves the window, with or without them | ✅ | #5 |
| View presets Minimal / Compact / Normal (1/2/3) | — | ⬜ | #4 |
| Information / Statistics panels (Ctrl+3 / Ctrl+4) | — | ⬜ | #6, #7 |
| Playlist panel (Ctrl+7) | side panel: double-click plays, drag to reorder, Add…, Clear, Save .m3u or .mpcpl, sort, context menu Play/Move Up/Move Down/Remove/Copy Path/Open Containing Folder; .m3u/.pls open as playlists (mpv), MPC-HC's .mpcpl too | ✅ | #8 |
| Subresync / Navigation / Capture panels | — | ⬜ | #9, #10, #11 |
| OSD messages | volume, rate, tracks, delays, A-B, file name (N), time (Ctrl+I), local time; text size and normal or fixed-width font (Options → Tweaks) | ✅ | #15 |
| Window title "file - player" | ✅ | ✅ | |
| Double-click and middle click = full screen | a single click does not pause (it only drags the window); set in Options → Mouse | ✅ (differs: MPC-BE pauses on a click) | |
| Wheel = volume, Ctrl+wheel = large jump | one step per notch; on macOS fingers up is louder, whatever natural scrolling is set to | ✅ | |
| Auto-hide pointer | while playing: after 5 s in full screen (the floating bottom bar hides with it), after 2 s in a window with View → Hide Pointer While Playing | ✅ | #16 |
| Remember window size and position | eframe `persist_window` | ✅ | #14 |
| Modern/light theme | egui dark visuals | 🟡 | #13 |
| Boss key (B) | pauses and minimizes | ✅ | #48 |
| Snap, title bar options, tray icon, cover art | — | ⬜ | #17, #18, #77 |
| Single instance ("Use the same player for each media file") | loopback port + token; `--new` opts out; on by default, Options → Player turns it off (#41) | ✅ | #19 |

## File

| MPC-HC | Shortcut | mormiPlayer | Status | Ticket |
|---|---|---|---|---|
| Quick Open File | Ctrl+Q | file dialog | ✅ | #23 |
| Open File/URL… | Ctrl+O | Open dialog: file or URL (prefilled from the clipboard), Browse…, dub audio file | ✅ | #22 |
| Command line `mormiplayer FILE` | | verified | ✅ | |
| Command line switches (/fullscreen, /start…) | | /open /play /add /new /close /fullscreen /minimized /randomize /start /startpos /sub /dub /dubdelay /mute /volume /fixedsize /help (`--name` everywhere, `/name` on Windows); Help → Command Line Switches. Not yet: /monitor, /viewpreset, /shutdown and the other end actions, /regvid… (accepted and ignored) | ✅ | #69 |
| Drag and drop | | video opens, extra files queue, subtitle files are added | ✅ | |
| Open with / double-click in Finder, Explorer, file managers | | macOS open-documents Apple Event; Windows installer registers Open with; Linux `install.sh` | ✅ | #34 |
| Open Directory | | the folder's media files, natural order, as the playlist | ✅ | #24 |
| Add the other files in the folder to the playlist on open | | Options → Playback (off at first); natural order, the opened file in its place | ✅ | #78 |
| Open DVD/BD, Open Disc, Open Device | | — | ⬜ | #25, #11 |
| Recent Files and history | | last 20, Clear Recent Files; File → History (below); Options → Player turns both off | ✅ | #20 |
| Remember position per file (resume) | | mpv watch-later files in the config folder, written on close, quit, pause and every 30 s; forgotten once played to the end | ✅ | #21 |
| Close | Ctrl+C | ✅ | ✅ | |
| Reopen; Move to Recycle Bin | Ctrl+E; Del (⌘⌫ on macOS) | Move to Trash asks first, then plays the next file | ✅ | #26 |
| Save a Copy… / Save Thumbnails… | | — | ⬜ | #27, #29 |
| Save Image… / Auto (F5) | Alt+I / F5 | save dialog (PNG/JPEG, named file_hh.mm.ss) / to the Desktop | ✅ | #28 |
| Load Subtitles… | Ctrl+L | ✅ | ✅ | |
| Save / Download Subtitles… | Ctrl+S / D | — | ⬜ | #30, #31 |
| Properties | Shift+F10 | file, format, codecs, hwdec, tracks | 🟡 (no tabs/MediaInfo) | #32 |
| Open File Location | Ctrl+Shift+F10 | Finder / Explorer / file manager | ✅ | #33 |
| Exit | Alt+X | ✅ | ✅ | |
| File associations (Options → Formats) | | registered by the packages from `packaging/formats.tsv` (Info.plist, .desktop, installer: Open with, Default apps, "Add to mormiPlayer playlist"); Options → Formats lists them, with Register for Me on Windows and install.sh buttons on Linux | ✅ | #35 |

## View

| MPC-HC | Shortcut | mormiPlayer | Status | Ticket |
|---|---|---|---|---|
| Seek Bar / Controls / Status / Playlist | Ctrl+1 / 2 / 5 / 7 | toggles, remembered | ✅ | |
| Full Screen | F, Alt+Enter, F11, double-click, middle click, also with nothing loaded | bars come back near the edges | ✅ | |
| Full screen options (monitor, launch in FS, exit at end, display mode) | | — | ⬜ | #42, #43 |
| Zoom 25% / 50% / 100% / 200% | Alt+\` / 1 / 2 / 3 | resizes the window to the video | ✅ | #36 |
| Auto Fit / Auto Fit larger only | Alt+4 / Alt+5 | fits 75% of the screen | ✅ | #36 |
| Zoom Window + / − | Alt++ / Alt+- | the window grows or shrinks by 10% of the video size | ✅ | #36 |
| Video Frame: Normal / Stretch / Touch from Inside / Outside | | `keepaspect`, `panscan` | 🟡 (no Half/Double/Zoom 1-2) | #37 |
| Aspect Ratio presets, Next Preset | | Default, 4:3, 5:4, 16:9, 2.35:1, 1.85:1 | ✅ | #39 |
| Pan & Scan | numpad | Rotate Clockwise + Reset | 🟡 | #38 |
| On Top: Default / Always / While Playing / While Playing Video | Ctrl+A | View → Always on Top, and the On Top submenu | ✅ | #40 |
| Renderer settings, color management, VSync, stats (Ctrl+J) | | mpv defaults | ⬜ | #44 |
| Options… | O | ⌘, on macOS too | ✅ | #41 |

## Play

| MPC-HC | Shortcut | mormiPlayer | Status | Ticket |
|---|---|---|---|---|
| Play/Pause | Space | verified | ✅ | |
| Stop (rewind and pause) | . | ✅ | ✅ | |
| Frame Step / Back | Ctrl+Right / Ctrl+Left | ✅ | ✅ | |
| Seek ±5 s, keyframe seek, jump to start | Left/Right, Shift+Left/Right, Home | ✅ | ✅ | |
| Configurable jump distances, small jumps | | — | ⬜ | #49 |
| Repeat Forever, File / Playlist | | `loop-file` / `loop-playlist` | ✅ | #50 |
| A-B Mark A / Mark B / Reset | [ / ] | ✅ | ✅ | #50 |
| Playback Rate presets, Decrease / Increase / Reset | Ctrl+Down / Up / R | 0.25×–4× | ✅ | |
| Rate fps presets, 6×/8× | | Play at 23.976 … 60 fps (from the source fps), 6× and 8× | 🟡 (no rate-step option) | #51 |
| Filters, Shaders, Color controls | | — | ⬜ | #47, #46, #45 |
| Audio Track menu, A / Shift+A | | verified (2 tracks) | ✅ | |
| Subtitle Track menu, S / Shift+S, W | | ✅ | ✅ | |
| Secondary Subtitle Track | | `secondary-sid` | ✅ | #52 |
| Video Track menu | | ✅ | ✅ | |
| Volume Up / Down / Mute | Up / Down / Ctrl+M | volume remembered | ✅ | |
| Volume step, balance, boost, normalize | | Normalize (dynaudnorm, remembered), Boost to 150% | 🟡 (no step/balance/regain) | #53 |
| Audio delay | + / − | ±10 ms | ✅ | |
| Audio switcher, audio device / exclusive mode | | — | ⬜ | #54, #55 |
| After Playback: Do Nothing / Play Next File in the Folder / Exit | | remembered | 🟡 (no monitor off, sleep, shut down…) | #56 |
| Playback options (auto-play, loop count, languages) | | — | ⬜ | #57 |

## Subtitles

| MPC-HC | mormiPlayer | Status | Ticket |
|---|---|---|---|
| Internal tracks (SRT, ASS, PGS, VobSub) | libass renders ASS styles (verified embedded SRT) | ✅ | |
| External file via Load / drag and drop | `sub-add` | ✅ | |
| Auto-load next to the video and in `subtitles`, `subs` | `sub-auto=fuzzy` (verified) | ✅ | |
| Encoding detection | `sub-codepage=auto` (verified UTF-8 Hungarian) | 🟡 (no code page picker) | #60 |
| Delay F1 / F2 (500 ms) | ✅ | ✅ | |
| Position Ctrl+Shift+± / size Ctrl+± | `sub-pos` / `sub-scale` | ✅ | #58 |
| Previous / next line Y / U, resync shift Alt+PgUp/PgDn | `sub-seek` / `sub-step` | ✅ | #61 |
| Override all styles | `sub-ass-override=force` | 🟡 | #59 (style editor) |
| Languages in order, prefer forced/default/external, autoload paths | mpv defaults | ⬜ | #60 |
| Subresync, Save, Download | — | ⬜ | #9, #30, #31 |
| Auto-copy subtitle lines to the clipboard | Subtitle Track → Copy Lines to Clipboard | ✅ | #62 |

## Navigate

| MPC-HC | Shortcut | mormiPlayer | Status | Ticket |
|---|---|---|---|---|
| Previous / Next | PgUp / PgDn | chapter, or playlist entry when there are no chapters | ✅ | |
| Previous / Next File | Ctrl+PgUp / Ctrl+PgDn | playlist, else the folder in natural order | ✅ | #63 |
| Go To… (time or frame) | Ctrl+G | dialog | ✅ | #64 |
| Chapters list | | Navigate → Chapters | ✅ | #65 |
| DVD menus, tuner scan | Alt+T, Alt+R… | — | ⬜ | #66, #67 |

## Favorites

| MPC-HC | mormiPlayer | Status | Ticket |
|---|---|---|---|
| Add (Shift+Q), Organize, play | disabled items | ⬜ | #68 |

## Options and Help

| MPC-HC | mormiPlayer | Status | Ticket |
|---|---|---|---|
| Options dialog and persistent settings | Player, Formats, Playback, Subtitles, Tweaks, Mouse, Advanced pages; OK / Cancel / Apply; settings.json; portable settings folder; export, import, reset | ✅ | #41, #57, #60, #49, #71, #73, #106 |
| Options → Keys | every command's keys, typed or recorded, clashes shown, Reset; the menus and the macOS menu bar show the user's keys | ✅ | #70 |
| Options → Mouse, Advanced | | ✅ | #71, #73 |
| Web interface | — | ⬜ | #72 |
| Home Page, About | ✅ | ✅ | |
| Check for Updates (download, SHA-256, install) | as mormiAmp/mormiCommander | ✅ (scripts/update-test.sh: a copy updates itself to the newest release; run on macOS, and in CI on Windows and Linux) | #74 |
| Remind Me to Check Weekly | removed in 0.8: the player goes online only when asked | — | |
| Command Line Switches | `--help` | 🟡 | #75 |
| Translations | — | ⬜ | #76 |

## Formats (FFmpeg in libmpv), verified on macOS with `scripts/codec-matrix.sh`

H.264/MP4 (VideoToolbox), HEVC/MKV, MPEG-4 ASP (DivX/Xvid)/AVI, MPEG-2/TS, MPEG-1/MPG,
H.263/3GP, VP8/WebM, VP9/WebM, AV1/MKV, FLV1/FLV, ProRes/MOV: ✅.
Theora/OGG: decoder present; CI's Linux codec matrix encodes and plays a Theora sample (#88).

## Packaging and platforms

| Item | Status | Ticket |
|---|---|---|
| macOS arm64 .app with libmpv + FFmpeg bundled (no Homebrew loaded, verified) | ✅ | |
| Linux x64 tar.gz with bundled `lib/` (smoke test passes in CI under Xvfb + Mesa) | ✅ (needs glibc ≥ 2.39) | #85 (AppImage) |
| Windows x64 zip with libmpv-2.dll, and an Inno Setup installer; CI plays the test clip on Windows with Mesa's software OpenGL (D3D11 hardware decoding not tried on a real GPU) | ✅ | #84, #83 |
| macOS Intel/universal | ⬜ | #81 (notarization #82 dropped for now) |
| App icon (window, .app, .exe, .desktop) | ✅ | #86 |
| Native macOS menu bar | ✅ | #87 |
| Media keys / Now Playing | ⬜ | #79 |
| Keep the display awake while a video plays (keepawake: IOKit, SetThreadExecutionState, D-Bus inhibit) | ✅ | #80 |
| DirectShow filters, EVR/madVR renderers, Logitech LCD… | ➖ | #89 |

## MPC-BE additions

MPC-BE (Aleksoid1978/MPC-BE) is the actively developed fork of MPC-HC. Its menus, commands
(`src/apps/mplayerc/resource.h`), option pages (`mplayerc.rc`) and changelog were compared
with MPC-HC's. These features exist only in MPC-BE and are labelled
[`mpc-be`](https://github.com/mormitech/mormiPlayer/issues?q=label%3Ampc-be). Its decoder work
(VVC/H.266, Dolby AC-4, Dolby Vision fixes) comes mostly from FFmpeg, so libmpv already has it.

| MPC-BE | Status | Ticket |
|---|---|---|
| YouTube / web video through yt-dlp (found on PATH, Homebrew, ~/.local/bin or next to the player), height limit in the Open dialog (verified: YouTube 1080p) | 🟡 (yt-dlp not bundled; no fps/HDR/language preferences) | #91 |
| History window: search, where each file was left, Enter plays, remove, copy paths, clear, at most N files (Options → Player) | ✅ | #92 |
| Multiple playlists in tabs, folder (Explorer) playlist | ✅ Main plus any number of playlists (+, rename, delete), ▶ marks the playing one; Explorer tabs list a folder; kept in playlists.json | #93 |
| Playlist sort (name, path, date, size, reverse), randomize/restore, remove missing, clipboard, search bar, dock left/right | ✅ (no trash from the list, no float) | #94 |
| Copy frame to clipboard (File menu), add to playlist from clipboard (Ctrl+V: paths, file:// and stream URLs) | ✅ | #95 |
| File → Load Audio…, auto-load same-name audio next to the video and in `fandub/`, `audio/` (verified) | ✅ | #96 |
| Sound processing: channel mixer, bass to LFE, center level, gain, filter presets | ⬜ | #97 |
| Stereo 3D modes and stereo subtitles | ⬜ | #98 |
| Remaining time (View menu or click the status-bar time), milliseconds, Show Zero Hours, local time OSD | ✅ | #99 |
| Full-screen flybar | ⬜ | #100 |
| Navigate → Jump: small 1 s / medium 5 s / large 20 s, next/previous keyframe (Shift+Right/Left), Jump to Beginning (Home) | ✅ (distances in Options → Tweaks, #49) | #101 |
| Subtitle Forced Only, Reload, auto-reload when the file changes, .lrc lyrics, Position Up/Down/Left/Right/Restore | ✅ (left/right moves the lines to an edge, mpv has no sideways step; Save Subtitle is #30) | #102 |
| Move to primary screen, toggle drag-by-video | ⬜ | #103 |
| HDR / Dolby Vision output, tone mapping | 🟡 (0.16.0: gpu-next renderer, so Dolby Vision profile 5 colours and HDR tone mapping are right on macOS and Windows; Linux uses the distro libmpv, still gpu; no HDR passthrough) | #104 |
| Next/previous video stream (Video Track menu) | ✅ | #105 |
| Portable settings | ⬜ | #106 |
| Dark theme options, extra After Playback actions, media controls, subtitle preferences | ⬜ | notes on #13, #56, #79, #60 |
