# 900 Labs Compatibility Matrix

This document defines the default compatibility policy for 900 Labs open-source products.

It is intended to be copied into individual repositories and then tightened per product where needed. Products may support more than this baseline, but should not claim broader support unless that support is explicitly tested.

## Principles

- Prefer explicit support floors over vague claims like "old devices" or "works everywhere".
- Treat offline-first behavior as a baseline feature, not a premium feature.
- Optimize for constrained hardware before optimizing for high-end hardware.
- Support matrices must distinguish between "supported", "best effort", and "not supported".
- For Linux, support named distros and versions, not generic "Linux".

## Support Levels

| Level | Meaning |
| --- | --- |
| Supported | In CI or release verification, actively tested, and acceptable for user-facing claims. |
| Best Effort | May work, but is not part of the formal release gate. Bugs may be fixed opportunistically. |
| Not Supported | Do not claim support. Failures are acceptable unless business requirements change. |

## Default 900 Labs Support Floor

### Desktop Apps

| Platform | Versions | Architectures | Level | Notes |
| --- | --- | --- | --- | --- |
| macOS | 12+ | arm64, x86_64 | Release target | Verify both architectures before claiming support. |
| Windows | 10, 11 | x86_64 | Supported | Do not claim Windows 7/8 support by default. |
| Linux | Ubuntu LTS current and previous, Debian stable | x86_64 | Supported | Name exact tested versions in each product README. |
| Linux | Fedora current | x86_64 | Best Effort | Useful for dev validation, but not the primary support target. |
| macOS | 11 and older | any | Not Supported | The bundled PDFium libraries require macOS 12. |
| Windows | 7, 8, 8.1 | any | Not Supported | Too much runtime and security risk for the default baseline. |
| Linux | Unspecified distros or old releases | any | Not Supported | Avoid broad claims without package-level testing. |

### Web Apps

| Surface | Versions | Level | Notes |
| --- | --- | --- | --- |
| Chromium browsers | Current stable and approximately 2 years back | Supported | Build for progressive enhancement rather than newest APIs only. |
| Safari | Current stable and approximately 2 major versions back | Supported | Treat Safari as a real target, not a fallback afterthought. |
| Firefox | Current stable and approximately 2 years back | Supported | Required for standards coverage even if market share is lower. |
| Narrow mobile layouts | 360px width and up | Supported | Must remain usable at 360px without horizontal scrolling. |
| Legacy browsers outside the above ranges | older | Best Effort | Core content should degrade gracefully where practical. |

### Android Apps

| Platform | Versions | Level | Notes |
| --- | --- | --- | --- |
| Android | 11+ | Supported | Broad inclusion default. |
| Android | 12+ | Supported | Acceptable alternative when support-cost tradeoffs matter more than reach. |
| Android | 10 and older | Best Effort or Not Supported | Decide per product; do not promise by default. |

### Self-Hosted Products

| Surface | Versions | Level | Notes |
| --- | --- | --- | --- |
| Docker | Current stable engine and compose | Supported | Prefer container-first setup docs. |
| Ubuntu Server | Current LTS and previous LTS | Supported | Use as the default deployment reference. |
| Debian Server | Current stable | Supported | Good secondary baseline. |
| Kubernetes | Current managed-service baseline only | Best Effort | Do not claim generic Kubernetes support unless explicitly tested. |

## Hardware Baselines

These are the default performance targets products should be designed and tested against.

### Desktop

| Tier | CPU / RAM / Storage | Level | Notes |
| --- | --- | --- | --- |
| Minimum supported | Dual-core class CPU, 4 GB RAM, limited SSD/HDD space | Supported | App must remain functional without crashes or runaway memory growth. |
| Recommended | Modern quad-core class CPU, 8 GB RAM | Supported | Expected smooth experience for normal workloads. |
| Very low memory | Less than 4 GB RAM | Best Effort | Only claim support if the product is specifically optimized and tested for it. |

### Mobile

| Tier | RAM / Storage | Level | Notes |
| --- | --- | --- | --- |
| Minimum supported | 2 GB RAM, tight storage budget | Supported | Keep installs small and avoid heavy background sync assumptions. |
| Recommended | 4 GB RAM | Supported | Expected smooth experience for standard usage. |
| Ultra-constrained | 1 GB RAM or less | Best Effort | Only support intentionally. |

## Product-Type Guidance

### Tauri Desktop Apps

- Pin an explicit macOS deployment target instead of relying on toolchain defaults.
- Prefer shipping native dependencies inside the app bundle instead of requiring system installation.
- Treat Linux support as distro-specific because WebKitGTK availability varies.
- Avoid promises about ultra-old operating systems unless the runtime stack itself is verified there.

### Web Apps

- Pin a conservative JS output target.
- Test slow network and offline/spotty network states.
- Avoid hard dependency on the newest browser APIs without fallback.

### Android Apps

- Design for 2 GB to 4 GB RAM devices.
- Keep offline behavior, local caching, and resumable sync as first-class features.
- Set an install-size budget and enforce it in CI where possible.

### Self-Hosted Systems

- Document exact CPU, memory, disk, and network expectations.
- Publish a smallest-supported deployment shape.
- Keep upgrades and backups part of the supported path, not hidden operator knowledge.

## Release Checklist

Before claiming a product supports a platform, verify:

1. The support floor is written in the README and release notes.
2. The build is reproducible for that platform.
3. Core user flows were tested on at least one machine or VM in that support band.
4. Memory use stays within the stated hardware baseline for representative workloads.
5. Native dependencies are bundled or installation steps are documented and validated.
6. Offline or degraded-network behavior was tested if the product claims local-first or offline-first support.

## 900PDF Release Targets

[900PDF 1.0.0](docs/INSTALL.md) ships without trusted publisher signatures.
Windows and Linux packages are unsigned. The Mac apps have ad hoc signatures
and no notarization. See the [checks on those files](docs/RELEASE.md#desktop-downloads-for-100)
for the scope of automated testing.

Release targets for full platform support and publisher-signed packages

| Platform | Versions | Architectures | Required release evidence |
| --- | --- | --- | --- |
| macOS | 12+ | x86_64, arm64 | Signed and notarized DMG builds, bundled PDFium, native PDF smoke test on macOS CI, SHA-256 release checksum. |
| Windows | 10, 11 | x86_64 | Signed MSI build, bundled PDFium, Rust unit/bin checks, SHA-256 release checksum. |
| Linux | Ubuntu 24.04/22.04 LTS | x86_64 | `.deb` and signed AppImage builds with system GTK 3 and WebKitGTK 4.1, bundled PDFium, native PDF smoke test, SHA-256 release checksum. |
| Linux | Debian 12 | x86_64 | Manual or VM compatibility verification before advertising a release. |

The [Linux package rehearsal](docs/RELEASE.md#linux-package-rehearsal)
runs both formats offline in separate containers on all three Linux targets.
Containers share the host kernel. Desktop integration and production signatures
still need verification using the final packages.

The pinned PDFium libraries for Intel and Apple Silicon both declare a macOS
12.0 deployment target. Check the renderer against the configured app minimum
during staging. Before advertising macOS 12 support, open a local PDF offline
in the packaged app on both architectures. Render the first page, change the
language, draw a stroke, then undo and redo it. Record the
WebKit version with the result. The app builds for ES2020, while SvelteKit 3
documents Safari 16.4 as its client runtime baseline with Vite 8.
[SvelteKit browser support](https://svelte.dev/docs/kit/faq#Which-browsers-does-SvelteKit-support)

Managed-install verification must also prove the app stays local-only with
`networkDisabled=true`, automatic update checks disabled, and plugin runtime
blocked unless a local admin policy explicitly allowlists a plugin ID and all of
its requested capabilities.

## Per-Product Override Template

Copy this block into a product README or release document and replace values as needed.

```md
## Compatibility

This product is officially supported on:

- macOS: 12+
- Windows: 10+
- Linux: Ubuntu 24.04/22.04 LTS and Debian 12

Recommended hardware:

- Desktop: 8 GB RAM
- Minimum tested desktop: 4 GB RAM

Best-effort support:

- Fedora current

Not supported:

- Windows 7/8/8.1
- macOS 11 and older
- Unspecified Linux distributions and very old releases
```
