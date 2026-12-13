#!/usr/bin/env python3
"""What a build of horizon-rust/horizon b66b2f8 for Android (Termux) needs, and nothing else.
These are fixes for the platform, not part of the tabtps mod:

1. Three files of horizon-client-input (no system clipboard crate, no winit
   key-without-modifiers extension), without which the source does not compile for Android.
   The server's own engine was built in Termux with the same three files changed.
2. File locks. Rust's standard library has no file locking for target_os = "android":
   `File::try_lock()`, `lock()`, `lock_shared()` and `unlock()` return "not supported" there.
   The game reads that as "the world is already open in another instance" and stops, and
   cannot take its latest.log. On Android only, those calls go to flock(2) instead (through
   rustix, a crate the game already uses; the game forbids unsafe code, so libc is not called
   directly), which is what the standard library itself does on Linux: LOCK_EX|LOCK_NB,
   LOCK_EX, LOCK_SH, LOCK_UN, and EWOULDBLOCK means "held by someone else". Every other
   system keeps the original line, unchanged. Files: one new module and the lines that call
   a file lock in horizon-client-render and horizon-client (see FILES below).

FILES is every file this script changes or adds; the build script checks the staged source
against it.

Each edit names the exact text it replaces and must match exactly once; anything else stops
with an error, so a different source revision is never patched silently.

  android.py <horizon workspace>
"""
import sys
from pathlib import Path

def edit(root: Path, rel: str, old: str, new: str) -> None:
    path = root / rel
    text = path.read_text(encoding="utf-8")
    count = text.count(old)
    if count != 1:
        raise SystemExit(f"{rel}: expected exactly one match, found {count}: {old[:70]!r}")
    path.write_text(text.replace(old, new), encoding="utf-8")
    print(f"edited {rel}")


FILES = [
    "crates/horizon-client-input/Cargo.toml",
    "crates/horizon-client-input/src/clipboard.rs",
    "crates/horizon-client-input/src/keybinds.rs",
    "crates/horizon-client-render/Cargo.toml",
    "crates/horizon-client-render/src/android_flock.rs",  # new
    "crates/horizon-client-render/src/lib.rs",
    "crates/horizon-client-render/src/logging.rs",
    "crates/horizon-client-render/src/packs/cache.rs",
    "crates/horizon-client/src/save.rs",
    "crates/horizon-client/src/studio/mcpr.rs",
]

FLOCK_RS = '''//! Android only: file locks through flock(2).
//!
//! Rust's standard library has no file locking for Android: `File::try_lock`, `lock`,
//! `lock_shared` and `unlock` answer "not supported" there. On Linux the standard library
//! implements them with flock(2); these four functions do the same, so a build for Android
//! behaves as a build for Linux does. Not part of Horizon's source: added by the Android
//! build fixes.
use rustix::fs::{FlockOperation, flock};
use std::fs::{File, TryLockError};
use std::io;

/// `File::try_lock`: LOCK_EX | LOCK_NB; EWOULDBLOCK is "another holder has it".
pub fn try_lock(file: &File) -> Result<(), TryLockError> {
    match flock(file, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Ok(()),
        Err(e) if e == rustix::io::Errno::WOULDBLOCK => Err(TryLockError::WouldBlock),
        Err(e) => Err(TryLockError::Error(e.into())),
    }
}

/// `File::lock`: LOCK_EX, waiting.
pub fn lock(file: &File) -> io::Result<()> {
    Ok(flock(file, FlockOperation::LockExclusive)?)
}

/// `File::lock_shared`: LOCK_SH, waiting.
pub fn lock_shared(file: &File) -> io::Result<()> {
    Ok(flock(file, FlockOperation::LockShared)?)
}

/// `File::unlock`: LOCK_UN.
pub fn unlock(file: &File) -> io::Result<()> {
    Ok(flock(file, FlockOperation::Unlock)?)
}
'''

A = '#[cfg(target_os = "android")]\n'
N = '#[cfg(not(target_os = "android"))]\n'


def file_locks(root: Path) -> None:
    """File locks on Android through flock(2); every other system keeps its line."""
    render = "crates/horizon-client-render/"
    # rustix is already a dependency here; its flock is behind the "fs" feature (which the
    # game crate already turns on). No new crate, Cargo.lock unchanged.
    edit(root, render + "Cargo.toml",
         'rustix = { version = "1", default-features = false, features = ["std", "time"] }\n',
         'rustix = { version = "1", default-features = false, features = ["std", "time", "fs"] }\n')
    target = root / (render + "src/android_flock.rs")
    if target.exists():
        raise SystemExit("android_flock.rs already exists in the source")
    target.write_text(FLOCK_RS, encoding="utf-8")
    print("added " + render + "src/android_flock.rs")
    edit(root, render + "src/lib.rs",
         "#![forbid(unsafe_code)]\n",
         "#![forbid(unsafe_code)]\n\n" + A + "pub mod android_flock;\n")
    edit(root, render + "src/logging.rs",
         "    match lock.try_lock() {\n        Ok(()) => {}\n        Err(fs::TryLockError::WouldBlock) => return Ok(None),\n",
         "    " + A + "    let locked = crate::android_flock::try_lock(&lock);\n"
         "    " + N + "    let locked = lock.try_lock();\n"
         "    match locked {\n        Ok(()) => {}\n        Err(fs::TryLockError::WouldBlock) => return Ok(None),\n")
    cache = render + "src/packs/cache.rs"
    edit(root, cache,
         "            file.lock_shared()?;\n            held.push((out.into(), file));\n",
         "            " + A + "            crate::android_flock::lock_shared(&file)?;\n"
         "            " + N + "            file.lock_shared()?;\n            held.push((out.into(), file));\n")
    edit(root, cache,
         "        match lock.try_lock() {\n            Ok(()) => {}\n            Err(fs::TryLockError::WouldBlock) => return Ok(()),\n",
         "        " + A + "        let locked = crate::android_flock::try_lock(lock);\n"
         "        " + N + "        let locked = lock.try_lock();\n"
         "        match locked {\n            Ok(()) => {}\n            Err(fs::TryLockError::WouldBlock) => return Ok(()),\n")
    edit(root, cache,
         "        .open(lock_path(out))?;\n    lock.lock()?;\n",
         "        .open(lock_path(out))?;\n    " + A + "    crate::android_flock::lock(&lock)?;\n"
         "    " + N + "    lock.lock()?;\n")
    save = "crates/horizon-client/src/save.rs"
    edit(root, save,
         "    fn drop(&mut self) {\n        let _ = self.0.unlock();\n",
         "    fn drop(&mut self) {\n        " + A + "        let _ = horizon_client_render::android_flock::unlock(&self.0);\n"
         "        " + N + "        let _ = self.0.unlock();\n")
    edit(root, save,
         "        file.try_lock()\n            .map_err(|_| format!(\"{} is already open in another instance\", world.display()))?;\n",
         "        " + A + "        let locked = horizon_client_render::android_flock::try_lock(&file);\n"
         "        " + N + "        let locked = file.try_lock();\n"
         "        locked\n            .map_err(|_| format!(\"{} is already open in another instance\", world.display()))?;\n")
    edit(root, save,
         "        match file.try_lock() {\n            Err(fs::TryLockError::WouldBlock) => true,\n",
         "        " + A + "        let locked = horizon_client_render::android_flock::try_lock(&file);\n"
         "        " + N + "        let locked = file.try_lock();\n"
         "        match locked {\n            Err(fs::TryLockError::WouldBlock) => true,\n")
    edit(root, save,
         "            Ok(()) => {\n                let _ = file.unlock();\n",
         "            Ok(()) => {\n                " + A + "                let _ = horizon_client_render::android_flock::unlock(&file);\n"
         "                " + N + "                let _ = file.unlock();\n")
    mcpr = "crates/horizon-client/src/studio/mcpr.rs"
    edit(root, mcpr,
         "        if let Err(e) = file.try_lock() {\n",
         "        " + A + "        let locked = horizon_client_render::android_flock::try_lock(&file);\n"
         "        " + N + "        let locked = file.try_lock();\n"
         "        if let Err(e) = locked {\n")
    edit(root, mcpr,
         "    file.try_lock().is_ok()\n",
         "    " + A + "    let locked = horizon_client_render::android_flock::try_lock(&file);\n"
         "    " + N + "    let locked = file.try_lock();\n"
         "    locked.is_ok()\n")


def android(root: Path) -> None:
    """What a build for Android (Termux) needs: no system clipboard crate, no winit
    key-without-modifiers extension. The same three files the server's own Termux build
    changed (its patch is not available here; this is written again from the source)."""
    edit(root, "crates/horizon-client-input/Cargo.toml",
         'arboard = { version = "3.6.1", default-features = false, features = ["wayland-data-control"] }\n',
         "\n[target.'cfg(not(target_os = \"android\"))'.dependencies]\n"
         'arboard = { version = "3.6.1", default-features = false, features = ["wayland-data-control"] }\n')
    clip = "crates/horizon-client-input/src/clipboard.rs"
    edit(root, clip,
         "#[derive(Default)]\npub struct SystemClipboard {\n    system: Option<arboard::Clipboard>,\n",
         "#[cfg(not(target_os = \"android\"))]\n#[derive(Default)]\npub struct SystemClipboard {\n    system: Option<arboard::Clipboard>,\n")
    edit(root, clip,
         "impl SystemClipboard {\n    /// The text last copied by the game.\n",
         "/// Android: no system clipboard crate; text copied in the game can be pasted in the game.\n"
         "#[cfg(target_os = \"android\")]\n#[derive(Default)]\npub struct SystemClipboard {\n    copied: Option<String>,\n}\n"
         "#[cfg(target_os = \"android\")]\nimpl SystemClipboard {\n    pub fn copied(&self) -> Option<&str> {\n        self.copied.as_deref()\n    }\n}\n"
         "#[cfg(target_os = \"android\")]\nimpl Clipboard for SystemClipboard {\n"
         "    fn get(&mut self) -> String {\n        self.copied.clone().unwrap_or_default()\n    }\n"
         "    fn set(&mut self, text: &str) {\n        if !text.is_empty() {\n            self.copied = Some(text.to_owned());\n        }\n    }\n}\n\n"
         "#[cfg(not(target_os = \"android\"))]\nimpl SystemClipboard {\n    /// The text last copied by the game.\n")
    edit(root, clip,
         "impl Clipboard for SystemClipboard {\n    fn get(&mut self) -> String {\n        let Some(system) = self.system() else {\n",
         "#[cfg(not(target_os = \"android\"))]\nimpl Clipboard for SystemClipboard {\n    fn get(&mut self) -> String {\n        let Some(system) = self.system() else {\n")
    keys = "crates/horizon-client-input/src/keybinds.rs"
    edit(root, keys,
         "pub fn learn_layout(event: &winit::event::KeyEvent) {\n    use winit::keyboard::{Key, PhysicalKey};\n"
         "    use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;\n",
         "#[cfg(target_os = \"android\")]\npub fn learn_layout(_event: &winit::event::KeyEvent) {}\n\n"
         "/// See above (every system but Android, whose winit has no key without modifiers).\n"
         "#[cfg(not(target_os = \"android\"))]\n"
         "pub fn learn_layout(event: &winit::event::KeyEvent) {\n    use winit::keyboard::{Key, PhysicalKey};\n"
         "    use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;\n")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    android(Path(sys.argv[1]))
    file_locks(Path(sys.argv[1]))
    print("android build fixes applied")
