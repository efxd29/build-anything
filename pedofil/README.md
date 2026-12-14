# Pedofil

Minimal offline PDF reader prototype, written in Rust. Android UI uses eframe/egui (Rust), PDF rasterization uses Hayro (pure Rust), and text extraction/stream-level replacement uses lopdf (Rust).

## Current prototype features

- Render PDF pages with Hayro.
- Previous/next page navigation.
- Extract and copy selectable page text through egui's clipboard output.
- Exact-text replacement attempt on the current page, saved as `<filename>_edited.pdf`.
- No network, accounts, ads, analytics, or cloud dependencies.

## Important limitations

- This is a source prototype, **not a tested APK**.
- Android file selection is not wired yet. The current open field accepts a filesystem path; modern Android scoped storage usually prevents arbitrary shared-storage paths. The next Android-specific task is a Rust JNI/SAF bridge (or handling Android `content://` open intents) so the app can select files without Kotlin/Java app code.
- Text replacement is not a full layout editor. PDF text is often encoded as positioned glyph operations; replacement may fail for split/encoded strings or alter spacing. Always keep the original and inspect the exported copy.
- Hayro is pure Rust and CPU-based, but remains under active development; rendering completeness/performance is not guaranteed for every PDF.
- The app has not been built or tested on a physical Android device in this environment.

## Build prerequisites

- Rust toolchain (Hayro 0.10 requires a recent Rust compiler; use current stable).
- Android SDK + NDK installed.
- `cargo-apk` installed: `cargo install cargo-apk`
- Rust target: `rustup target add aarch64-linux-android`
- Android NDK toolchain configured for cargo-apk.

## Android build

```sh
cargo apk build --lib --release
```

The intended target is `aarch64-linux-android`. Check `target/release/apk/` for the generated APK. Build output and APK packaging may need adjustment depending on local NDK/cargo-apk versions.

## Desktop smoke test

```sh
cargo run --bin pedofil-desktop
```

Desktop open works with a local PDF path. Android SAF selection is not implemented yet.
