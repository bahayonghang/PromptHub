# T03: Dependency advisories and reachability

## Goal

Dependency advisories and reachability. Parent requirements: R2, R3, R5. Priority: P1.

## Confirmed Finding

npm reports 7 affected development packages. Cargo reports 6 vulnerable package/advisory pairs, plus informational warnings.

## Scope

- `package.json`
- `package-lock.json`
- `src-tauri/Cargo.toml`
- `src-tauri/Cargo.lock`

## Acceptance Criteria

- T03-AC1: Each advisory has a patched graph or an explicitly approved, dated, target-specific exception with an owner.
- T03-AC2: Both audit commands pass under the approved policy; every informational warning has a disposition.
- T03-AC3: Supported-toolchain just ci and affected network/security tests pass without weaker SSRF checks.

## Authorization and Exclusions

Keep this task in planning. Approval of the final parent plan is required before task.py start. Preserve pre-existing changes. No commit, archive, push, release, live credentials, or production data operation is included.

Security reachability, upstream upgrades, exceptions, and MSRV changes require strong review.
