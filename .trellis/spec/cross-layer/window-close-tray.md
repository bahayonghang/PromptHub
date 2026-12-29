# Window Close Action and System Tray

## 1. Scope / Trigger

Use this contract for close policy, tray residency, activation, quit and
update restart. `native/src/window.rs` owns the visible content window.
The NSH application root is an invisible host, not a focus target.

## 2. Signatures

- `native/src/system/work.rs`: `set_close(&AppState, CloseAction)` calls
  `settings_update(&json!({"closeAction": action.as_str()}), state)` and
  returns `Result<Settings, AppError>`. The control belongs in General & System.
- `crates/core/src/services/window.rs`: `parse_close_action(&str)` validates
  the stored setting. `CloseAction::decision()` selects the close behavior.
- `native/src/window/exit.rs`: `Phase::quit(editor_open)` selects queue,
  ignore, editor guard or wait. `Phase::drain(saving, maintenance, submitted)`
  yields `Exit::Quit` or `Exit::Restart(epoch)` only when work has settled.
- `native/src/tray.rs`: `Event::Show`, `Event::Exit`, `Event::Unavailable`.
  Menu labels follow the current language in all seven catalogs; unknown
  languages use English.

## 3. Contracts

- Claim the [application root](./data-path-startup.md) before opening a
  window. Only explicit desktop activation, not helper traffic, asks the
  running owner to show and focus its content window. Tray Show and macOS
  reopen use the same activation path.
- During opening, queue close until settings load. Explicit Quit takes
  precedence over queued close and `minimize_on_launch`. Start minimized
  requests OS minimization, not hiding. Startup preferences are not evidence
  of login registration. Only the explicit registration action in General &
  System changes the OS entry and checks the result. Global and local
  shortcuts are session-only; local bindings do not operate while hidden.
- The OS close button and the Close action in General & System consult the
  same policy.
  `ask` presents Cancel, Hide/Minimize and Exit. `minimize` calls `park`;
  `exit` calls `quit`. Cancel restores active input. The dialog's Exit and
  tray Exit bypass close policy, not the unsaved-work guard. Quit PromptHub
  at the end of Window behavior takes the same explicit exit path. Searching
  for it only moves focus. No header or startup focus route depends on Quit.
- Hide only after successful tray registration. Until then, or if the tray
  is unavailable, minimize to the taskbar or dock. On live tray loss restore
  a hidden window. Restore it before asking about edits or waiting to quit.
- Quit with an active editor revokes pending copy input and routes through
  the editor. Keep editing or a failed save cancels exit. After approval,
  wait for settings saves, maintenance and all submissions, including work
  not yet admitted to core. Ignore repeat quits while waiting or draining.
- Drain `AppState::drain_for_exit` on a blocking worker with a 30-second
  timeout. Quit only on success, or directly if there is no open session.
  Shut down the desktop endpoint before dropping the last database handle.
- A close or Quit supersedes a pending update restart even if the user then
  dismisses that close. Arm restart only after approved, successful drain.
  Only an armed, successful renderer exit produces supervisor status 42.
  Hiding, crashing or leaving a staged request on disk cannot activate it.

### Managed updates

`native/src/update.rs` limits the managed updater to Windows x86-64 with
a matching managed slot, trusted build-time key, target and HTTPS host.
Keep fixture trust isolated from production. Reject redirects. Verify the
signature over the manifest bytes before parsing; verify channel, application
identity, protocol, target, version, sizes and hashes for the desktop, helper
and skill launcher. A package build alone does not establish update support.

After the guarded restart, the supervisor acquires the library root before
switching slots. Keep the previous verified slot until the child acknowledges
startup, endpoint binding and settings load. Recover an unconfirmed selection
as a program unit; this does not restore or downgrade the user's database.

## 4. Validation & Error Matrix

| Condition | Result |
| --- | --- |
| `closeAction` absent or null | Ask on close |
| `ask`, `minimize`, `exit` (trimmed, case insensitive) | Accept the setting |
| Invalid patch such as `quit` | `VALIDATION`; keep previous settings |
| Tray registration denied or still pending | No active tray; minimize rather than hide |
| Live tray disappears while hidden | Restore the window; disable hiding |
| Exit drain times out | Restore prior admission mode; show blocked state, not successful exit |

## 5. Good / Base / Bad Cases

- Good: save `minimize`, restart, close with a live tray, Show, then Quit.
- Base: initial close offers three choices and Cancel preserves the editor.
- Bad: invoking close again from Exit reopens the policy dialog. Hiding
  without a live tray can leave no visible route back.

## 6. Tests Required

- Core settings and window tests: optional value round trip, invalid patch
  rejection, parsing and menu labels.
- `native/src/window/tests.rs`, `native/src/window/exit.rs`,
  `native/tests/tray.rs` and `native/tests/system.rs`: queued intents,
  unpolled work, editor guard, failed drain, superseded restart, registration
  denial versus live loss, and localized Show/Exit dispatch.
- Verify real OS chrome, tray, second-launch focus, hidden helper requests
  and full process exit in a disposable environment. Record only platforms
  actually exercised. A mocked tray or passing `just ci` is not live evidence.

## 7. Wrong vs Correct

Wrong: terminate on the first close callback or rely on the window becoming
invisible to release ownership.

Correct: apply close policy once, route explicit exits through the editor and
drain, then terminate. A hidden desktop still owns and serves the library.
