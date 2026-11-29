# Airy Glass release acceptance

Tested renderer revision `01a69f9189a2d7af11911994e95ab14d2b4f4add` in headless Microsoft Edge on Windows with
`npm run dev` and fixture responses at the Tauri IPC boundary. Each light and
dark run at 1440×900 and 800×720 started with fresh browser storage.

| Check | Observed result |
| --- | --- |
| Views | Captured 24 frames across the prompt list, grid, detail dialog, command palette, Dashboard and Settings. All 1,396 visible text samples passed their applicable 4.5:1 or 3:1 threshold. |
| Prompt grid | The pinned “Interview synthesis” title fit on two lines at 1440px and one at 800px. Both the card and its palette result showed the localized usage label. Only keyboard shortcuts used keycap markup. |
| Keyboard | The active control or its field wrapper showed a 2px focus ring at all 984 stops. The palette trapped focus and closing detail restored it. The active option remained visible for all 80 arrow-key moves with focus in the search box. |
| Palette | On a stationary grid, toggling the underlying labels and icons changed zero pixels in the results area. The placeholder measured at least 5.03:1 in light mode and 6.62:1 in dark mode. |
| Controls | Grid and appearance cards, a favorite control, a matrix cell and a command option scaled to 0.98 on pointer press and stayed stationary with reduced motion. Hover, disabled saving, errors and retry were exercised. Each legacy family restored its saved Peach accent and edge-to-edge shell. |
| Materials | Two sibling sheets had 16px side, bottom and inter-sheet gaps at minimum width. Ordinary content had no blur. The palette blurred over a scrolling library and stayed clear over a static one. Eight toasts shared six blur slots. Reduced transparency, increased contrast and forced colors each gave 0.96 surfaces and disabled blur. Forced colors kept the browser's 2px system outline. |
| Design Atlas | `slop_check.mjs src --scope app` scanned 118 files with zero failures, reflex findings, waivers or warnings. The generated Sky colors and contrast tables matched the installed catalog. |
| Independent visual review | The reviewer inspected all 24 final frames against the 11-question desktop checklist and returned **ship**, with no material findings. |
| Repository CI | All eight `just ci` recipes passed with no warnings. Harness tests passed 24/24, Vitest passed 538/538 across 68 files, and the Dashboard date suite passed 26/26 in each of three time zones. Rust passed 586 tests. Its credentialed live-provider smoke test is ignored by default. |

This browser run covers renderer behavior. It used fixture IPC in place of
native window operations, OS font enumeration and live services.
