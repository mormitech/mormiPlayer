# Roadmap and critical path

Every open ticket has a priority label and a milestone. This page says in which order to
work through them and why. Done tickets are in `docs/mpc-hc-parity.md`.

| Priority | Milestone | Goal |
|---|---|---|
| **P0: release blocker** | 0.5 First release | runs on all three systems, opens from the file manager, ships signed and updates itself |
| **P1: everyday use** | 0.6–0.9 Everyday player | the Options dialog, then what people use every day |
| **P2: power users** | 1.x Power-user parity | the rest of MPC-HC / MPC-BE |
| **P3: later** | Later | discs, capture, tuners, web interface, Stereo 3D |

#89 (DirectShow / Windows-renderer-only features) is not planned and has no milestone.

**Progress:** v0.5.0 is released, with the Homebrew cask and the Scoop manifest (#90). Done:
#84 (Windows runs, checked in CI with software OpenGL), #34, #19, #69, #86, #83, #88, #90; #35
partly (the packages register the types, the in-app Formats page waits for #41). Left: #74 (the
updater's install step, tried by updating 0.5.0 to the next release) and #82 (needs an Apple
Developer ID). 0.6.0 brought the MPC-BE look and network buffering; 0.7.0 the Options dialog (#41) with #57, #60, #49, #71, #73, #106 and the Formats page (#35). Next: #70 keys.

## Critical path

The longest chain of tickets where each one waits on the one before:

```mermaid
flowchart LR
  W[#84 Windows run] --> O[#34 open-with<br/>+ #19 single instance<br/>+ #35 associations]
  I[#86 icon] --> R
  O --> R[#74 first release<br/>+ updater end to end]
  R --> S[#82 sign + notarize]
  S --> T[#90 Homebrew / Scoop]
  R --> OP[#41 Options dialog]
  OP --> K[#70 keys · #71 mouse · #57 playback · #60 subtitles · #106 portable · #73 advanced]
  K --> PL[#8 / #94 / #93 playlist · #92 history]
  PL --> V1[1.0]
```

1. **#84 Run the Windows build.** Every Windows ticket depends on it, and nobody has run it.
   CI builds and packages it but has never started it. Test first so problems show up early.
2. **#34 Open from Finder / Explorer / the file manager**, together with **#19 single
   instance** and **#35 file associations**. A player you can't double-click a file into isn't
   ready for a release. On macOS this needs the `application:openURLs:` Apple Event in eframe/winit.
   On Windows and Linux it needs the command line plus an IPC handoff to the running player.
   **#69 command-line switches** comes with it.
3. **#86 App icon.** Can be done any time before the release.
4. **#74 First release.** Tag `v0.5.0`, let CI publish it, then test Help → Check for Updates
   end to end against a second tag. This is the first time the updater meets a real release.
5. **#82 Signing and notarization.** Without it, macOS warns on first open, and the Homebrew
   cask (#90) would need a quarantine workaround. It needs the Apple Developer ID secrets in CI.
   **#83 Windows installer** and **#88 Theora test** can run alongside it.
6. **#90 Homebrew tap and Scoop bucket**, as for mormiView. This needs a published release.
7. **#41 Options dialog.** This is the main dependency after the release. About 15 tickets
   are settings that need somewhere to live: #70 keys, #71 mouse, #57 playback, #60
   subtitles, #59 subtitle style, #42 full screen, #49 jump distances, the rate step in #51,
   the volume step in #53, #106 portable mode, #73 advanced/reset, #2 logo, #15 OSD, #13 theme.
   Build the dialog's frame first (pages, OK/Cancel/Apply, saved in `settings.json`), then add
   one page per ticket.
8. **Playlist and history** (#8, #94, #93, #92, #20, #78). These are the features people
   notice most after playback itself. #93 (tabs) builds on #94 (sorting, search, docking),
   which builds on #8.

## Recommended order inside each phase

**P0 (0.5):** #84 → #34 + #19 + #35 + #69 → #86 → #74 → #82, #83, #88 in parallel → #90.

**P1 (0.6–0.9):**
- 0.6: #41 Options (frame) → #70 keys, #57, #60, #49, #106, #73, #71.
- 0.7: #8 → #94 → #93; #20 → #92; #78; #12 seek preview.
- 0.8: #6 / #7 info and statistics panels, #32 Properties tabs, #99 and #102 leftovers, #15, #36.
- 0.9: #91 rest (bundle yt-dlp, fps/HDR/language), #31 download subtitles, #30 save
  subtitles, #79 media keys / Now Playing, #87 native macOS menu bar, #13 theme, #2 logo,
  #59 subtitle style, #42 full-screen options.

**P2 (1.x):** video (#37, #38, #45, #46, #47, #44, #104), audio (#97, #54, #55, #53, #51),
panels (#9, #10, #4, #3, #100), window (#103, #43, #17, #18), files (#29, #27, #68, #77, #75),
platforms (#81 Intel Mac, #85 AppImage), #56 After Playback actions, #76 translations.
Most of these are thin wrappers over mpv options and filters. Once #41 exists they can be
done in any order.

**P3 (later):** #25 / #66 DVD and Blu-ray, #11 capture, #67 tuner, #72 web interface,
#98 Stereo 3D.

## Risks

- **Windows has never been run (#84).** This is the biggest unknown. Test it before release work starts.
- **Open-with on macOS (#34)** may need a small patch or a winit hook, because eframe doesn't expose
  `openURLs` directly. Plan time for it.
- **Notarization (#82)** needs an Apple Developer account and CI secrets. Only the user can provide them.
- **Linux glibc ≥ 2.39.** The tar.gz only runs on recent distributions until #85 (AppImage on an older base).
