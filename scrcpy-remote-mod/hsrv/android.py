#!/usr/bin/env python3
"""What a build of horizon-rust/horizon b66b2f8 for Android (Termux) needs, and nothing else:
three files of horizon-client-input (no system clipboard crate, no winit key-without-modifiers
extension). These are build fixes for the platform, not part of the tabtps mod: the server's
own engine was built in Termux with the same three files changed.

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
    print("android build fixes applied")
