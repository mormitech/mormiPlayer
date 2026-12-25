# mormiPlayer: initial brief

Build the base of **mormiPlayer**, an open-source video player for Linux, macOS and Windows that carries on MPC-HC. Push it to a new **public** GitHub repo, `mormitech/mormiPlayer`. This folder already has `git init -b main`. It has no commits and no remote yet.

1. **Study MPC-HC.** Clone https://github.com/clsid2/mpc-hc into a scratch folder, not into this repo. Look at:
   - the main window: menu bar, seek bar, toolbar (play/pause/stop/frame step/volume) and status bar
   - the menus (File / View / Play / Navigate / Favorites / Help) and the keyboard shortcuts
   - subtitles: internal and external tracks, auto-loading external files, encoding, delay and styles
   - switching audio tracks

   Write `docs/mpc-hc-parity.md`, a checklist that maps each of these to a mormiPlayer feature and gives its status.
2. **Stack.** It should match the house projects: Go + Wails (`~/Code/mormiview`, `~/Code/mormiCommander`) or Rust (`~/Code/mormiAmp/rust`). The recommendation is **Rust + libmpv**, using libmpv's render API in a native window. It brings:
   - all major codecs through FFmpeg: H.264/HEVC, DivX/Xvid, MPEG-1/2, H.263, VP8/9 and AV1
   - all major containers: MKV, AVI, MP4, MOV, WebM, TS, OGG and FLV
   - libass subtitles
   - audio and subtitle track selection, seek, pause, frame step and fullscreen

   A Wails webview can't render video natively. Make the final call yourself and write the reasoning in `docs/architecture.md`.
3. **Bundled libraries.** Users must never have to install anything. libmpv and FFmpeg ship inside the `.app` on macOS, next to the `.exe` on Windows, and in an AppImage or a bundled lib folder on Linux. Add the scripts and CI steps that fetch or build them.
4. **License.** MPC-HC is GPL-3.0. If we reuse its look or resources, mormiPlayer is GPL-3.0-or-later, with credit to MPC-HC in the README.
5. **Version check and update.** Work the same way as mormiCommander (`~/Code/mormiCommander/feature_update*.go`) and mormiView. Help → Check for Updates downloads a newer GitHub release, verifies it and installs it. A weekly reminder also checks. Releases come from `mormitech/mormiPlayer`.
6. **Base app:**
   - open a file from the command line, from File → Open, or by drag-and-drop, and play it
   - an MPC-HC-like UI skeleton: seek bar, play/pause, stop, volume, fullscreen (double-click or Alt+Enter), an audio track menu, a subtitle track menu, and loading an external subtitle file
   - the version kept in one place, starting at `0.1.0`
   - a README, LICENSE and .gitignore
   - GitHub Actions that build on all 3 OSes and package a release on tags
7. Build it on macOS and smoke-test it with a short clip made with ffmpeg. Then commit, run `gh repo create mormitech/mormiPlayer --public --source . --push`, and report the repo URL and anything that doesn't work yet.

Done means a public repo with a skeleton that builds, plus the parity checklist and the architecture doc. Playback must work on macOS at least, and everything else still open goes into the checklist.

House rules: bump the version on every change (3rd number for small changes, 2nd for bigger ones). After each change, rebuild and restart the app, and only zip or package when asked. On macOS, if the native link fails with the CLT SDK, export SDKROOT and CC from Xcode.
