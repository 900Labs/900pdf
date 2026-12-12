## What changed and why?

<!-- Summarise the change and link any related issue, for example Fixes #123. Describe any breaking changes and what users need to do. -->

See the [contribution guide](https://github.com/900Labs/900pdf/blob/main/CONTRIBUTING.md). Report security issues, data exposure and document loss privately via [SECURITY.md](https://github.com/900Labs/900pdf/blob/main/SECURITY.md).

## How did you test it?

<!-- List the commands, platforms and manual checks you tried. Note any relevant checks you could not run. Use only synthetic examples and fixtures. Remove sensitive content, personal details, file names and local paths from logs and screenshots before posting. -->

Run the checks relevant to your change from the repository root.

| Area | Checks |
| --- | --- |
| Frontend | `npm run check`, `npm run lint`, `npm run lint:format`, `npm test -- --run` |
| Browser | `npm run test:e2e` and `npm run test:e2e:production` after [installing Chromium](https://github.com/900Labs/900pdf/blob/main/CONTRIBUTING.md#running-tests) |
| Rust formatting | `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check` |
| Rust lint | `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings` |
| Rust unit tests | `cargo test --manifest-path src-tauri/Cargo.toml --lib --bins` |
| Native PDF smoke and page structure tests | `npm run test:e2e:native` after installing PDFium |

For desktop changes, also follow the [desktop workflow checks](https://github.com/900Labs/900pdf/blob/main/CONTRIBUTING.md#desktop-pdf-workflow-gate).

## Checklist

- [ ] Added or updated tests and documentation where applicable.
- [ ] For UI changes, checked keyboard navigation, small windows, both themes and translations. Included screenshots with synthetic data.
- [ ] For breaking changes, documented migration steps and added the `BREAKING CHANGE:` commit footer.
