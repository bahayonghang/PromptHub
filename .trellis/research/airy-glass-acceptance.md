# Airy Glass release acceptance

Tested revision `e8e585bb214fbfa7317e2814aa22a13200d50c9b` in headless Microsoft Edge 158 on Windows with
`npm run dev` and fixture responses at the Tauri IPC boundary. Each light and
dark run at 1440×900 and 800×720 started with fresh browser storage.

| Check | Observed result |
| --- | --- |
| Views | Captured 24 frames across the prompt list, grid, detail dialog, command palette, Dashboard and Settings. All 1,396 visible text samples passed their applicable 4.5:1 or 3:1 threshold. |
| Prompt library | The pinned “Interview synthesis” title fit on two lines at 1440px and one at 800px. Both the card and its palette result showed the localized usage label. The selected favorite star measured at least 4.06:1 on the grid and 4.37:1 on list rows. All five toolbar controls measured 32px at both widths. |
| Keyboard | The active control or its field wrapper showed a 2px focus ring at all 984 stops. The palette trapped focus and closing detail restored it. The active option remained visible for all 80 arrow-key moves with focus in the search box. |
| Palette | On a stationary grid, toggling the underlying labels and icons changed zero pixels in the results area. The placeholder measured at least 5.03:1 in light mode and 6.62:1 in dark mode. The active option’s 3px marker measured 4.97:1 against its row in light mode and 6.81:1 in dark mode. |
| Controls | Grid and appearance cards, a favorite control, a matrix cell and a command option scaled to 0.98 on pointer press and stayed stationary with reduced motion. Hover, disabled saving, errors and retry were exercised. Each legacy family restored its saved Peach accent and edge-to-edge shell. |
| Materials | Two sibling sheets had 16px side, bottom and inter-sheet gaps at minimum width. Ordinary content had no blur. The palette blurred over a scrolling library and stayed clear over a static one. Eight toasts shared six blur slots. Reduced transparency, increased contrast and forced colors each gave 0.96 surfaces and disabled blur. Forced colors kept the browser's 2px system outline. |
| Stacked dialogs | A simulated window-close request focused Keep running, including over an open prompt editor. Tab and Shift+Tab stayed in the top dialog. All five application shortcuts kept focus there. Escape returned focus to the previous control. The detail menu used 16px corners and blurred its scrolling metadata pane. |
| Theme and editors | The sidebar label updated when the OS changed appearance. One click then persisted the opposite mode. Selected library tags used Sky blue for their dot and text. The four inline folder and tag editors had a 1px control edge and 12px corners. |
| Design Atlas | `slop_check.mjs src --scope app` scanned 119 files with zero failures, reflex findings, waivers or warnings. The generated Sky colors and contrast tables matched the installed catalog. |
| Independent reviews | The visual reviewer inspected all 24 core frames and ten supplemental dialog and menu frames and returned **ship**. Separate Standards and Spec reviewers verified their findings were resolved against the full change from `4cb804f`. |
| Repository CI | All eight `just ci` recipes passed with no warnings. Harness tests passed 24/24, Vitest passed 550/550 across 69 files, and the Dashboard date suite passed 26/26 in each of three time zones. Rust passed 586 tests. Its credentialed live-provider smoke test is ignored by default. |

This browser run covers renderer behavior. It used fixture IPC in place of
native window operations, OS font enumeration and live services.
