#!/usr/bin/env python3
"""Apply the server changes to a checkout of horizon-rust/horizon at b66b2f8.

Each edit names the exact text it replaces and must match exactly once; anything
else stops with an error, so a different source revision is never patched silently.

  apply.py <horizon checkout>            both parts
  apply.py <horizon checkout> --tabtps   only the tab line (no Android build fixes)
"""
import shutil
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent


def edit(root: Path, rel: str, old: str, new: str) -> None:
    path = root / rel
    text = path.read_text(encoding="utf-8")
    count = text.count(old)
    if count != 1:
        raise SystemExit(f"{rel}: expected exactly one match, found {count}: {old[:70]!r}")
    path.write_text(text.replace(old, new), encoding="utf-8")
    print(f"edited {rel}")


def tabtps(root: Path) -> None:
    ded = "crates/horizon-client/src/game/dedicated.rs"
    shutil.copyfile(HERE / "zarust_tabtps.rs",
                    root / "crates/horizon-client/src/game/dedicated/zarust_tabtps.rs")
    print("added crates/horizon-client/src/game/dedicated/zarust_tabtps.rs")
    edit(root, ded, "mod status;\nmod transfer;\n", "mod status;\nmod transfer;\nmod zarust_tabtps;\n")
    edit(root, ded,
         "        let mut braked = Instant::now();\n        let mut overload_warned: Option<Instant> = None;\n",
         "        let mut braked = Instant::now();\n"
         "        let mut zarust_meter = zarust_tabtps::SecondMeter::default();\n"
         "        let mut overload_warned: Option<Instant> = None;\n")
    edit(root, ded,
         "            self.clock.record(tick_start.elapsed());\n",
         "            let zarust_took = tick_start.elapsed();\n"
         "            self.clock.record(zarust_took);\n"
         "            // ZaRust: the tab line `TPS: x MSPT: y` for every player, once a second, from\n"
         "            // the tick time just recorded (dedicated/zarust_tabtps.rs).\n"
         "            if paused {\n"
         "                zarust_meter.reset();\n"
         "            } else if let Some(reading) = zarust_meter.tick(Instant::now(), zarust_took)\n"
         "                && let Some(host) = self.lan.as_ref()\n"
         "            {\n"
         "                let footer = zarust_tabtps::footer(reading)\n"
         "                    .into_iter()\n"
         "                    .fold(Text::empty(), |text, (run, color)| {\n"
         "                        text.append(Text::colored(run, color))\n"
         "                    });\n"
         "                host.hub.broadcast(&horizon_protocol::packets::play::Clientbound::TabList(\n"
         "                    horizon_protocol::packets::play::TabList {\n"
         "                        header: horizon_client::lan::data::component_nbt(\n"
         "                            &Text::empty().component(),\n"
         "                        ),\n"
         "                        footer: horizon_client::lan::data::component_nbt(&footer.component()),\n"
         "                    },\n"
         "                ));\n"
         "            }\n")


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
    if len(sys.argv) < 2:
        raise SystemExit(__doc__)
    root = Path(sys.argv[1])
    tabtps(root)
    if "--tabtps" not in sys.argv[2:]:
        android(root)
    print("all edits applied")
