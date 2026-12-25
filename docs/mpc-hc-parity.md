# MPC-HC parity checklist

How far mormiPlayer is from MPC-HC (clsid2/mpc-hc). Source for each MPC-HC item: the main
menu in `src/mpc-hc/mpc-hc.rc` (`IDR_MAINFRAME`) and the default shortcuts in
`src/mpc-hc/AppSettings.cpp` (`default_wmcmds`). Shortcuts are MPC-HC's; on macOS, Ctrl is ⌘
and Alt is ⌥.

Status: ✅ done · 🟡 partial · ⬜ not yet · ➖ not planned (Windows/DirectShow only)

"Verified" means checked on macOS 27 (arm64) with `--smoke-test` and the codec matrix in version
0.1.0. Other items build and are wired, but were not exercised by hand.

## Main window

| MPC-HC | mormiPlayer | Status |
|---|---|---|
| Menu bar | egui menu bar, same menus in the same order | ✅ |
| Video area, letterboxed, black | libmpv render API into the window (verified) | ✅ |
| Logo / message when nothing is open | text prompt | 🟡 (no logo art yet) |
| Seek bar: click and drag to seek, time tooltip | keyframe seek while dragging, exact on release | ✅ |
| Toolbar: Play, Pause, Stop, Prev, Rewind, Forward, Next, Frame Step | drawn shapes | 🟡 (MPC-HC's toolbar images not used yet) |
| Toolbar volume slider + mute button | ✅ | ✅ |
| Status bar: state, rate, time / duration | ✅ | ✅ |
| Info / Statistics panels | — | ⬜ |
| Playlist panel (Ctrl+7) | mpv playlist exists (dropping several files appends) but no panel | ⬜ |
| Capture / Navigation / Subresync panels | — | ⬜ |
| OSD messages (volume, rate, track, delay) | top left of the video | ✅ |
| Window title "file - player" | ✅ | ✅ |
| Click on video = play/pause, double-click = full screen | ✅ | ✅ |
| Mouse wheel = volume | ✅ | ✅ |
| Right-click context menu (same tree as the menu bar) | — | ⬜ |
| View presets Minimal / Compact / Normal (1/2/3) | — | ⬜ |
| Dark theme | egui's dark visuals | 🟡 (MPC-HC's light theme not offered) |
| Remember window size/position and last file position | — | ⬜ |

## File

| MPC-HC | Shortcut | mormiPlayer | Status |
|---|---|---|---|
| Quick Open / Open File/URL… | Ctrl+Q / Ctrl+O | native file dialog (rfd), Ctrl+O | 🟡 (no URL entry, no Quick Open) |
| Open from the command line | — | `mormiplayer FILE` (verified) | ✅ |
| Drag and drop onto the window | — | video opens; dropped subtitle files are added | ✅ |
| Open with / double-click in Finder (macOS) | — | Info.plist declares video types, but the Apple open-file event is not handled | ⬜ |
| Open DVD/BD…, Open Device…, Open Directory…, Open Disc | | menu item disabled for DVD/BD | ⬜ |
| Recent Files | | disabled item | ⬜ |
| Close | Ctrl+C | ✅ | ✅ |
| Save a Copy… / Save Thumbnails… | | — | ⬜ |
| Save Image… | Alt+I | menu: saves a video screenshot to the Desktop | 🟡 (no shortcut, no file dialog) |
| Subtitles → Load Subtitles… | Ctrl+L | ✅ | ✅ |
| Subtitles → Save / Download Subtitles… | Ctrl+S / D | — | ⬜ |
| Properties | Shift+F10 | file, format, codecs, hwdec, tracks | 🟡 (dialog, no tabs/MediaInfo) |
| Open File Location | Ctrl+Shift+F10 | — | ⬜ |
| Exit | Alt+X | ✅ | ✅ |

## View

| MPC-HC | Shortcut | mormiPlayer | Status |
|---|---|---|---|
| Caption & Menu | Ctrl+0 | — | ⬜ |
| Seek Bar / Controls / Status | Ctrl+1 / Ctrl+2 / Ctrl+5 | checkboxes + shortcuts | ✅ |
| Full Screen | Alt+Enter, F11, double-click | ✅ (bars come back near the edges) | ✅ |
| Zoom 50% / 100% / 200% | Alt+1 / Alt+2 / Alt+3 | resizes the window to the video | ✅ |
| Zoom 25%, Auto Fit | Alt+\` / Alt+4 | — | ⬜ |
| Renderer settings (EVR/madVR, VSync, color management) | | mpv defaults | ➖ (mpv's own options later) |
| Video Frame → Aspect Ratio presets | | Default, 4:3, 5:4, 16:9, 2.35:1, 1.85:1 | ✅ |
| Video Frame → Half/Normal/Double/Stretch/Touch from inside/outside | | — | ⬜ |
| Pan & Scan (move, size, rotate, flip, mirror) | numpad | Rotate Clockwise + Reset only | 🟡 |
| On Top: Always | Ctrl+A | ✅ | ✅ |
| On Top: While Playing (Video) | | — | ⬜ |
| Options… | O | — | ⬜ |

## Play

| MPC-HC | Shortcut | mormiPlayer | Status |
|---|---|---|---|
| Play/Pause | Space | ✅ (verified playing) | ✅ |
| Stop (rewind and pause) | . | ✅ | ✅ |
| Frame Step / Frame Step Back | Ctrl+Right / Ctrl+Left | mpv frame-step / frame-back-step | ✅ |
| Seek ±5 s | Right / Left | exact seek | ✅ |
| Keyframe seek | Shift+Right / Shift+Left | ✅ | ✅ |
| Large jumps | Ctrl+wheel | — | ⬜ |
| Jump to start | Home | ✅ | ✅ |
| Repeat → File | | ✅ (`loop-file`) | ✅ |
| Repeat → Playlist / Forever | | — | ⬜ |
| A-B repeat (Mark A / Mark B) | [ / ] | `[` toggles mpv's A-B loop points | 🟡 |
| Playback Rate presets, Decrease / Increase / Reset | Ctrl+Down / Ctrl+Up / Ctrl+R | 0.25×–4× | ✅ |
| Filters, Shaders, Color controls | | — | ⬜ (mpv `vf`/glsl-shaders/`brightness` later) |
| Audio Track menu | | radio list from mpv's track-list (verified 2 tracks) | ✅ |
| Next / previous audio track | A / Shift+A | ✅ | ✅ |
| Subtitle Track menu (with Off) | | ✅ | ✅ |
| Next / previous subtitle, on/off | S / Shift+S, W | ✅ | ✅ |
| Secondary Subtitle Track | | — | ⬜ (mpv `secondary-sid`) |
| Video Track menu | | ✅ | ✅ |
| Volume Up / Down / Mute | Up / Down / Ctrl+M | ✅ | ✅ |
| Volume boost, normalize | | — | ⬜ |
| Audio delay | + / − | ±10 ms | ✅ |
| After Playback: Do nothing, Exit | | ✅ | ✅ |
| After Playback: Play next file in folder, shut down, sleep, lock… | | — | ⬜ |

## Subtitles

| MPC-HC | mormiPlayer | Status |
|---|---|---|
| Internal tracks (MKV/MP4 embedded SRT, ASS, PGS, VobSub) | listed and selectable; libass renders ASS styles (verified embedded SRT) | ✅ |
| External file via Load Subtitles / drag and drop | `sub-add` | ✅ |
| Auto-load external files next to the video and in `subtitles`, `subs` | `sub-auto=fuzzy`, `sub-file-paths` (verified `clip.hu.srt` auto-loaded) | ✅ |
| Encoding detection / default code page | `sub-codepage=auto` (verified UTF-8 Hungarian text) | 🟡 (no code page picker) |
| Subtitle delay F1 / F2, 500 ms step | ✅ | ✅ |
| Subtitle position / font size (Ctrl+Shift+± / Ctrl+±) | — | ⬜ |
| Default style / override all styles | "Override All Styles" toggle (`sub-ass-override=force`) | 🟡 (no style editor) |
| Language preference order for subtitles and audio | — | ⬜ (mpv `slang`/`alang`) |
| Prefer forced/default subtitles | mpv's default track choice | 🟡 |
| Subresync panel, Download Subtitles | — | ⬜ |

## Navigate

| MPC-HC | Shortcut | mormiPlayer | Status |
|---|---|---|---|
| Previous / Next (chapter) | PgUp / PgDn | ✅ | ✅ |
| Previous / Next file | Ctrl+PgUp / Ctrl+PgDn | — | ⬜ |
| Go To… | Ctrl+G | disabled item | ⬜ |
| DVD menus (Title, Root, Subtitle, Audio, Angle, Chapter) | Alt+T, Alt+R… | — | ⬜ |

## Favorites

| MPC-HC | mormiPlayer | Status |
|---|---|---|
| Add to Favorites (Shift+Q), Organize Favorites | disabled items | ⬜ |

## Help

| MPC-HC | mormiPlayer | Status |
|---|---|---|
| Home Page | opens the GitHub repo | ✅ |
| Check for Updates | download, SHA-256 verify, install (as mormiAmp/mormiCommander) | 🟡 (no release published yet, so not run end to end) |
| — | Remind Me to Check Weekly (as mormiView/mormiCommander) | ✅ |
| Command Line Switches | `--help` | 🟡 |
| About | version, libmpv version | ✅ |

## Formats (via FFmpeg in libmpv), verified on macOS with `scripts/codec-matrix.sh`

| Codec / container | Status |
|---|---|
| H.264 / MP4 | ✅ (VideoToolbox) |
| HEVC / MKV | ✅ |
| MPEG-4 ASP (DivX/Xvid) / AVI | ✅ |
| MPEG-2 / TS, MPEG-1 / MPG | ✅ |
| H.263 / 3GP | ✅ |
| VP8 / WebM, VP9 / WebM | ✅ |
| AV1 / MKV | ✅ |
| FLV1 / FLV | ✅ |
| ProRes / MOV | ✅ |
| Theora / OGG | 🟡 decoder is in FFmpeg; not tested (the local ffmpeg cannot encode a sample) |

## Packaging and platforms

| Item | Status |
|---|---|
| macOS arm64 .app with libmpv + FFmpeg bundled (no Homebrew loaded at run time, verified) | ✅ |
| macOS x86_64 / universal build | ⬜ |
| macOS signing + notarization | ⬜ (ad-hoc signed; Gatekeeper will warn) |
| Windows x64 zip with libmpv-2.dll next to the exe | 🟡 CI only, not run on a Windows machine yet |
| Windows installer (Inno Setup, as mormiAmp) | ⬜ |
| Linux x64 tar.gz with bundled `lib/` | 🟡 CI only, needs glibc ≥ 2.39 (Ubuntu 24.04 build) |
| Linux AppImage | ⬜ |
| App icon | ⬜ |
| MPC-HC resources (toolbar images, strings, translations) | ⬜ |
| Smoke test in CI | 🟡 informational (no GPU on runners) |
