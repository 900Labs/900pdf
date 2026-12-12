## Description

<!-- What does this PR do? Give a clear summary of the changes. -->



## Motivation

<!-- Why is this change needed? Link to any related issues using the syntax "Closes #123" or "Fixes #456". -->



## Type of Change

<!-- Check all that apply. -->

- [ ] Bug fix (non-breaking change that fixes an issue)
- [ ] New feature (non-breaking change that adds functionality)
- [ ] Breaking change (fix or feature that would change existing behaviour)
- [ ] Performance improvement
- [ ] Documentation update
- [ ] Translation / internationalisation
- [ ] Refactor (no behaviour change)
- [ ] CI / build system change
- [ ] Tests only

## How Was This Tested?

<!-- Describe how you verified your changes work correctly.
Include details of your test environment and the steps you took to confirm. -->



## Screenshots / Screen Recording

<!-- For any change that affects the user interface, please include before and after screenshots.
Drag and drop images directly into this text area. -->

| Before | After |
|---|---|
| | |

## Checklist

<!-- Go through each item. If something does not apply, check it and add "N/A" in a note. -->

### Code Quality
- [ ] My code follows the style guidelines in [CONTRIBUTING.md](CONTRIBUTING.md)
- [ ] I have run `cargo fmt` and there are no formatting errors
- [ ] I have run `cargo clippy -- -D warnings` and fixed all warnings
- [ ] I have run `npm run lint` and fixed all lint errors
- [ ] I have run `npm run check` and there are no TypeScript errors

### Tests
- [ ] I have added tests for the new behaviour
- [ ] All existing tests pass (`cargo test` and `npm run check`)
- [ ] I have tested on at least one platform (Linux / Windows / macOS)

### Documentation
- [ ] I have updated relevant documentation (README sections, inline comments, etc.)
- [ ] New public Rust functions have `///` doc comments
- [ ] New exported TypeScript functions have JSDoc comments
- [ ] New Svelte components have a `@component` documentation header

### UI Changes (if applicable)
- [ ] I have included screenshots in this PR description
- [ ] The change works correctly at various window sizes (including small laptop screens)
- [ ] Keyboard navigation still works correctly
- [ ] The change respects the user's theme (light/dark mode)
- [ ] New user-facing strings are in the i18n translation files (not hardcoded)

### Breaking Changes (if applicable)
- [ ] I have described the breaking change in the PR description
- [ ] I have updated the migration guide or relevant documentation
- [ ] The commit message includes `BREAKING CHANGE:` in the footer

## Additional Notes

<!-- Anything else the reviewer should know about this PR. -->
