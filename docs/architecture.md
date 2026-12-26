# mormiPlayer architecture

mormiPlayer carries on MPC-HC (Media Player Classic - Home Cinema) on Linux, macOS and Windows:
the same window, menus, shortcuts and behaviour, on a playback engine that runs everywhere.

## The decision: Rust + libmpv, not Go + Wails, and not a port of MPC-HC's code

Three bases were weighed.

| | Port MPC-HC's own code | Go + Wails (mormiView, mormiCommander) | **Rust + libmpv (mormiAmp's stack)** |
|---|---|---|---|
| Runs on macOS / Linux | No: MFC windows, DirectShow playback, EVR/madVR/D3D renderers, VSFilter/XySubFilter subtitles and LAV filters wired through COM are all Windows-only; a port means rewriting nearly all of it | Yes | Yes |
| Draws video natively | Yes (Windows only) | No: the UI is a webview; libmpv's frames would need a second native window or an overlay kept in step with the webview, or a slow copy into the page | Yes: libmpv's render API draws into our own OpenGL context |
| Codecs / containers | LAV Filters (FFmpeg) | via libmpv in a side window | FFmpeg through libmpv: H.264, HEVC, MPEG-1/2/4 (DivX/Xvid), H.263, VP8/9, AV1, ProRes…; MKV, MP4, MOV, AVI, WebM, TS, OGG, FLV… |
| Subtitles | VSFilter / libass option | via libmpv | libass (ASS/SSA styling), SRT, VobSub, PGS, WebVTT |
| House fit | — | mormiView, mormiCommander | mormiAmp (Rust, winit, rfd, the same updater) |

So mormiPlayer is **Rust + libmpv**. MPC-HC is used as the specification and the GPL source we
credit: its menu tree (`src/mpc-hc/mpc-hc.rc`), its default shortcut table
(`src/mpc-hc/AppSettings.cpp`) and its behaviour (Stop rewinds and pauses, keep-open at the end,
subtitle folders `.;.\subtitles;.\subs`, 500 ms subtitle delay step…) are rebuilt feature by
feature, and `docs/mpc-hc-parity.md` tracks what is done.

## Pieces

```
src/main.rs     window options, hands off to a running player or starts eframe (glow)
src/cmdline.rs  the command line: files and MPC-HC's switches (/add, /close, /start…)
src/instance.rs one player for every file: a loopback port + token for later starts, and
                macOS Finder's open-documents Apple Event; one queue the UI drains
src/ui.rs       the MPC-HC window: menu bar, video area, seek bar, toolbar, status bar,
                shortcuts, drag and drop, OSD, dialogs, smoke test
src/video.rs    the video area: mpv renders into an offscreen FBO, blitted into the window
src/mpv.rs      a small libmpv binding, loaded at run time with libloading
src/updater.rs  Help → Check for Updates (ported from mormiAmp/mormiCommander)
src/paths.rs    the config folder, portable when mormiPlayer-settings/ sits next to the player
src/menus.rs    File … Help, written once against a small Menu trait, drawn by egui
src/macmenu.rs  macOS: the same menus in the system menu bar (muda), kept in step with the player
src/dialogs.rs  dialogs (Open, Go To, Options, messages) in windows of their own (egui viewports)
src/keys.rs     the commands, their default keys and the user's own (Options → Keys)
src/playlist.rs the playlist panel: tabs (mpv holds the playing one, the rest in playlists.json),
                Explorer tabs, search, sort, randomize/restore, clipboard, drag to reorder
src/history.rs  File → History: history.json, each file's saved position, the window
src/preview.rs  the seek bar's preview picture: a hidden second mpv in a thread, small screenshots
src/settings.rs settings.json: Recent Files and every setting, declared once by a macro
src/options.rs  View → Options: the pages, OK / Cancel / Apply on a copy of the settings
src/folder.rs   previous/next media file in the folder, natural sort order
```

What is kept between runs: window size/position (eframe `persist_window`), settings.json, history.json, playlists.json and
playback positions (mpv watch-later files in `positions/`, only the start time is stored; a file
played to the end is forgotten; written on close, quit, pause, every 30 s and on a stop signal). All of it lives in the config folder: `~/Library/Application
Support/mormiPlayer` on macOS, `%APPDATA%\mormiPlayer` on Windows, `~/.config/mormiPlayer` on Linux.

### UI: egui through eframe

The window is egui (immediate mode) on eframe's glow (OpenGL) backend, which brings winit
(windows, input, full screen, drag and drop, HiDPI) and glutin (the GL context) on all three
systems. The menu bar is drawn by egui on every system, so it looks and behaves the same
everywhere, as MPC-HC's own menu bar does; native menus (macOS global menu bar) are an open item.

### Video: libmpv's render API

`mpv_render_context_create` is given eframe's `get_proc_address`, so mpv draws with the same GL
context as the UI (`vo=libmpv`). Each frame, inside an egui paint callback (GL context current,
correct layer order), `video.rs`:

1. resizes an offscreen texture + framebuffer to the video area's size in pixels,
2. lets mpv render the current frame into it (`flip_y` because GL rows run bottom-up;
   mpv letterboxes to the aspect ratio itself),
3. blits it into the video area of the window framebuffer.

Menus, the OSD and dialogs that egui draws afterwards land on top of the video. mpv's wakeup and
render-update callbacks run on mpv's threads; they only poke a small thread that calls
`request_repaint`, because egui's context lock may be held by the UI thread while it waits on mpv.

Hardware decoding is `hwdec=auto-safe` (VideoToolbox on macOS, D3D11VA/NVDEC on Windows,
VAAPI/VDPAU on Linux), copying back where needed.

### libmpv is loaded, not linked

`mpv.rs` opens libmpv with `libloading` from, in order: `MORMIPLAYER_LIBMPV`,
`../Frameworks/` (inside the .app), `lib/` and the executable's folder, then a system copy
(Homebrew, distro) for development builds. So:

* the binary builds on every system without libmpv headers or import libraries,
* the packages carry libmpv and FFmpeg next to the binary, and the user installs nothing,
* a missing or broken libmpv is a clear error message instead of a loader crash.

## Bundled libraries

| System | Package | Where libmpv / FFmpeg come from | Script |
|---|---|---|---|
| macOS (arm64) | `mormiPlayer.app` in a zip | Homebrew's `mpv` on the build machine; libmpv and its whole non-system dependency tree (FFmpeg, libass, libplacebo, HarfBuzz, …) copied into `Contents/Frameworks`, install names rewritten to `@loader_path`, ad-hoc signed | `packaging/macos/make-app.sh` |
| Windows (x64) | `mormiPlayer\` folder in a zip | `libmpv-2.dll` from shinchiro's mpv-winbuild-cmake (FFmpeg and libass built in) next to `mormiplayer.exe` | `packaging/windows/fetch-libmpv.ps1` |
| Linux (x64) | `mormiPlayer/` folder in a tar.gz | the distro's libmpv (Ubuntu 24.04) plus its libraries in `lib/` with `RPATH=$ORIGIN`; system-matched libraries (glibc, GL, X11/Wayland, audio servers, fontconfig) are left out, as AppImage does | `packaging/linux/bundle.sh` |

`make-app.sh` fails if any bundled library still points outside the bundle. On macOS the smoke
test was run with `DYLD_PRINT_LIBRARIES=1`: nothing was loaded from Homebrew.

## Version and updates

The version lives only in `Cargo.toml` (`CARGO_PKG_VERSION` in the code, read by the packaging
scripts and checked against the tag by CI). Bump the 3rd number for small changes, the 2nd for
bigger ones.

Help → Check for Updates works as in mormiAmp/mormiCommander: it asks the GitHub API for the
newest `v*` release of `mormitech/mormiPlayer` (only GitHub hosts are fetched, redirects checked
hop by hop), downloads this platform's package, verifies it against the release's
`SHA256SUMS.txt`, and a detached helper swaps the app once mormiPlayer exits (the .app on macOS,
the whole `mormiPlayer` folder on Windows and Linux, because libmpv comes with it). The app never
goes online by itself.

## File types and system integration

`packaging/formats.tsv` is the one list of file types the packages register for; a test checks
the player opens each. `make-app.sh` turns it into the Info.plist document types, `bundle.sh`
into the .desktop `MimeType=` (with `install.sh` adding the entry for the user), and
`packaging/windows/make-installer.ps1` into the Inno Setup registry entries (Open with,
Default apps, "Add to mormiPlayer playlist"). No package makes itself the default player.
The icon is `packaging/icon/mormiplayer-icon.svg`; `make-icons.sh` renders the .icns, .ico and
PNGs, which are kept in git; `build.rs` puts the .ico into the .exe.

## CI

`.github/workflows/build.yml` builds, tests and packages on macos-15 (arm64), windows-latest and
ubuntu-24.04 (on Windows also the installer), runs the playback smoke test where a GL context
exists (macOS; Linux under Xvfb + Mesa; Windows with Mesa's llvmpipe opengl32.dll put into a
copy of the package; informational, since CI has no real GPU), the codec matrix on Linux, and
on a `v*` tag makes a draft GitHub release with the Windows and Linux packages and
`SHA256SUMS.txt`. The macOS package is built on a Mac, not on GitHub's macOS runners (they can
queue for a long time): `scripts/release-mac.sh vX.Y.Z`, run at the tagged commit, builds the
.app, plays the test clip with it, adds the zip and its checksum to the draft and publishes it.

## Testing

* `cargo test`: version compare, update hosts, time format, macOS menu keys, command-line
  switches, the single-instance request, file URLs, registered formats, the icon.
* `scripts/smoke-test.sh BINARY`: makes a test clip with ffmpeg (H.264, two audio tracks, an
  embedded and an external subtitle), plays it with `--smoke-test 3 --screenshot`, and prints a
  JSON report (loaded libmpv, codec, hwdec, frames drawn, tracks, centre pixel).
* `scripts/codec-matrix.sh BINARY`: encodes and plays one clip per codec/container.
