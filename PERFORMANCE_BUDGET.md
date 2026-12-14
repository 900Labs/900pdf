# Performance & Compatibility Budget

900PDF is designed for low-resource environments and older machines. This file defines non-negotiable guardrails that CI enforces.

## Product Philosophy

- Keep runtime dependencies minimal.
- Keep bundles small and startup fast on low-spec hardware.
- Preserve compatibility targets unless explicitly approved as a breaking policy change.
- Prefer graceful degradation over hardware-intensive features.

## Baseline Targets

### Compatibility

- Frontend build target: `es2020`.
- TypeScript target: `ES2020` or lower.
- Node engine policy: `^22.17.0 || ^24.0.0`.
- Rust release profile must remain size-optimized:
  - `panic = "abort"`
  - `lto = true`
  - `strip = true`
  - `opt-level = "s"` or `"z"`

### Dependency Budget

- Direct runtime npm dependencies: `<= 6`.
- Optional npm dependencies: `<= 8`.
- Cross-platform Rust runtime dependencies: `<= 18`.
  - macOS also directly references the same vendored Tao 0.38.0 that Tauri
    uses. Its termination callback protects unsaved forms on Dock Quit.
    This target-specific entry adds no new package or default features.
  - File writers use `same-file` to recognize aliases and hard links on Windows,
    macOS and Linux. It was already in the dependency lockfile. The additional
    work is a file identity check at export time, independent of PDF size.
  - `getrandom` supplies fresh file encryption bytes from the operating system
    for each new protected PDF. It is already in the lockfile. A direct call
    avoids relying on document identifiers or application-generated randomness.
    The random input size is constant per protected copy.
  - `rustybuzz` shapes text with the selected TrueType font. Its existing
    `unicode-script` dependency is used directly to check writing systems.
    These crates increase the native binary size. Font parsing and shaping run
    only on a requested text edit. No fonts ship with the app. A saved copy
    can grow by the size of the selected font.
  - The current Rust runtime dependency set is budget-full at 18/18, so any new
    direct runtime crate requires removing another crate or documenting a budget
    policy update.
  - `lopdf` is allowed for PDF structure editing and encryption and should keep default features disabled.
- Banned runtime dependencies (unless policy exception):
  - `react`, `react-dom`, `next`, `vue`, `@angular/core`, `lodash`, `moment`, `three`, `chart.js`

### Build Budget (frontend `build/` output)

- Total build size: `<= 6 MiB`
- Total JS size: `<= 1 MiB`
- Largest JS chunk: `<= 400 KiB`
- Total CSS size: `<= 250 KiB`
- Total HTML size: `<= 180 KiB`

## CI Enforcement

The following scripts enforce this policy:

- `npm run guardrails`:
  - `guardrails:runtime`
  - `guardrails:deps`
- `npm run guardrails:bundle:ci` (requires `npm run build` first)

These checks run in CI and should be run locally before large feature changes.

## Updating the Budget

Changes to this file are allowed only when all are true:

1. A concrete user-facing reason is documented.
2. Expected impact on low-spec users is documented.
3. CI thresholds and scripts are updated in the same PR.
4. `README.md` and `CHANGELOG.md` mention the policy change.
