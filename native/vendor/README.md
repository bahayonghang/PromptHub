# Windows panel rendering

PromptHub uses the crates.io release of [GPUI Fast](https://github.com/longbridge/gpui-fast)
0.1.24 with a Windows-only patch to its D3D11 backend. NSH 0.11.0
`nsh-platform-gpui/src/decor.rs` explicitly skips backdrop filters. In
`gpui-fast/src/window.rs`, `render_to_image` needs test support,
`rendered_scene` needs benchmark support and `paint_surface` is Apple-only.
System Acrylic backs the window; it cannot read the application's pre-modal layers.

## Provenance and reproduction

- [Published source archive](https://static.crates.io/crates/gpui-fast-d3d11/gpui-fast-d3d11-0.1.24.crate)
  with SHA-256 `aa510f3e9f7fab0440928a7e65b9e41547fc415a99ab2b195e1eb5161a9f5393`,
  the registry checksum from the unpatched native lockfile.
- Commit `d307c24e4b892d0e34df74bd90aba8968f128beb` contains the exact
  30 archive files used for this build. Omit only the upstream package's
  standalone lockfile and `Cargo.toml.orig`. Cargo uses its published
  normalized manifest and the workspace lockfile.
- Obtain the complete source delta with
  `git diff d307c24e4b892d0e34df74bd90aba8968f128beb HEAD -- native/vendor/gpui-fast-d3d11`.
  Without Git, verify the archive hash before extracting to a new directory,
  omit the two files above and compare that tree to this directory's
  `gpui-fast-d3d11` with `git diff --no-index --ignore-cr-at-eol`.
- [Apache-2.0](gpui-fast-d3d11/LICENSE) applies. Preserve the license and
  notices from Zed Industries and Longbridge, identify changed files and
  supply the license to recipients when redistributing. The published
  archive has no separate NOTICE. Do not replace Cargo's cached sources.
- The workspace patches only this package. Its Windows renderer
  and platform stay paired with GPUI Fast 0.1.24, without renderer test,
  benchmark or headless features. `just check` verifies the Windows
  D3D11 feature and requires every resolved renderer edge to use this local
  source. Use `just build`. Any precompiled shader directory used when building
  off Windows must come from this same patched shader source.

## What changed

- `src/gpui_renderer_d3d11.rs` exposes `src/frost.rs`. The workbench's NSH
  engine thread owns a short-lived lease for its top blocking panel. The GPUI main
  thread checks the same lease before consuming the scene. The registered scrim
  varies the low RGB bits at nearly the existing dim level. Only its unique
  full-window quad followed by the registered opaque, rounded fill qualifies.
  GPUI can split that fill into an interior and four strips.
- `src/directx_renderer.rs` and `src/fast/frame.rs` bypass partial redraw,
  occlusion and the opaque prepass for that request. At the scrim boundary
  the GPU copies the panel rectangle from the window render target, before
  dimming or drawing controls. Painter order prevents a foreground well
  from entering the sample. The shader resource is unbound after the frame.
- `src/fast/partial.rs` reuses GPUI's comparison of ordered primitive signatures,
  including recycled atlas slots and scroll layer generations. Ignore
  surfaces, tiles and groups painted above the scrim. Cache only for the
  same source, bounds, scaled radius, device, theme and authorization.
  Resample when the source cannot be compared. Publish the cache and bind
  the completed view under the same live lease and core authorization guard.
  Revocation or disposal releases the lease and textures. No pixel readback
  is needed.
- `src/shaders.hlsl` filters the quarter-resolution mip with a normalized
  three-by-three binomial kernel. The sheet contributes 86% in light mode
  and 89% in dark mode. The renderer's active clip mask excludes child
  scenes with local quad indices. Unpainted application pixels resolve against the
  sheet. Only the existing rounded panel fill samples this texture.
  While the NSH and GPUI threads switch scenes, keep the solid fill for up
  to two consecutive frames without the current scrim. A matching marker
  resets the count. A third miss, a malformed or ambiguous match, or a
  resource error leaves the lease solid and reports the failure once to
  the active, authorized panel. No redraw is requested just to check it.
