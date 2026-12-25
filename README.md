# mormiPlayer

An open-source video player for **Linux, macOS and Windows** that carries on
[MPC-HC](https://github.com/clsid2/mpc-hc) (Media Player Classic - Home Cinema): the same
window, menus and keyboard shortcuts, on [libmpv](https://mpv.io) and FFmpeg so it plays nearly
everything everywhere.

* Plays H.264, HEVC, MPEG-1/2/4 (DivX/Xvid), H.263, VP8/VP9, AV1, ProRes… in MKV, MP4, MOV, AVI,
  WebM, TS, OGG, FLV…, with hardware decoding where available
* Audio, video and subtitle track menus; external subtitles load automatically (next to the
  video, or in `subtitles/` or `subs/`), by File → Subtitles → Load, or by drag and drop; libass
  renders ASS/SSA styles
* MPC-HC shortcuts: Space, `.`, Left/Right, Ctrl+Left/Right frame step, Up/Down volume, Alt+Enter
  full screen, A/S tracks, F1/F2 subtitle delay… (⌘ for Ctrl and ⌥ for Alt on macOS)
* Nothing to install: libmpv and FFmpeg ship inside the app
* Help → Check for Updates downloads, verifies and installs new releases; an optional weekly
  reminder asks before it checks

Status: early (0.4). See [docs/mpc-hc-parity.md](docs/mpc-hc-parity.md) for what is done and
what is still open, [docs/roadmap.md](docs/roadmap.md) for the order the rest will be done in,
and [docs/architecture.md](docs/architecture.md) for how it is built.

## Download

Releases: <https://github.com/mormitech/mormiPlayer/releases>

* macOS (Apple silicon): `mormiPlayer-macos-arm64.zip`, unzip and move `mormiPlayer.app` to
  Applications. It is not notarized yet: the first time, right-click → Open.
* Windows: `mormiPlayer-windows-x64.zip`, unzip and run `mormiPlayer\mormiplayer.exe`.
* Linux: `mormiPlayer-linux-x64.tar.gz`, unpack and run `mormiPlayer/mormiplayer`.

## Build

Needs Rust (stable). The binary loads libmpv at run time, so it builds without it; to run it you
need libmpv somewhere it looks (see `src/mpv.rs`):

```bash
# macOS
brew install mpv
cargo run -- path/to/video.mkv
# package a self-contained .app (libmpv + FFmpeg inside)
cargo build --release && packaging/macos/make-app.sh
```

```bash
# Linux (Debian/Ubuntu)
sudo apt install libmpv-dev patchelf
cargo build --release && packaging/linux/bundle.sh
```

```powershell
# Windows
cargo build --release
pwsh packaging/windows/fetch-libmpv.ps1 -Dest target/release
```

Tests: `cargo test`, `scripts/smoke-test.sh BINARY` (plays a generated clip and prints a JSON
report) and `scripts/codec-matrix.sh BINARY`.

The version is kept in one place, `Cargo.toml`. Pushing a `vX.Y.Z` tag that matches it builds
the packages on all three systems and publishes a release with `SHA256SUMS.txt`, which the
in-app updater checks.

## Credits and license

mormiPlayer is GPL-3.0-or-later (see [LICENSE](LICENSE)).

It follows **MPC-HC** (© the MPC-HC developers, GPL-3.0; <https://github.com/clsid2/mpc-hc>,
originally Media Player Classic by Gabest): its menu structure, default keyboard shortcuts and
behaviour are taken from MPC-HC's sources. Thanks to everyone who built and keeps MPC-HC alive.

Playback by **mpv/libmpv** (<https://mpv.io>, GPL/LGPL), **FFmpeg** (<https://ffmpeg.org>) and
**libass**. The release packages bundle these libraries; their licenses and sources are
available from those projects. The UI uses [egui](https://github.com/emilk/egui).
