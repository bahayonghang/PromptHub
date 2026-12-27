# Window Close Action and System Tray

## Scenario: Persist close-to-tray and keep one hide/quit path

### 1. Scope / Trigger

Use this contract when changing window close behavior, system-tray residency,
single-instance restore, or the Settings `closeAction` field. The flow crosses
Settings JSON, `CommandRuntimeState`, Tauri window/tray glue, Runtime Bridge
`window.*` commands, and `systemStore`.

### 2. Signatures

```text
window.close() -> ()
window.hide() -> ()
window.quit() -> ()
window.setCloseAction({ action: CloseAction }) -> ()
settings.get() -> Settings          # includes closeAction?: "ask"|"minimize"|"exit"|null
settings.update({ closeAction? }) -> Settings
```

`CloseAction` on the wire is `ask` | `minimize` | `exit`. Absent `closeAction`
means `ask`.

Events:

```text
window:close-requested -> {}
window:visibility-changed -> { visible: boolean }
app:capability-degraded -> { feature: "tray", ... }
```

The Tauri tray is created in `lib.rs` setup (`TrayIconBuilder` id `main`). It is not a
frontend invoke. Both shells claim the shared root before opening a window.
Tauri routes both the cross-shell activation signal and the native single-instance
plugin callback to the same show helper as tray Show. NSH targets the visible
content window, not the invisible app host.

### 3. Contracts

- `window.setCloseAction` writes Settings JSON and the runtime mutex in one
  command. `settings.update` that patches `closeAction` also updates the mutex.
- After `run_startup`, seed the mutex from stored Settings so OS chrome close
  works before the UI hydrates.
- `window.close` and native `CloseRequested` share `apply_close`:
  - `ask` → prevent close, emit `window:close-requested`
  - `minimize` → prevent close, then the Hide path
  - `exit` → `app.exit(0)` (do not `WebviewWindow::close()`)
- Hide path (`hide_or_minimize` / `window.hide`): if the tray icon exists,
  `hide()`; otherwise OS `minimize()` so the window stays on the taskbar/dock.
- `window.quit` and tray Exit call `app.exit(0)` and ignore CloseAction.
  `window.quit` must work even when the backend is not ready.
- Ask-dialog Exit uses `window.quit`, never `window.close` (that would re-emit
  `window:close-requested`). Ask-dialog Minimize to tray uses `window.hide`,
  not `window.toggleVisibility`.
- Tray menu labels follow `settings.language` (seven locales; unknown → `en`)
  and rebuild when language is updated.
- Frontend seeds the Settings → System three-way control from
  `settings.closeAction` via `setCloseActionLocal`. Do not duplicate the
  control on General.

### Opt-in Windows native host

- The wire commands above describe Tauri. The native host reads the same
  settings before applying a queued close. An explicit quit takes precedence
  over a queued close or launch-minimized preference.
- Native OS close and System → Close window share the policy. With no tray,
  minimize instead of hiding. If the tray is lost while hidden, restore the
  content window. Changing the language updates both tray actions.
- Tray Exit and explicit Quit bypass the policy, not the editor guard. Keep
  editing and failed saves cancel exit. Wait for submitted changes and queued
  settings or maintenance work, close admission, then drain the owner before
  terminating. A timeout leaves the app running in its prior admission mode.
- Launch at startup and Start minimized are stored preferences, not proof
  of Windows registration. Only System changes the login entry. Local and
  global shortcuts are session-only; a hidden app ignores local bindings.

### 4. Validation & Error Matrix

| Condition | Result |
|-----------|--------|
| `closeAction` is `ask` / `minimize` / `exit` (any case, trimmed) | Accepted |
| `closeAction` any other string (e.g. `quit`) | `VALIDATION`; previous value unchanged |
| Tray setup fails or `probe_capabilities().tray` is false | Emit `app:capability-degraded` for tray; keep running; Hide uses OS minimize |
| `window.*` while `desktopWindowControls` is false | Frontend `CAPABILITY_UNAVAILABLE` (existing gate) |

### 5. Good / Base / Bad Cases

- **Good**: Stored `minimize`; restart; custom or OS close hides to tray; tray Show restores; tray Exit quits.
- **Base**: No `closeAction` field; runtime is `ask`; close shows the three-button dialog.
- **Bad**: Ask-dialog Exit calls `window.close` → dialog reopens. Ask-dialog hide calls `toggleVisibility` when tray failed → window vanishes with no restore path.

### 6. Tests Required

- Settings: persist `minimize`; default `None`; reject `quit` with `VALIDATION`.
- `parse_close_action` and `tray_menu_labels` (seven locales + unknown → en).
- Frontend: `confirmClose` → `window.quit` not `window.close`; `hideToTray` → `window.hide`; CloseDialog three actions; i18n keys in all seven bundles; `setCloseActionLocal` seed.
- Property round-trip includes optional `closeAction`.

Live tray / OS chrome / second-instance restore are not covered by unit tests;
verify Tauri with `npm run tauri dev` and GPUI with `just dev` and the
[native workbench checks](../../../migration/native/README.md#native-workbench-checks-23-26-27-32-33-39-40-41).

### 7. Wrong vs Correct

#### Wrong

```ts
confirmClose: async () => {
  set({ closeDialogOpen: false });
  await get().close(); // window.close while CloseAction is still "ask"
};
hideToTray: async () => {
  await api.toggleVisibility(); // always hide(), skips tray-failed OS minimize
};
```

#### Correct

```ts
confirmClose: async () => {
  set({ closeDialogOpen: false });
  await api.quitWindow(); // window.quit → app.exit(0)
};
hideToTray: async () => {
  set({ closeDialogOpen: false });
  await api.hideWindow(); // window.hide → hide_or_minimize
};
```

Terminate in Rust must `app.exit(0)`, not `WebviewWindow::close()`, so
`CloseRequested` + `prevent_close` cannot block quit.
