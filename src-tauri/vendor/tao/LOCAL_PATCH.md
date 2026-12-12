# 900PDF Tao vendor patch

This tree comes from the crates.io [Tao 0.38.0 release](https://crates.io/crates/tao/0.38.0). The archive SHA-256 is `018765afffb658648fbdfa825af8f117ceee0499296811802d8359663932e7b7`. Its packaged VCS record names [commit 1a6ec5fe](https://github.com/tauri-apps/tao/commit/1a6ec5fe71df07ecf24603b2de0cb84c5915cb98) and includes the upstream archive's dirty marker.

900PDF previously vendored Tao 0.34.6 in commit `331ad82`. It changed the macOS registered event handler from a weak reference to a strong reference. Tao 0.38.0 retains the original weak registration. The local changes are confined to four macOS files.

- `src/platform_impl/macos/app_state.rs` stores a strong callback during AppKit dispatch. Normal exit clears the callback after sending `LoopDestroyed`. A main-thread registration guard also clears it as the event-loop scope unwinds.
- `src/platform_impl/macos/event_loop.rs` keeps the registration guard within `run_return`. This limits the erased callback lifetime to that call, including callbacks that borrow stack data.

- `src/platform/macos.rs` accepts a single process-lifetime callback for AppKit termination requests.
- `src/platform_impl/macos/app_delegate.rs` implements `applicationShouldTerminate:`. Without an active guard, termination proceeds normally. Otherwise AppKit waits for the decision with `TerminateLater`. The app confirms or cancels through `reply_to_termination` on the main dispatch queue, outside Tao's event callback lock.

To review future rebases, compare the vendor directory with the checksum-verified crates.io archive. The vendored copy keeps Cargo's local `.cargo-ok` marker and omits the archive's `Cargo.toml.orig` as before. Check the application resolves one copy in `cargo tree --locked --manifest-path src-tauri/Cargo.toml -i tao`. Test launch, clean quit, and Dock Quit with unsaved forms. Cancel must preserve the draft. Discard must exit without a second prompt.
