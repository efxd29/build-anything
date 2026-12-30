//! Minecraft launcher menu, rebuilt from scratch in Rust.
//!
//! Screen composition, labels and behaviour follow the reference launcher
//! inventory in `MENU-INVENTORY.md` (traced from the reference APK's
//! layouts, string resources and default control layout; no code or assets
//! copied). Branding is Minecraft/Mojang only. Features the PRD deletes
//! (the features the PRD deletes) are not
//! built at all; see the inventory for the per-item status.
//!
//! Rendering choice: a software framebuffer presented through
//! `ANativeWindow_lock` on the NativeActivity window, polled with the
//! android-activity API winit already links. No new heavy dependency
//! (egui is not in the pinned graph; wgpu is the game's renderer and
//! creating a second device/surface before the game starts risks the
//! proven boot path), and no winit event loop is consumed before
//! `horizon_game::main()` builds its own.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::account::{Account, AccountKind, AccountStore, ElyError};
use crate::download::{self, DownloadScope, FirstRunState};

use winit::platform::android::activity::input::{InputEvent, KeyAction, Keycode, MotionAction};
use winit::platform::android::activity::{AndroidApp, InputStatus, MainEvent, PollEvent};

pub struct Context {
    pub internal: PathBuf,
    pub external: PathBuf,
    pub game_dir: PathBuf,
    pub resources_ready: bool,
    pub facts_present: bool,
    pub external_shared: bool,
    pub version: &'static str,
    pub pin: &'static str,
}

pub enum Outcome {
    Play(Launch),
    Exit,
}

pub struct Launch {
    pub extra_args: Vec<String>,
    pub worker_threads: u32,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ---------------------------------------------------------------- canvas

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
    fn inset(&self, d: i32) -> Self {
        Self::new(self.x + d, self.y + d, (self.w - 2 * d).max(0), (self.h - 2 * d).max(0))
    }
}

type Rgba = (u8, u8, u8, u8);
const WHITE: Rgba = (255, 255, 255, 255);

struct Canvas {
    w: i32,
    h: i32,
    px: Vec<u32>, // 0xAARRGGBB
}

impl Canvas {
    fn new(w: i32, h: i32) -> Self {
        Self { w, h, px: vec![0xFF101418; (w.max(1) * h.max(1)) as usize] }
    }
    fn blend(dst: u32, src: Rgba) -> u32 {
        let a = src.3 as u32;
        if a == 255 {
            return 0xFF00_0000 | ((src.0 as u32) << 16) | ((src.1 as u32) << 8) | src.2 as u32;
        }
        if a == 0 {
            return dst;
        }
        let inv = 255 - a;
        let r = (src.0 as u32 * a + ((dst >> 16) & 0xFF) * inv) / 255;
        let g = (src.1 as u32 * a + ((dst >> 8) & 0xFF) * inv) / 255;
        let b = (src.2 as u32 * a + (dst & 0xFF) * inv) / 255;
        0xFF00_0000 | (r << 16) | (g << 8) | b
    }
    fn rect(&mut self, r: Rect, c: Rgba) {
        let x0 = r.x.max(0);
        let y0 = r.y.max(0);
        let x1 = (r.x + r.w).min(self.w);
        let y1 = (r.y + r.h).min(self.h);
        for y in y0..y1 {
            let row = (y * self.w) as usize;
            for x in x0..x1 {
                let i = row + x as usize;
                self.px[i] = Self::blend(self.px[i], c);
            }
        }
    }
    fn border(&mut self, r: Rect, c: Rgba, t: i32) {
        self.rect(Rect::new(r.x, r.y, r.w, t), c);
        self.rect(Rect::new(r.x, r.y + r.h - t, r.w, t), c);
        self.rect(Rect::new(r.x, r.y, t, r.h), c);
        self.rect(Rect::new(r.x + r.w - t, r.y, t, r.h), c);
    }
    fn rounded(&mut self, r: Rect, c: Rgba, rad: i32) {
        // Cheap rounded rect: full rect minus corner triangles.
        self.rect(r, c);
        let bg = (16, 20, 24, 255);
        for i in 0..rad {
            let cut = rad - i;
            self.rect(Rect::new(r.x, r.y + i, cut - i.min(cut), 1), bg);
            self.rect(Rect::new(r.x + r.w - (cut - i.min(cut)), r.y + i, cut - i.min(cut), 1), bg);
        }
    }
    fn text_w(&self, text: &str, scale: i32) -> i32 {
        text.chars().count() as i32 * 4 * scale - scale
    }
    fn text(&mut self, x: i32, y: i32, text: &str, scale: i32, c: Rgba) {
        let mut cx = x;
        for ch in text.chars() {
            self.glyph(cx, y, ch, scale, c);
            cx += 4 * scale;
        }
    }
    fn text_center(&mut self, r: Rect, text: &str, scale: i32, c: Rgba) {
        let tw = self.text_w(text, scale);
        let th = 5 * scale;
        self.text(r.x + (r.w - tw) / 2, r.y + (r.h - th) / 2, text, scale, c);
    }
    fn glyph(&mut self, x: i32, y: i32, ch: char, scale: i32, c: Rgba) {
        let rows = glyph_rows(ch);
        for (ry, row) in rows.iter().enumerate() {
            for (rx, bit) in row.chars().enumerate() {
                if bit == '#' {
                    self.rect(
                        Rect::new(x + rx as i32 * scale, y + ry as i32 * scale, scale, scale),
                        c,
                    );
                }
            }
        }
    }
    /// Word-wrapped text; returns the y after the last line.
    fn wrapped(&mut self, x: i32, y: i32, w: i32, text: &str, scale: i32, c: Rgba) -> i32 {
        let max_chars = (w / (4 * scale)).max(1) as usize;
        let mut cy = y;
        for para in text.split('\n') {
            let mut line = String::new();
            for word in para.split(' ') {
                // Hard-break words longer than a line (folder paths), so
                // they wrap instead of running off the panel edge.
                let mut word = word;
                while word.chars().count() > max_chars {
                    if !line.is_empty() {
                        self.text(x, cy, &line, scale, c);
                        cy += 7 * scale;
                        line.clear();
                    }
                    let cut: String = word.chars().take(max_chars).collect();
                    self.text(x, cy, &cut, scale, c);
                    cy += 7 * scale;
                    word = &word[cut.len()..];
                }
                if line.chars().count() + word.chars().count() + 1 > max_chars && !line.is_empty() {
                    self.text(x, cy, &line, scale, c);
                    cy += 7 * scale;
                    line.clear();
                }
                if !line.is_empty() {
                    line.push(' ');
                }
                line.push_str(word);
            }
            self.text(x, cy, &line, scale, c);
            cy += 7 * scale;
        }
        cy
    }
    fn image(&mut self, r: Rect, img: &Image) {
        if img.w <= 0 || img.h <= 0 {
            return;
        }
        for y in 0..r.h {
            let sy = (y * img.h / r.h.max(1)).min(img.h - 1);
            for x in 0..r.w {
                let sx = (x * img.w / r.w.max(1)).min(img.w - 1);
                let p = img.px[(sy * img.w + sx) as usize];
                let c = ((p >> 16) as u8, (p >> 8) as u8, p as u8, (p >> 24) as u8);
                self.rect(Rect::new(r.x + x, r.y + y, 1, 1), c);
            }
        }
    }
}

struct Image {
    w: i32,
    h: i32,
    px: Vec<u32>,
}

/// Minimal PNG decode (via the `png` crate already in the pinned graph)
/// plus BMP, for custom background / virtual mouse images.
fn load_image(path: &Path) -> Option<Image> {
    let bytes = fs::read(path).ok()?;
    if bytes.starts_with(b"\x89PNG") {
        let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        let mut reader = decoder.read_info().ok()?;
        let mut buf = vec![0u8; reader.output_buffer_size()?];
        let info = reader.next_frame(&mut buf).ok()?;
        let (w, h) = (info.width as i32, info.height as i32);
        let mut px = Vec::with_capacity((w * h) as usize);
        match info.color_type {
            png::ColorType::Rgba => {
                for c in buf[..info.buffer_size()].chunks_exact(4) {
                    px.push(((c[3] as u32) << 24) | ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32);
                }
            }
            png::ColorType::Rgb => {
                for c in buf[..info.buffer_size()].chunks_exact(3) {
                    px.push(0xFF00_0000 | ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32);
                }
            }
            _ => return None,
        }
        if px.len() == (w * h) as usize {
            return Some(Image { w, h, px });
        }
        return None;
    }
    None
}

/// 3x5 bitmap glyphs, hand-drawn for this menu. Lowercase renders as
/// uppercase (the reference button labels are all-caps by default too).
fn glyph_rows(ch: char) -> [&'static str; 5] {
    match ch.to_ascii_uppercase() {
        'A' => [".#.", "#.#", "###", "#.#", "#.#"],
        'B' => ["##.", "#.#", "##.", "#.#", "##."],
        'C' => [".##", "#..", "#..", "#..", ".##"],
        'D' => ["##.", "#.#", "#.#", "#.#", "##."],
        'E' => ["###", "#..", "##.", "#..", "###"],
        'F' => ["###", "#..", "##.", "#..", "#.."],
        'G' => [".##", "#..", "#.#", "#.#", ".#."],
        'H' => ["#.#", "#.#", "###", "#.#", "#.#"],
        'I' => ["###", ".#.", ".#.", ".#.", "###"],
        'J' => ["..#", "..#", "..#", "#.#", ".#."],
        'K' => ["#.#", "#.#", "##.", "#.#", "#.#"],
        'L' => ["#..", "#..", "#..", "#..", "###"],
        'M' => ["#.#", "###", "#.#", "#.#", "#.#"],
        'N' => ["#.#", "###", "###", "###", "#.#"],
        'O' => [".#.", "#.#", "#.#", "#.#", ".#."],
        'P' => ["##.", "#.#", "##.", "#..", "#.."],
        'Q' => [".#.", "#.#", "#.#", "##.", ".##"],
        'R' => ["##.", "#.#", "##.", "#.#", "#.#"],
        'S' => [".##", "#..", ".#.", "..#", "##."],
        'T' => ["###", ".#.", ".#.", ".#.", ".#."],
        'U' => ["#.#", "#.#", "#.#", "#.#", "###"],
        'V' => ["#.#", "#.#", "#.#", "#.#", ".#."],
        'W' => ["#.#", "#.#", "#.#", "###", "#.#"],
        'X' => ["#.#", "#.#", ".#.", "#.#", "#.#"],
        'Y' => ["#.#", "#.#", ".#.", ".#.", ".#."],
        'Z' => ["###", "..#", ".#.", "#..", "###"],
        '0' => ["###", "#.#", "#.#", "#.#", "###"],
        '1' => [".#.", "##.", ".#.", ".#.", "###"],
        '2' => ["##.", "..#", ".#.", "#..", "###"],
        '3' => ["##.", "..#", ".#.", "..#", "##."],
        '4' => ["#.#", "#.#", "###", "..#", "..#"],
        '5' => ["###", "#..", "##.", "..#", "##."],
        '6' => [".##", "#..", "##.", "#.#", ".#."],
        '7' => ["###", "..#", ".#.", ".#.", ".#."],
        '8' => [".#.", "#.#", ".#.", "#.#", ".#."],
        '9' => [".#.", "#.#", ".##", "..#", "##."],
        '.' => ["...", "...", "...", "...", ".#."],
        ',' => ["...", "...", "...", ".#.", "#.."],
        ':' => ["...", ".#.", "...", ".#.", "..."],
        ';' => ["...", ".#.", "...", ".#.", "#.."],
        '!' => [".#.", ".#.", ".#.", "...", ".#."],
        '?' => ["##.", "..#", ".#.", "...", ".#."],
        '-' => ["...", "...", "###", "...", "..."],
        '_' => ["...", "...", "...", "...", "###"],
        '/' => ["..#", "..#", ".#.", "#..", "#.."],
        '\\' => ["#..", "#..", ".#.", "..#", "..#"],
        '(' => ["..#", ".#.", ".#.", ".#.", "..#"],
        ')' => ["#..", ".#.", ".#.", ".#.", "#.."],
        '[' => [".##", ".#.", ".#.", ".#.", ".##"],
        ']' => ["##.", ".#.", ".#.", ".#.", "##."],
        '+' => ["...", ".#.", "###", ".#.", "..."],
        '=' => ["...", "###", "...", "###", "..."],
        '%' => ["#.#", "..#", ".#.", "#..", "#.#"],
        '@' => [".#.", "#.#", "#.#", "#..", ".##"],
        '#' => ["#.#", "###", "#.#", "###", "#.#"],
        '*' => ["#.#", ".#.", "#.#", "...", "..."],
        '\'' => [".#.", ".#.", "...", "...", "..."],
        '"' => ["#.#", "#.#", "...", "...", "..."],
        '<' => ["..#", ".#.", "#..", ".#.", "..#"],
        '>' => ["#..", ".#.", "..#", ".#.", "#.."],
        '|' => [".#.", ".#.", ".#.", ".#.", ".#."],
        '&' => [".#.", "#.#", ".#.", "#.#", ".##"],
        '$' => [".##", "##.", ".#.", ".##", "##."],
        '~' => ["...", ".##", "##.", "...", "..."],
        '`' => [".#.", ".#.", "..#", "...", "..."],
        '^' => [".#.", "#.#", "...", "...", "..."],
        '{' => ["..#", ".#.", "##.", ".#.", "..#"],
        '}' => ["#..", ".#.", ".##", ".#.", "#.."],
        ' ' => ["...", "...", "...", "...", "..."],
        _ => ["###", "#.#", "#.#", "#.#", "###"],
    }
}

// ------------------------------------------------------- window present

#[repr(C)]
struct NativeWindowBuffer {
    width: i32,
    height: i32,
    stride: i32,
    format: i32,
    bits: *mut std::ffi::c_void,
    reserved: [u32; 6],
}

#[link(name = "android")]
unsafe extern "C" {
    fn ANativeWindow_lock(
        window: *mut std::ffi::c_void,
        buffer: *mut NativeWindowBuffer,
        dirty: *mut std::ffi::c_void,
    ) -> i32;
    fn ANativeWindow_unlockAndPost(window: *mut std::ffi::c_void) -> i32;
    fn ANativeWindow_setBuffersGeometry(
        window: *mut std::ffi::c_void,
        width: i32,
        height: i32,
        format: i32,
    ) -> i32;
    fn ANativeWindow_getWidth(window: *mut std::ffi::c_void) -> i32;
    fn ANativeWindow_getHeight(window: *mut std::ffi::c_void) -> i32;
}

const WINDOW_FORMAT_RGBA_8888: i32 = 1;

fn window_size(app: &AndroidApp) -> Option<(i32, i32)> {
    let window = app.native_window()?;
    let ptr = window.ptr().as_ptr().cast::<std::ffi::c_void>();
    // SAFETY: ptr is the live ANativeWindow android-activity owns.
    let (w, h) = unsafe { (ANativeWindow_getWidth(ptr), ANativeWindow_getHeight(ptr)) };
    if w > 0 && h > 0 {
        Some((w, h))
    } else {
        None
    }
}

fn present(app: &AndroidApp, canvas: &Canvas) -> bool {
    let Some(window) = app.native_window() else {
        return false;
    };
    let ptr = window.ptr().as_ptr().cast::<std::ffi::c_void>();
    // SAFETY: ptr is the live ANativeWindow; geometry is set before lock,
    // the locked buffer is only written inside its stride/height, and it
    // is always unlocked before returning.
    unsafe {
        ANativeWindow_setBuffersGeometry(ptr, 0, 0, WINDOW_FORMAT_RGBA_8888);
        let mut buffer = NativeWindowBuffer {
            width: 0,
            height: 0,
            stride: 0,
            format: 0,
            bits: std::ptr::null_mut(),
            reserved: [0; 6],
        };
        if ANativeWindow_lock(ptr, &mut buffer, std::ptr::null_mut()) != 0 || buffer.bits.is_null() {
            return false;
        }
        let w = buffer.width.min(canvas.w);
        let h = buffer.height.min(canvas.h);
        if buffer.format == 4 {
            // RGB_565 fallback if the device refused RGBA_8888.
            let dst = buffer.bits.cast::<u16>();
            for y in 0..h {
                for x in 0..w {
                    let p = canvas.px[(y * canvas.w + x) as usize];
                    let r = ((p >> 19) & 0x1F) as u16;
                    let g = ((p >> 10) & 0x3F) as u16;
                    let b = ((p >> 3) & 0x1F) as u16;
                    *dst.add((y * buffer.stride + x) as usize) = (r << 11) | (g << 5) | b;
                }
            }
        } else {
            let dst = buffer.bits.cast::<u32>();
            for y in 0..h {
                for x in 0..w {
                    let p = canvas.px[(y * canvas.w + x) as usize];
                    // RGBA_8888 memory order is R,G,B,A bytes.
                    let rgba = ((p & 0xFF) << 16) | (p & 0xFF00) | ((p >> 16) & 0xFF) | 0xFF00_0000;
                    *dst.add((y * buffer.stride + x) as usize) = rgba;
                }
            }
        }
        ANativeWindow_unlockAndPost(ptr) == 0
    }
}

// ------------------------------------------------------------ persistence

fn read_kv(path: &Path) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    if let Ok(text) = fs::read_to_string(path) {
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('=') {
                map.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    map
}

fn write_kv(path: &Path, map: &BTreeMap<String, String>) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut text = String::new();
    for (k, v) in map {
        text.push_str(&format!("{k}={v}\n"));
    }
    let _ = fs::write(path, text);
}

#[derive(Clone, Copy, PartialEq)]
enum SettingKind {
    Toggle,
    Range(i32, i32, i32), // min, max, step
    Choice(&'static [&'static str]),
    Action,
}

struct SettingDef {
    key: &'static str,
    tab: usize, // 0 Video, 1 Control, 2 Game, 3 Launcher, 4 Experimental
    title: &'static str,
    desc: &'static str,
    kind: SettingKind,
    default: &'static str,
}

/// Settings traced from the reference string resources
/// (setting_*_title/_desc). Deleted-feature settings are
/// absent on purpose (PRD deletions); renderer/driver entries are the
/// Horizon Vulkan/GLES adaptation. Items whose effect needs an in-game
/// engine hook are stored and listed as not-yet-applied in
/// MENU-INVENTORY.md, never silently dropped.
const SETTINGS: &[SettingDef] = &[
    // Video
    SettingDef { key: "renderer", tab: 0, title: "Renderer", desc: "Graphics backend for the game", kind: SettingKind::Choice(&["Auto (Vulkan, then GLES)", "Vulkan", "GLES"]), default: "0" },
    SettingDef { key: "resolution_scaler", tab: 0, title: "Resolution Scaling", desc: "Adjusts the game resolution, native is 100%", kind: SettingKind::Range(25, 100, 5), default: "100" },
    SettingDef { key: "force_vsync", tab: 0, title: "Force V-Sync", desc: "Force vertical sync in game", kind: SettingKind::Toggle, default: "0" },
    SettingDef { key: "ignore_notch", tab: 0, title: "Fullscreen Mode", desc: "Ignore the notch and extend to full screen", kind: SettingKind::Toggle, default: "1" },
    SettingDef { key: "sustained_performance", tab: 0, title: "Enable Sustained Performance Mode", desc: "Sustained performance hint for the device", kind: SettingKind::Toggle, default: "0" },
    SettingDef { key: "limit_overheating", tab: 0, title: "Prevent overheating throttling", desc: "Limit peak performance to prevent overheating throttling", kind: SettingKind::Toggle, default: "0" },
    SettingDef { key: "force_big_core", tab: 0, title: "Force Renderer to Run on Big Core", desc: "Forces the rendering thread onto the highest frequency core", kind: SettingKind::Toggle, default: "0" },
    SettingDef { key: "shader_dump", tab: 0, title: "Enable Shader Output", desc: "Logs converted shaders to a log file", kind: SettingKind::Toggle, default: "0" },
    SettingDef { key: "render_distance", tab: 0, title: "Render Distance", desc: "Chunks sent to the game at launch", kind: SettingKind::Range(2, 32, 1), default: "12" },
    // Control
    SettingDef { key: "button_scale", tab: 1, title: "Control Layout Scaling", desc: "If the buttons are too small, you can enlarge them", kind: SettingKind::Range(50, 200, 5), default: "100" },
    SettingDef { key: "button_allcaps", tab: 1, title: "Use All Caps in Button Labels", desc: "Disable this if you want lowercase letters in the control layout", kind: SettingKind::Toggle, default: "1" },
    SettingDef { key: "mouse_speed", tab: 1, title: "Virtual Mouse Speed", desc: "Modify the movement speed of the virtual mouse", kind: SettingKind::Range(10, 300, 10), default: "100" },
    SettingDef { key: "mouse_scale", tab: 1, title: "Virtual Mouse Scale", desc: "Modify the size of the virtual mouse", kind: SettingKind::Range(50, 200, 5), default: "100" },
    SettingDef { key: "mouse_start", tab: 1, title: "Show Virtual Mouse by Default", desc: "The virtual mouse will appear on game start", kind: SettingKind::Toggle, default: "0" },
    SettingDef { key: "custom_mouse", tab: 1, title: "Custom Virtual Mouse", desc: "Add your favorite virtual mouse icons and use them", kind: SettingKind::Action, default: "" },
    SettingDef { key: "enable_gyro", tab: 1, title: "Enable Gyroscope Control", desc: "Rotate the camera in-game by rotating your device", kind: SettingKind::Toggle, default: "0" },
    SettingDef { key: "gyro_sensitivity", tab: 1, title: "Gyroscope Control Sensitivity", desc: "Adjust the sensitivity of gyroscope control", kind: SettingKind::Range(10, 300, 10), default: "100" },
    SettingDef { key: "gyro_invert_x", tab: 1, title: "Invert X Axis", desc: "Invert the horizontal axis", kind: SettingKind::Toggle, default: "0" },
    SettingDef { key: "gyro_invert_y", tab: 1, title: "Invert Y Axis", desc: "Invert the vertical axis", kind: SettingKind::Toggle, default: "0" },
    SettingDef { key: "gyro_smoothing", tab: 1, title: "Enable Gyroscope Smoothing", desc: "Reduces jitter but increases latency", kind: SettingKind::Toggle, default: "0" },
    SettingDef { key: "gyro_sample_rate", tab: 1, title: "Gyroscope Sample Rate", desc: "Increase if you experience performance issues with gyroscope control", kind: SettingKind::Range(10, 200, 10), default: "60" },
    SettingDef { key: "deadzone_scale", tab: 1, title: "Joystick Deadzone Scale", desc: "Increase this option if the joystick drifts", kind: SettingKind::Range(0, 100, 5), default: "10" },
    SettingDef { key: "disable_gestures", tab: 1, title: "Disable Gestures", desc: "Disable long press to break blocks, tap to place blocks", kind: SettingKind::Toggle, default: "0" },
    SettingDef { key: "disable_swap_hand", tab: 1, title: "Disable Double Tap to Swap Items", desc: "Disable double tapping an item in the hotbar to swap it with the off-hand item", kind: SettingKind::Toggle, default: "0" },
    SettingDef { key: "longpress_trigger", tab: 1, title: "Long Press Trigger Delay", desc: "Delay for long press actions like breaking blocks or dropping items (ms)", kind: SettingKind::Range(100, 1000, 50), default: "400" },
    SettingDef { key: "force_gui_input", tab: 1, title: "Force GUI Touch Input", desc: "Force touch input in game menus", kind: SettingKind::Toggle, default: "0" },
    SettingDef { key: "remap_controller", tab: 1, title: "Remap Controller Buttons", desc: "Modify the keyboard keys bound to each controller button", kind: SettingKind::Action, default: "" },
    SettingDef { key: "wipe_controller", tab: 1, title: "Reset Controller Mapping", desc: "Allows you to remap controller buttons", kind: SettingKind::Action, default: "" },
    SettingDef { key: "touch_vibrate", tab: 1, title: "Touch Vibration Duration", desc: "Vibration duration for touch controls (ms)", kind: SettingKind::Range(0, 200, 10), default: "0" },
    // Game
    SettingDef { key: "version_isolation", tab: 2, title: "Version Isolation", desc: "Isolate this version's game folder", kind: SettingKind::Toggle, default: "1" },
    SettingDef { key: "check_libraries", tab: 2, title: "Check Libraries After Download", desc: "Force checking libraries when the hash is available", kind: SettingKind::Toggle, default: "1" },
    SettingDef { key: "verify_manifest", tab: 2, title: "Game Version List Check", desc: "Check the game version list and libraries", kind: SettingKind::Toggle, default: "1" },
    SettingDef { key: "set_game_language", tab: 2, title: "Auto Set Game Language", desc: "Automatically set the game language when the game starts", kind: SettingKind::Toggle, default: "0" },
    SettingDef { key: "game_language", tab: 2, title: "Set Game Language", desc: "Language applied to the game", kind: SettingKind::Choice(&["Follow System Language", "English", "Bahasa Indonesia", "Japanese"]), default: "0" },
    SettingDef { key: "override_game_language", tab: 2, title: "Override Game Language", desc: "Force the language set in the launcher", kind: SettingKind::Toggle, default: "0" },
    SettingDef { key: "custom_info", tab: 2, title: "Custom Info", desc: "Shown in the game main menu corner and F3 screen", kind: SettingKind::Action, default: "" },
    SettingDef { key: "quit_launcher", tab: 2, title: "Quit Launcher", desc: "Quit the launcher when the game starts", kind: SettingKind::Toggle, default: "0" },
    SettingDef { key: "enable_log_output", tab: 2, title: "Open Log Output When Launching Game", desc: "Enable the log output interface when the game starts", kind: SettingKind::Toggle, default: "0" },
    SettingDef { key: "download_source", tab: 2, title: "Game Download Source", desc: "Choose a mirror download source instead of the official source", kind: SettingKind::Choice(&["Official", "Mirror"]), default: "0" },
    SettingDef { key: "max_download_threads", tab: 2, title: "Max Download Threads", desc: "Maximum concurrent downloads; 64 threads are sufficient", kind: SettingKind::Range(1, 64, 1), default: "16" },
    SettingDef { key: "resource_full_name", tab: 2, title: "Resource Full Name Prefix", desc: "Add the full resource name as a prefix to the custom file name", kind: SettingKind::Toggle, default: "0" },
    SettingDef { key: "resource_image_cache", tab: 2, title: "Cache resource images", desc: "Cache cover images and screenshots for faster loading", kind: SettingKind::Toggle, default: "1" },
    SettingDef { key: "worker_threads", tab: 2, title: "Worker Threads", desc: "Background worker pool size for the game", kind: SettingKind::Range(1, 16, 1), default: "6" },
    // Launcher
    SettingDef { key: "launcher_theme", tab: 3, title: "Launcher Theme", desc: "Dark, light, or follow the system theme", kind: SettingKind::Choice(&["Dark Mode", "Light Mode", "Follow System Theme"]), default: "0" },
    SettingDef { key: "page_opacity", tab: 3, title: "Page Opacity", desc: "Set the opacity of the main pages in the launcher", kind: SettingKind::Range(30, 100, 5), default: "100" },
    SettingDef { key: "animation", tab: 3, title: "Enable Animations", desc: "Play animations when switching interfaces", kind: SettingKind::Toggle, default: "1" },
    SettingDef { key: "animation_speed", tab: 3, title: "Animation Speed", desc: "Set the speed of animations in the launcher", kind: SettingKind::Range(25, 300, 25), default: "100" },
    SettingDef { key: "launcher_language", tab: 3, title: "Language", desc: "Launcher interface language", kind: SettingKind::Choice(&["English", "Bahasa Indonesia"]), default: "0" },
    SettingDef { key: "custom_background", tab: 3, title: "Custom Launcher Background Image", desc: "Add background images for different interfaces", kind: SettingKind::Action, default: "" },
    SettingDef { key: "launcher_ignore_notch", tab: 3, title: "Fullscreen Mode (Non-Game)", desc: "On non-game interfaces, ignore the notch", kind: SettingKind::Toggle, default: "1" },
    SettingDef { key: "accept_prerelease", tab: 3, title: "Receive Pre-release Updates", desc: "Whether the launcher can receive pre-release updates", kind: SettingKind::Toggle, default: "0" },
    SettingDef { key: "check_updates", tab: 3, title: "Check for Updates", desc: "Get and update to the latest version", kind: SettingKind::Action, default: "" },
    SettingDef { key: "clear_cache", tab: 3, title: "Clear Cache", desc: "Check and clean up the app's cache files", kind: SettingKind::Action, default: "" },
    SettingDef { key: "allow_notifications", tab: 3, title: "Allow Notifications", desc: "Re-request notification permissions for background downloads", kind: SettingKind::Action, default: "" },
    // Experimental
    SettingDef { key: "game_menu_alpha", tab: 4, title: "Floating Window Opacity", desc: "Set the opacity of the game menu floating window", kind: SettingKind::Range(10, 100, 5), default: "90" },
    SettingDef { key: "game_menu_location", tab: 4, title: "Game Menu Floating Window Initial Position", desc: "Where the floating game menu starts", kind: SettingKind::Choice(&["Top Left", "Top Center", "Top Right", "Bottom Left", "Bottom Center", "Bottom Right", "Center"]), default: "0" },
    SettingDef { key: "game_menu_show_fps", tab: 4, title: "Show real-time FPS", desc: "Show real-time FPS on the game menu floating window", kind: SettingKind::Toggle, default: "0" },
    SettingDef { key: "game_menu_show_memory", tab: 4, title: "Real-time Memory Info Display", desc: "Show real-time memory information on the floating window", kind: SettingKind::Toggle, default: "0" },
    SettingDef { key: "game_menu_memory_text", tab: 4, title: "Memory Info Prefix Text", desc: "Customize this prefix text", kind: SettingKind::Action, default: "" },
    SettingDef { key: "game_menu_refresh", tab: 4, title: "Information Refresh Rate", desc: "Refresh rate of floating window information (ms)", kind: SettingKind::Range(100, 5000, 100), default: "1000" },
    SettingDef { key: "use_surface_view", tab: 4, title: "Use Alternative Surface Rendering", desc: "May help improve performance on GPU-limited devices", kind: SettingKind::Toggle, default: "0" },
    SettingDef { key: "experimental_patches", tab: 4, title: "Experimental Patches", desc: "Optional experimental behaviour patches", kind: SettingKind::Toggle, default: "0" },
];

const SETTING_TABS: [&str; 5] = [
    "Video Settings",
    "Control settings",
    "Game Settings",
    "Launcher Settings",
    "Experimental Settings",
];

// ---------------------------------------------------------------- accounts
//
// Account storage and sign-in flows are owned by src/account.rs: public
// account data in internal/accounts/accounts.json and tokens sealed in
// internal storage. This module only renders the reference account
// screens and runs those blocking calls on worker threads.

fn esc(s: &str) -> String {
    s.replace('%', "%25").replace('\t', "%09").replace('\n', "%0A")
}
fn unesc(s: &str) -> String {
    s.replace("%09", "\t").replace("%0A", "\n").replace("%25", "%")
}

fn load_accounts(internal: &Path) -> (Vec<Account>, usize) {
    match AccountStore::open(internal) {
        Ok(store) => {
            let accounts = store.accounts().to_vec();
            let selected = store
                .selected()
                .and_then(|sel| accounts.iter().position(|a| a.id() == sel.id()))
                .unwrap_or(0);
            (accounts, selected)
        }
        Err(_) => (Vec::new(), 0),
    }
}

fn account_kind_label(kind: AccountKind) -> &'static str {
    match kind {
        AccountKind::Microsoft => "Microsoft Account",
        AccountKind::ElyBy => "Ely.by Account",
        AccountKind::Offline => "Offline Account",
    }
}

enum AuthMsg {
    Status(String),
    DeviceCode { user_code: String, url: String },
    Done(Account),
    ElyTwoFactor,
    Failed(String),
}

enum GameDownloadMsg {
    Progress(download::Progress),
    Done,
    Failed(String),
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(30))
        .build()
}

fn http_json(resp: Result<ureq::Response, ureq::Error>) -> Result<serde_json::Value, String> {
    match resp {
        Ok(r) => {
            let text = r.into_string().map_err(|e| e.to_string())?;
            serde_json::from_str(&text).map_err(|e| format!("bad JSON response: {e}"))
        }
        Err(ureq::Error::Status(code, r)) => {
            let text = r.into_string().unwrap_or_default();
            let detail = serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|v| {
                    v.get("error_description")
                        .or_else(|| v.get("errorMessage"))
                        .or_else(|| v.get("error"))
                        .and_then(|e| e.as_str().map(str::to_string))
                })
                .unwrap_or_else(|| text.chars().take(160).collect());
            Err(format!("HTTP {code}: {detail}"))
        }
        Err(e) => Err(e.to_string()),
    }
}

fn str_field<'a>(v: &'a serde_json::Value, key: &str) -> Result<&'a str, String> {
    v.get(key)
        .and_then(|x| x.as_str())
        .ok_or_else(|| format!("response is missing {key}"))
}

fn microsoft_login(
    internal: PathBuf,
    client_id: String,
    cancel: Arc<AtomicBool>,
    tx: Sender<AuthMsg>,
) {
    let _ = tx.send(AuthMsg::Status("Start Login!".into()));
    let result = (|| -> Result<Account, String> {
        let code = crate::account::begin_microsoft_sign_in(&client_id)?;
        let _ = tx.send(AuthMsg::DeviceCode {
            user_code: code.user_code.clone(),
            url: code.verification_uri.clone(),
        });
        let mut store = AccountStore::open(&internal)?;
        let progress_tx = tx.clone();
        store.sign_in_microsoft(
            &client_id,
            &code,
            &|| cancel.load(Ordering::Relaxed),
            &|stage| {
                let _ = progress_tx.send(AuthMsg::Status(stage.to_string()));
            },
        )
    })();
    match result {
        Ok(account) => {
            let _ = tx.send(AuthMsg::Done(account));
        }
        Err(e) => {
            let _ = tx.send(AuthMsg::Failed(e));
        }
    }
}

fn elyby_login(
    internal: PathBuf,
    username: String,
    password: String,
    totp: Option<String>,
    tx: Sender<AuthMsg>,
) {
    let _ = tx.send(AuthMsg::Status("Login".into()));
    let result = AccountStore::open(&internal)
        .map_err(ElyError::Failed)
        .and_then(|mut store| {
            store.sign_in_elyby(&username, &password, totp.as_deref())
        });
    match result {
        Ok(account) => {
            let _ = tx.send(AuthMsg::Done(account));
        }
        Err(ElyError::TwoFactorRequired) => {
            let _ = tx.send(AuthMsg::ElyTwoFactor);
        }
        Err(e) => {
            let _ = tx.send(AuthMsg::Failed(format!(
                "An error occurred during login:\n{}",
                e.message()
            )));
        }
    }
}

// --------------------------------------------------------- control layout

/// One touch button, mirroring the reference control-layout fields
/// (name, keycodes, size, opacity, colours, corner radius, stroke,
/// toggle/swipeable/passthrough/forward-lock/finger-tracking,
/// in-game/in-menu visibility). Positions are normalized 0..1.
#[derive(Clone)]
struct ControlButton {
    name: String,
    keycodes: [i32; 4],
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    opacity: f32,
    corner: f32,
    stroke_width: f32,
    toggle: bool,
    swipeable: bool,
    passthru: bool,
    forward_lock: bool,
    finger_tracking: bool,
    in_game: bool,
    in_menu: bool,
    orientation: usize, // 0 Free, 1 Up, 2 Down, 3 Left, 4 Right
}

impl ControlButton {
    fn new(name: &str, key: i32, x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            name: name.into(),
            keycodes: [key, 0, 0, 0],
            x,
            y,
            w,
            h,
            opacity: 1.0,
            corner: 0.0,
            stroke_width: 0.0,
            toggle: false,
            swipeable: false,
            passthru: false,
            forward_lock: false,
            finger_tracking: false,
            in_game: true,
            in_menu: true,
            orientation: 0,
        }
    }
}

/// The reference default layout (assets/default.json in the reference
/// APK: 24 buttons, version 8), positions normalized from its dynamic
/// expressions. Special keycodes: -1 Input, -2 GUI, -3 PRI (left click),
/// -4 SEC (right click), -5 Mouse. GLFW keycodes for the rest.
fn default_controls() -> Vec<ControlButton> {
    let mut v = vec![
        ControlButton::new("Input", -1, 0.00, 0.00, 0.10, 0.06),
        ControlButton::new("GUI", -2, 0.80, 0.00, 0.10, 0.06),
        ControlButton::new("PRI", -3, 0.81, 0.56, 0.09, 0.10),
        ControlButton::new("SEC", -4, 0.91, 0.56, 0.09, 0.10),
        ControlButton::new("Mouse", -5, 0.90, 0.00, 0.10, 0.06),
        ControlButton::new("F3", 292, 0.10, 0.00, 0.10, 0.06),
        ControlButton::new("T", 84, 0.10, 0.12, 0.10, 0.06),
        ControlButton::new("F5", 294, 0.20, 0.12, 0.10, 0.06),
        ControlButton::new("TAB", 258, 0.00, 0.12, 0.10, 0.06),
        ControlButton::new("W", 87, 0.06, 0.62, 0.06, 0.10),
        ControlButton::new("S", 83, 0.06, 0.82, 0.06, 0.10),
        ControlButton::new("D", 68, 0.12, 0.72, 0.06, 0.10),
        ControlButton::new("", 0, 0.06, 0.72, 0.06, 0.10),
        ControlButton::new("JUMP", 32, 0.91, 0.76, 0.09, 0.10),
        ControlButton::new("ESC", 256, 0.00, 0.06, 0.10, 0.06),
        ControlButton::new("A", 65, 0.00, 0.72, 0.06, 0.10),
        ControlButton::new("SNEAK", 340, 0.81, 0.76, 0.09, 0.10),
        ControlButton::new("E", 69, 0.20, 0.00, 0.05, 0.08),
        ControlButton::new("Ctrl", 341, 0.20, 0.06, 0.10, 0.06),
        ControlButton::new("Alt", 342, 0.30, 0.06, 0.10, 0.06),
    ];
    // Diagonal movement buttons carry two keycodes (W+A, W+D, S+D, S+A).
    for (name, k1, k2, x, y) in [
        ("WA", 65, 87, 0.00, 0.62),
        ("WD", 87, 68, 0.12, 0.62),
        ("SD", 68, 83, 0.12, 0.82),
        ("SA", 83, 65, 0.00, 0.82),
    ] {
        let mut b = ControlButton::new(name, k1, x, y, 0.06, 0.10);
        b.keycodes[1] = k2;
        b.swipeable = true;
        b.in_menu = false;
        v.push(b);
    }
    for b in v.iter_mut() {
        if ["W", "A", "S", "D", ""].contains(&b.name.as_str()) {
            b.swipeable = true;
            b.in_menu = false;
        }
        if b.name == "E" {
            b.in_menu = false;
        }
    }
    v
}

fn save_controls(path: &Path, buttons: &[ControlButton]) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut text = String::from("version=8\n");
    for b in buttons {
        text.push_str(&format!(
            "{}\t{},{},{},{}\t{:.4},{:.4},{:.4},{:.4}\t{:.2},{:.2},{:.2}\t{},{},{},{},{},{},{},{}\n",
            esc(&b.name),
            b.keycodes[0], b.keycodes[1], b.keycodes[2], b.keycodes[3],
            b.x, b.y, b.w, b.h,
            b.opacity, b.corner, b.stroke_width,
            b.toggle as u8, b.swipeable as u8, b.passthru as u8,
            b.forward_lock as u8, b.finger_tracking as u8,
            b.in_game as u8, b.in_menu as u8,
            // 8th flag: orientation (0 Free, 1 Up, 2 Down, 3 Left,
            // 4 Right). load_controls reads it from flags[7]; the
            // orientation= line below stays for older layout files.
            b.orientation,
        ));
        text.push_str(&format!("orientation={}\n", b.orientation));
    }
    let _ = fs::write(path, text);
}

fn load_controls(path: &Path) -> Vec<ControlButton> {
    let Ok(text) = fs::read_to_string(path) else {
        return default_controls();
    };
    let mut out: Vec<ControlButton> = Vec::new();
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("orientation=") {
            if let Some(last) = out.last_mut() {
                last.orientation = v.parse().unwrap_or(0);
            }
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 5 {
            continue;
        }
        let keys: Vec<i32> = f[1].split(',').filter_map(|s| s.parse().ok()).collect();
        let geom: Vec<f32> = f[2].split(',').filter_map(|s| s.parse().ok()).collect();
        let style: Vec<f32> = f[3].split(',').filter_map(|s| s.parse().ok()).collect();
        let flags: Vec<u8> = f[4].split(',').filter_map(|s| s.parse().ok()).collect();
        if keys.len() < 4 || geom.len() < 4 || style.len() < 3 || flags.len() < 7 {
            continue;
        }
        out.push(ControlButton {
            name: unesc(f[0]),
            keycodes: [keys[0], keys[1], keys[2], keys[3]],
            x: geom[0],
            y: geom[1],
            w: geom[2],
            h: geom[3],
            opacity: style[0],
            corner: style[1],
            stroke_width: style[2],
            toggle: flags[0] != 0,
            swipeable: flags[1] != 0,
            passthru: flags[2] != 0,
            forward_lock: flags[3] != 0,
            finger_tracking: flags[4] != 0,
            in_game: flags[5] != 0,
            in_menu: flags[6] != 0,
            // flags[7] is orientation in current files; older files
            // have only 7 flags and set it via the orientation= line.
            orientation: flags.get(7).copied().unwrap_or(0) as usize,
        });
    }
    if out.is_empty() {
        default_controls()
    } else {
        out
    }
}

fn keycode_name(code: i32) -> String {
    match code {
        -1 => "Keyboard".into(),
        -2 => "Main Menu".into(),
        -3 => "Left Click".into(),
        -4 => "Right Click".into(),
        -5 => "Mouse".into(),
        0 => "Unspecified".into(),
        32 => "Space".into(),
        256 => "Esc".into(),
        258 => "Tab".into(),
        340 => "Left Shift".into(),
        341 => "Left Ctrl".into(),
        342 => "Left Alt".into(),
        344 => "Right Shift".into(),
        345 => "Right Ctrl".into(),
        346 => "Right Alt".into(),
        290..=301 => format!("F{}", code - 289),
        48..=57 => ((code as u8) as char).to_string(),
        65..=90 => ((code as u8) as char).to_string(),
        _ => format!("Key {code}"),
    }
}

// --------------------------------------------------------------- downloads

#[derive(Clone)]
struct DownloadItem {
    id: String,
    title: String,
    author: String,
    downloads: u64,
    description: String,
}

enum DownloadMsg {
    Results(Vec<DownloadItem>),
    Progress(String),
    Done(String),
    Failed(String),
}

/// Resource-pack / shader-pack / world search on Modrinth (one of the
/// reference's search platforms). Mod and modpack tabs are PRD-deleted
/// so they are not built.
fn modrinth_search(kind: &'static str, query: String, tx: Sender<DownloadMsg>) {
    if kind == "world" {
        let _ = tx.send(DownloadMsg::Failed(
            "World search needs a world platform account/API key, which is not configured. Use Install from local with a world .zip in input/.".into(),
        ));
        return;
    }
    let project_type = match kind {
        "resourcepack" => "resourcepack",
        _ => "shader",
    };
    let facets = format!("[[\"project_type:{project_type}\"]]");
    let url = format!(
        "https://api.modrinth.com/v2/search?query={}&facets={}&limit=30&index=relevance",
        url_encode(&query),
        url_encode(&facets)
    );
    let result = http_json(
        agent()
            .get(&url)
            .set("User-Agent", "Minecraft launcher (personal use)")
            .call(),
    );
    match result {
        Ok(v) => {
            let mut items = Vec::new();
            if let Some(hits) = v.get("hits").and_then(|h| h.as_array()) {
                for hit in hits {
                    items.push(DownloadItem {
                        id: hit.get("project_id").and_then(|x| x.as_str()).unwrap_or_default().into(),
                        title: hit.get("title").and_then(|x| x.as_str()).unwrap_or_default().into(),
                        author: hit.get("author").and_then(|x| x.as_str()).unwrap_or_default().into(),
                        downloads: hit.get("downloads").and_then(|x| x.as_u64()).unwrap_or(0),
                        description: hit
                            .get("description")
                            .and_then(|x| x.as_str())
                            .unwrap_or_default()
                            .chars()
                            .take(120)
                            .collect(),
                    });
                }
            }
            let _ = tx.send(DownloadMsg::Results(items));
        }
        Err(e) => {
            let _ = tx.send(DownloadMsg::Failed(format!("Failed to search for resources!\n{e}")));
        }
    }
}

fn modrinth_install(item: DownloadItem, dest_dir: PathBuf, tx: Sender<DownloadMsg>) {
    let run = |tx: &Sender<DownloadMsg>| -> Result<String, String> {
        let _ = tx.send(DownloadMsg::Progress(format!("Downloading {}", item.title)));
        let versions = http_json(
            agent()
                .get(&format!("https://api.modrinth.com/v2/project/{}/version", item.id))
                .set("User-Agent", "Minecraft launcher (personal use)")
                .call(),
        )?;
        let file = versions
            .as_array()
            .and_then(|a| a.first())
            .and_then(|v| v.get("files"))
            .and_then(|f| f.as_array())
            .and_then(|f| f.iter().find(|x| x.get("primary").and_then(|p| p.as_bool()).unwrap_or(false)).or_else(|| f.first()))
            .cloned()
            .ok_or("No downloadable file found for this project")?;
        let url = str_field(&file, "url")?.to_string();
        let filename = str_field(&file, "filename")?.to_string();
        let safe = filename.replace(['/', '\\'], "_");
        fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;
        let dest = dest_dir.join(&safe);
        let resp = agent()
            .get(&url)
            .set("User-Agent", "Minecraft launcher (personal use)")
            .call()
            .map_err(|e| e.to_string())?;
        let total = resp
            .header("Content-Length")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        let mut reader = resp.into_reader();
        let mut out = fs::File::create(&dest).map_err(|e| e.to_string())?;
        let mut buf = [0u8; 64 * 1024];
        let mut done: u64 = 0;
        loop {
            let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            done += n as u64;
            if total > 0 {
                let _ = tx.send(DownloadMsg::Progress(format!(
                    "Downloading resource file ({:.2}MB / {:.2}MB)",
                    done as f64 / 1_048_576.0,
                    total as f64 / 1_048_576.0
                )));
            }
        }
        Ok(format!("Downloaded {safe} to {}", dest.display()))
    };
    match run(&tx) {
        Ok(msg) => {
            let _ = tx.send(DownloadMsg::Done(msg));
        }
        Err(e) => {
            let _ = tx.send(DownloadMsg::Failed(e));
        }
    }
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Minimal zip extraction (stored + deflate) for world downloads, with
/// path-traversal protection. No new dependency: flate2 is already in
/// the pinned graph through the engine.
fn unzip_to(zip_path: &Path, dest: &Path) -> Result<usize, String> {
    let data = fs::read(zip_path).map_err(|e| e.to_string())?;
    let mut count = 0usize;
    let mut pos = 0usize;
    while pos + 30 <= data.len() {
        let sig = u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap());
        if sig != 0x0403_4b50 {
            break;
        }
        let method = u16::from_le_bytes(data[pos + 8..pos + 10].try_into().unwrap());
        let comp_size = u32::from_le_bytes(data[pos + 18..pos + 22].try_into().unwrap()) as usize;
        let name_len = u16::from_le_bytes(data[pos + 26..pos + 28].try_into().unwrap()) as usize;
        let extra_len = u16::from_le_bytes(data[pos + 28..pos + 30].try_into().unwrap()) as usize;
        let name_start = pos + 30;
        let name = String::from_utf8_lossy(&data[name_start..name_start + name_len]).to_string();
        let body_start = name_start + name_len + extra_len;
        let body_end = body_start + comp_size;
        if body_end > data.len() {
            return Err("truncated zip entry".into());
        }
        pos = body_end;
        if name.ends_with('/') || name.contains("..") {
            continue;
        }
        let out_path = dest.join(&name);
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        match method {
            0 => fs::write(&out_path, &data[body_start..body_end]).map_err(|e| e.to_string())?,
            8 => {
                let mut decoder =
                    flate2::read::DeflateDecoder::new(&data[body_start..body_end]);
                let mut bytes = Vec::new();
                decoder.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
                fs::write(&out_path, bytes).map_err(|e| e.to_string())?;
            }
            _ => return Err(format!("unsupported zip method {method}")),
        }
        count += 1;
    }
    if count == 0 {
        Err("Unable to recognize file structure, automatic unpacking failed".into())
    } else {
        Ok(count)
    }
}

fn dir_size(path: &Path) -> u64 {
    let mut total = 0;
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                total += dir_size(&p);
            } else if let Ok(meta) = entry.metadata() {
                total += meta.len();
            }
        }
    }
    total
}

fn human_size(bytes: u64) -> String {
    if bytes >= 1_073_741_824 {
        format!("{:.2} GB", bytes as f64 / 1_073_741_824.0)
    } else if bytes >= 1_048_576 {
        format!("{:.2} MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

// --------------------------------------------------------------------- UI

#[derive(Clone, PartialEq)]
enum Screen {
    Home,
    Account,
    Settings,
    VersionList,
    VersionManager,
    VersionConfig,
    Download,
    GameDownload,
    Files,
    Hmods,
    ControlManager,
    ControlEditor,
    CustomBackground,
    CustomMouse,
    About,
    ControllerRemap,
    Logs,
}

#[derive(Clone)]
enum Action {
    None,
    Go(Screen),
    Back,
    Play,
    OpenDownload,
    OpenSettings,
    VersionRow,
    VersionManagerGear,
    AccountRow,
    AddMicrosoft,
    AddOffline,
    AddOtherServer,
    SelectAccount(usize),
    DeleteAccount(usize),
    SettingTab(usize),
    SettingToggle(usize),
    SettingStep(usize, i32),
    SettingChoice(usize),
    SettingAction(usize),
    #[allow(dead_code)]
    Scroll(i32),
    DownloadTab(usize),
    DownloadSearch,
    DownloadItem(usize),
    DownloadInstall(usize),
    DownloadLocal,
    CancelAuth,
    CancelGameDownload,
    ResumeGameDownload,
    ImportOwnFiles,
    CheckImport,
    OpenInputFolder,
    FileRoot(usize),
    FileOpen(usize),
    FileUp,
    FileCreateFolder,
    FileAdd,
    FileSearch,
    FileMultiToggle,
    FileSelectAll,
    FileDeleteSelected,
    FileRename(usize),
    FileDelete(usize),
    HmodToggle(usize),
    HmodDelete(usize),
    ControlLayoutRow(usize),
    ControlCreate,
    ControlImport,
    ControlSearch,
    ControlSetDefault(usize),
    ControlDelete(usize),
    ControlEditInfo(usize),
    EditorButton(usize),
    EditorAdd(&'static str),
    EditorSave,
    EditorSaveExit,
    EditorExport,
    EditorLoad,
    EditorExit,
    EditorSelectDefault,
    EditField(&'static str),
    BackgroundAdd,
    BackgroundSelect(usize),
    BackgroundReset,
    BackgroundTarget(usize),
    MouseAdd,
    MouseSelect(usize),
    AboutPage(usize),
    AboutLink(&'static str),
    RemapRow(usize),
    VersionShortcut(usize),
    VersionConfigField(&'static str),
    CheckNightly,
    DialogButton(usize),
    KeyboardKey(String),
    KeyboardClose,
    KeyboardConfirm,
    NoticeOk,
    ShareLogs,
    OpenMainDir,
}

#[derive(Clone, Copy, PartialEq)]
enum BtnStyle {
    Item,
    Primary,
    Danger,
    Tab,
    TabActive,
    #[allow(dead_code)]
    Plain,
}

struct Btn {
    rect: Rect,
    action: Action,
    #[allow(dead_code)]
    label: String,
}

struct Keyboard {
    title: String,
    value: String,
    mask: bool,
    target: KbTarget,
    shift: bool,
    caps: bool,
}

#[derive(Clone, PartialEq)]
enum KbTarget {
    OfflineName,
    ElyUser,
    ElyPass,
    ElyTotp,
    AzureId,
    SearchDownload,
    SearchFiles,
    SearchVersion,
    SearchControls,
    NewFolder,
    RenameFile(usize),
    CustomInfo,
    MemoryText,
    ControlName,
    #[allow(dead_code)]
    LayoutName,
    #[allow(dead_code)]
    LayoutAuthor,
    #[allow(dead_code)]
    LayoutDesc,
    #[allow(dead_code)]
    LayoutVersion,
}

struct Dialog {
    title: String,
    body: String,
    buttons: Vec<String>,
    on_button: Vec<Action>,
}

struct FileEntry {
    name: String,
    is_dir: bool,
    size: u64,
}

struct Menu {
    ctx: Context,
    screen: Screen,
    settings: BTreeMap<String, String>,
    accounts: Vec<Account>,
    selected_account: usize,
    buttons: Vec<Btn>,
    pressed: Option<usize>,
    scroll: i32,
    setting_tab: usize,
    download_tab: usize, // 0 resource pack, 1 world, 2 shader pack
    download_query: String,
    download_items: Vec<DownloadItem>,
    download_rx: Option<Receiver<DownloadMsg>>,
    auth_rx: Option<Receiver<AuthMsg>>,
    auth_status: String,
    device_code: Option<(String, String)>,
    ely_user: String,
    ely_password: String,
    auth_cancel: Option<Arc<AtomicBool>>,
    game_download_rx: Option<Receiver<GameDownloadMsg>>,
    game_download_cancel: Option<Arc<AtomicBool>>,
    game_progress: Option<download::Progress>,
    game_download_error: String,
    auto_launch_after_download: bool,
    restore_account_id: Option<String>,
    import_ready: bool,
    tick: u64,
    status: String,
    progress: Option<String>,
    dialog: Option<Dialog>,
    keyboard: Option<Keyboard>,
    notice: bool,
    // files
    file_root: usize, // 0 external, 1 game dir
    file_cwd: PathBuf,
    file_entries: Vec<FileEntry>,
    file_multi: bool,
    file_selected: Vec<bool>,
    file_query: String,
    // controls
    controls: Vec<ControlButton>,
    control_layouts: Vec<String>,
    control_query: String,
    editor_selected: Option<usize>,
    editor_drag: Option<usize>,
    editor_dirty: bool,
    // misc
    background_target: usize, // 0 main menu, 1 in-game
    background_image: Option<Image>,
    about_page: usize,
    remap_capture: Option<usize>,
    controller_map: BTreeMap<String, String>,
    version_query: String,
    done: Option<Outcome>,
    dirty: bool,
    window_ready: bool,
    destroyed: bool,
}

impl Menu {
    fn setting(&self, key: &str) -> String {
        if let Some(v) = self.settings.get(key) {
            return v.clone();
        }
        SETTINGS
            .iter()
            .find(|s| s.key == key)
            .map(|s| s.default.to_string())
            .unwrap_or_default()
    }
    fn setting_bool(&self, key: &str) -> bool {
        self.setting(key) == "1"
    }
    fn setting_i32(&self, key: &str) -> i32 {
        self.setting(key).parse().unwrap_or(0)
    }
    fn save_settings(&self) {
        write_kv(&self.ctx.external.join("config/settings.txt"), &self.settings);
    }
    fn reload_accounts(&mut self) {
        let (accounts, selected) = load_accounts(&self.ctx.internal);
        self.accounts = accounts;
        self.selected_account = selected;
    }
    fn first_run_state(&self) -> FirstRunState {
        match AccountStore::open(&self.ctx.internal) {
            Ok(store) => download::first_run_state(
                &self.ctx.internal,
                &store,
                crate::account::microsoft_client_id(&self.ctx.external).is_some(),
                self.ctx.resources_ready,
                self.ctx.facts_present,
            ),
            Err(_) => FirstRunState::NeedsAccount,
        }
    }
    fn toast(&mut self, msg: impl Into<String>) {
        self.status = msg.into();
        self.dirty = true;
    }
    fn confirm(&mut self, title: &str, body: String, buttons: Vec<(&str, Action)>) {
        self.dialog = Some(Dialog {
            title: title.into(),
            body,
            buttons: buttons.iter().map(|(l, _)| l.to_string()).collect(),
            on_button: buttons.into_iter().map(|(_, a)| a).collect(),
        });
        self.dirty = true;
    }
    fn open_keyboard(&mut self, title: &str, value: String, mask: bool, target: KbTarget) {
        self.keyboard = Some(Keyboard {
            title: title.into(),
            value,
            mask,
            target,
            shift: false,
            caps: false,
        });
        self.dirty = true;
    }
}

// Palette sampled from the reference layout structure: dark top bar,
// translucent dark menu overlay panel on the right, card items, green
// launch button. Light theme swaps the panels.
struct Palette {
    bg: Rgba,
    top: Rgba,
    overlay: Rgba,
    card: Rgba,
    item: Rgba,
    item_active: Rgba,
    text: Rgba,
    subtext: Rgba,
    accent: Rgba,
    danger: Rgba,
}

fn palette(light: bool, page_opacity: i32) -> Palette {
    let a = (page_opacity.clamp(30, 100) * 255 / 100) as u8;
    if light {
        Palette {
            bg: (226, 232, 238, 255),
            top: (240, 244, 248, a),
            overlay: (245, 248, 250, a),
            card: (255, 255, 255, a),
            item: (232, 238, 243, a),
            item_active: (196, 222, 200, a),
            text: (24, 30, 36, 255),
            subtext: (90, 102, 112, 255),
            accent: (62, 148, 52, 255),
            danger: (190, 52, 44, 255),
        }
    } else {
        Palette {
            bg: (18, 22, 27, 255),
            top: (24, 29, 35, a),
            overlay: (26, 32, 39, a),
            card: (34, 41, 49, a),
            item: (42, 50, 59, a),
            item_active: (52, 84, 56, a),
            text: (240, 244, 247, 255),
            subtext: (160, 172, 182, 255),
            accent: (84, 176, 66, 255),
            danger: (205, 72, 60, 255),
        }
    }
}

struct Draw<'a> {
    c: &'a mut Canvas,
    buttons: Vec<Btn>,
    pressed: Option<usize>,
    pal: Palette,
    s: i32, // font scale
}

impl Draw<'_> {
    fn button(&mut self, rect: Rect, label: &str, action: Action, style: BtnStyle) {
        let idx = self.buttons.len();
        let is_pressed = self.pressed == Some(idx);
        let bg = match style {
            BtnStyle::Primary => self.pal.accent,
            BtnStyle::Danger => self.pal.danger,
            BtnStyle::TabActive => self.pal.item_active,
            BtnStyle::Tab | BtnStyle::Item => self.pal.item,
            BtnStyle::Plain => (0, 0, 0, 0),
        };
        if style != BtnStyle::Plain {
            let mut col = bg;
            if is_pressed {
                col = (
                    col.0.saturating_add(28),
                    col.1.saturating_add(28),
                    col.2.saturating_add(28),
                    col.3,
                );
            }
            self.c.rect(rect, col);
            self.c.border(rect, (0, 0, 0, 90), 1.max(self.s / 2));
        }
        let fg = if style == BtnStyle::Primary || style == BtnStyle::Danger {
            WHITE
        } else {
            self.pal.text
        };
        // Shrink label to fit.
        let mut scale = self.s;
        while scale > 1 && self.c.text_w(label, scale) > rect.w - 8 {
            scale -= 1;
        }
        self.c.text_center(rect, label, scale, fg);
        self.buttons.push(Btn { rect, action, label: label.to_string() });
    }
    fn item_row(&mut self, rect: Rect, icon: &str, label: &str, action: Action) {
        let idx = self.buttons.len();
        let bg = if self.pressed == Some(idx) {
            self.pal.item_active
        } else {
            self.pal.item
        };
        self.c.rect(rect, bg);
        let icon_r = Rect::new(rect.x + 6, rect.y + 4, rect.h - 8, rect.h - 8);
        self.c.rect(icon_r, self.pal.accent);
        self.c.text_center(icon_r, icon, self.s, WHITE);
        self.c.text(
            rect.x + rect.h + 6,
            rect.y + (rect.h - 5 * self.s) / 2,
            label,
            self.s,
            self.pal.text,
        );
        self.buttons.push(Btn { rect, action, label: label.to_string() });
    }
    fn label(&mut self, x: i32, y: i32, text: &str, sub: bool) {
        let col = if sub { self.pal.subtext } else { self.pal.text };
        self.c.text(x, y, text, self.s, col);
    }
}

// ---------------------------------------------------------------- drawing

fn draw(menu: &mut Menu, canvas: &mut Canvas) {
    let (w, h) = (canvas.w, canvas.h);
    let light = menu.setting("launcher_theme") == "1";
    let pal = palette(light, menu.setting_i32("page_opacity"));
    let s = (h / 220).clamp(2, 5);
    let buttons = std::mem::take(&mut menu.buttons);
    drop(buttons);
    // Background: custom image or a blocky dark gradient.
    canvas.rect(Rect::new(0, 0, w, h), pal.bg);
    if let Some(img) = &menu.background_image {
        canvas.image(Rect::new(0, 0, w, h), img);
        canvas.rect(Rect::new(0, 0, w, h), (0, 0, 0, 70));
    } else {
        // Plain dark gradient. The old block pattern read as a broken
        // checkerboard on the Note 20 (screenshot 2026-12-28); the
        // reference background is an image, and a custom PNG still
        // replaces this.
        let band = (h / 24).max(8);
        for by in 0..(h / band + 1) {
            let shade = (by * 2).min(14) as u8;
            let base = if light { 226 } else { 18 };
            canvas.rect(
                Rect::new(0, by * band, w, band),
                (base + shade, base + shade + 4, base + shade + 9, 255),
            );
        }
    }
    let top_h = (h * 10 / 100).clamp(56, 96);
    let mut d = Draw { c: canvas, buttons: Vec::new(), pressed: menu.pressed, pal, s };
    // Top bar (activity_launcher: title, download, settings). Opaque, so
    // nothing behind it shows through the title; title and version share
    // one baseline and never overlap (screenshot 2026-12-28).
    let top_col = (d.pal.top.0, d.pal.top.1, d.pal.top.2, 255);
    d.c.rect(Rect::new(0, 0, w, top_h), top_col);
    let title_scale = if 5 * s * 2 <= top_h - 14 { s * 2 } else { s };
    let title_y = (top_h - 5 * title_scale) / 2;
    d.c.text(16, title_y, "MINECRAFT", title_scale, d.pal.text);
    let version_x = 16 + d.c.text_w("MINECRAFT", title_scale) + 18;
    let btn_w = 176;
    if version_x + d.c.text_w(menu.ctx.version, s) < w - 2 * btn_w - 32 {
        d.c.text(
            version_x,
            title_y + 5 * title_scale - 5 * s,
            menu.ctx.version,
            s,
            d.pal.subtext,
        );
    }
    d.button(
        Rect::new(w - 2 * btn_w - 16, 6, btn_w, top_h - 12),
        "Download",
        Action::OpenDownload,
        BtnStyle::Item,
    );
    d.button(
        Rect::new(w - btn_w - 8, 6, btn_w, top_h - 12),
        "Settings",
        Action::OpenSettings,
        BtnStyle::Item,
    );
    let area = Rect::new(0, top_h, w, h - top_h);
    match menu.screen {
        Screen::Home => draw_home(menu, &mut d, area),
        Screen::Account => draw_account(menu, &mut d, area),
        Screen::Settings => draw_settings(menu, &mut d, area),
        Screen::VersionList | Screen::VersionManager | Screen::VersionConfig => {
            draw_version(menu, &mut d, area)
        }
        Screen::Download => draw_download(menu, &mut d, area),
        Screen::GameDownload => draw_game_download(menu, &mut d, area),
        Screen::Files => draw_files(menu, &mut d, area, false),
        Screen::Hmods => draw_files(menu, &mut d, area, true),
        Screen::ControlManager => draw_control_manager(menu, &mut d, area),
        Screen::ControlEditor => draw_control_editor(menu, &mut d, area),
        Screen::CustomBackground => draw_custom_image(menu, &mut d, area, true),
        Screen::CustomMouse => draw_custom_image(menu, &mut d, area, false),
        Screen::About => draw_about(menu, &mut d, area),
        Screen::ControllerRemap => draw_remap(menu, &mut d, area),
        Screen::Logs => draw_logs(menu, &mut d, area),
    }
    // Progress layout + status line at the bottom.
    if let Some(progress) = &menu.progress {
        let bar = Rect::new(0, h - 34, w, 34);
        d.c.rect(bar, d.pal.overlay);
        d.c.text(12, h - 34 + (34 - 5 * s) / 2, progress, s, d.pal.text);
    } else if !menu.status.is_empty() {
        let first = menu.status.lines().next().unwrap_or_default().to_string();
        let bar_h = (7 * s).max(30);
        d.c.rect(Rect::new(0, h - bar_h, w, bar_h), (0, 0, 0, 190));
        d.c.text(12, h - bar_h + (bar_h - 5 * s) / 2, &first, s, WHITE);
    }
    if menu.notice {
        draw_notice(menu, &mut d, w, h);
    }
    if menu.dialog.is_some() {
        draw_dialog(menu, &mut d, w, h);
    }
    if menu.keyboard.is_some() {
        draw_keyboard(menu, &mut d, w, h);
    }
    menu.buttons = d.buttons;
}

fn right_panel(d: &mut Draw, area: Rect) -> Rect {
    let pw = (area.w * 36 / 100).max(300);
    let panel = Rect::new(area.x + area.w - pw, area.y, pw, area.h);
    d.c.rect(panel, d.pal.overlay);
    panel
}

fn account_card(menu: &Menu, d: &mut Draw, rect: Rect) {
    let (name, kind) = match menu.accounts.get(menu.selected_account) {
        Some(a) => (a.name.clone(), a.kind.label()),
        None => ("No Saved Accounts".to_string(), "Add Account"),
    };
    d.c.rect(rect, d.pal.card);
    let avatar = Rect::new(rect.x + 8, rect.y + 8, rect.h - 16, rect.h - 16);
    d.c.rect(avatar, (96, 140, 96, 255));
    d.c.text_center(avatar, &name.chars().take(1).collect::<String>(), d.s * 2, WHITE);
    d.c.text(rect.x + rect.h + 4, rect.y + 10, &name, d.s, d.pal.text);
    d.c.text(rect.x + rect.h + 4, rect.y + 10 + 7 * d.s, kind, d.s, d.pal.subtext);
    d.buttons.push(Btn { rect, action: Action::AccountRow, label: name });
}

fn draw_home(menu: &mut Menu, d: &mut Draw, area: Rect) {
    // Left menu (fragment_launcher launcher_menu); deleted entries are absent.
    let menu_w = (area.w * 42 / 100).max(320);
    let items: [(&str, &str, Action); 4] = [
        ("i", "About Minecraft", Action::Go(Screen::About)),
        ("C", "Manage Control Layouts", Action::Go(Screen::ControlManager)),
        ("F", "Open main directory", Action::OpenMainDir),
        ("L", "Share log files", Action::ShareLogs),
    ];
    let row_h = (area.h / 7).clamp(44, 76);
    let mut y = area.y + 14 - menu.scroll;
    for (icon, label, action) in items {
        if y + row_h > area.y && y < area.y + area.h {
            d.item_row(Rect::new(14, y, menu_w, row_h - 8), icon, label, action);
        }
        y += row_h;
    }
    if !menu.ctx.resources_ready {
        let note_text = match menu.first_run_state() {
            FirstRunState::Ready => String::new(),
            FirstRunState::NeedsAccount => {
                "Login with a Microsoft account that owns Java Edition and Minecraft downloads automatically.".into()
            }
            FirstRunState::MicrosoftNotConfigured => {
                "Microsoft sign-in is not configured in this build yet (Azure app id missing).".into()
            }
            FirstRunState::NeedsOwnership { account_name, kind } => format!(
                "{account_name} ({}) cannot download Mojang files. Add an owning Microsoft account (download automatic, play as {account_name}) or import your own files into {}.",
                kind.label(),
                import_dir(menu).display()
            ),
            FirstRunState::ReadyToDownload { resumable } => {
                if resumable {
                    "Minecraft download can resume automatically after login.".into()
                } else {
                    "Minecraft downloads automatically after Microsoft login.".into()
                }
            }
            FirstRunState::DownloadedNeedsFacts => {
                "Minecraft files are downloaded, but the bundled Horizon facts archive could not be read.".into()
            }
            FirstRunState::ReadyToAssemble => {
                "Minecraft files are ready. Launch Game assembles resources and starts.".into()
            }
        };
        if !note_text.is_empty() {
            // Note plus the same tappable next steps as the Account
            // panel, so Home is never a text-only dead end either.
            let note = Rect::new(14, area.y + area.h - 168, menu_w, 154);
            d.c.rect(note, (120, 84, 20, 255));
            d.c.wrapped(note.x + 10, note.y + 8, note.w - 20, &note_text, d.s, WHITE);
            let bw = (menu_w - 28) / 2;
            d.button(
                Rect::new(24, note.y + note.h - 62, bw, 52),
                "Add Microsoft Account",
                Action::AddMicrosoft,
                BtnStyle::Primary,
            );
            d.button(
                Rect::new(32 + bw, note.y + note.h - 62, bw, 52),
                "Import Own Files",
                Action::ImportOwnFiles,
                BtnStyle::Item,
            );
        }
    }
    // Right play panel (play_layout).
    let panel = right_panel(d, area);
    let inner = panel.inset(16);
    let version_rect = Rect::new(inner.x, inner.y + 10, inner.w - 56, 74);
    d.c.rect(version_rect, d.pal.item);
    d.c.rect(Rect::new(version_rect.x + 8, version_rect.y + 8, 58, 58), d.pal.accent);
    d.c.text_center(Rect::new(version_rect.x + 8, version_rect.y + 8, 58, 58), "MC", d.s, WHITE);
    d.c.text(version_rect.x + 76, version_rect.y + 12, menu.ctx.version, d.s + 1, d.pal.text);
    d.c.text(
        version_rect.x + 76,
        version_rect.y + 12 + 8 * d.s,
        &format!("Nightly {}", &menu.ctx.pin[..7]),
        d.s,
        d.pal.subtext,
    );
    d.buttons.push(Btn {
        rect: version_rect,
        action: Action::VersionRow,
        label: menu.ctx.version.into(),
    });
    d.button(
        Rect::new(inner.x + inner.w - 48, inner.y + 10, 48, 74),
        "CFG",
        Action::VersionManagerGear,
        BtnStyle::Item,
    );
    let play = Rect::new(inner.x, inner.y + 104, inner.w, 84);
    d.button(play, "Launch Game", Action::Play, BtnStyle::Primary);
    account_card(menu, d, Rect::new(inner.x, inner.y + 208, inner.w, 76));
    if menu.game_download_rx.is_some() {
        d.button(
            Rect::new(inner.x, inner.y + 296, inner.w, 54),
            "Cancel download",
            Action::CancelGameDownload,
            BtnStyle::Danger,
        );
    }
    if !menu.auth_status.is_empty() {
        d.c.wrapped(inner.x, inner.y + 300, inner.w, &menu.auth_status, d.s, d.pal.subtext);
    }
}

fn draw_account(menu: &mut Menu, d: &mut Draw, area: Rect) {
    let left_w = area.w * 62 / 100;
    // Add-account tabs (fragment_account account_type_layout).
    let tab_h = 64;
    let tab_w = (left_w - 70) / 2;
    d.item_row(
        Rect::new(14, area.y + 12, tab_w, tab_h),
        "+",
        "Microsoft Account",
        Action::AddMicrosoft,
    );
    d.item_row(
        Rect::new(22 + tab_w, area.y + 12, tab_w, tab_h),
        "+",
        "Offline Account",
        Action::AddOffline,
    );
    d.button(
        Rect::new(30 + 2 * tab_w, area.y + 12, 44, tab_h),
        "...",
        Action::AddOtherServer,
        BtnStyle::Item,
    );
    // Saved accounts list.
    let mut y = area.y + 92 - menu.scroll;
    if menu.accounts.is_empty() {
        d.c.rect(Rect::new(14, y, left_w - 14, 64), d.pal.card);
        d.c.text_center(Rect::new(14, y, left_w - 14, 64), "No Saved Accounts", d.s, d.pal.subtext);
    }
    for (i, account) in menu.accounts.clone().iter().enumerate() {
        let rect = Rect::new(14, y, left_w - 14, 72);
        if y + 72 > area.y && y < area.y + area.h {
            let bg = if i == menu.selected_account { d.pal.item_active } else { d.pal.card };
            d.c.rect(rect, bg);
            let avatar = Rect::new(rect.x + 8, rect.y + 8, 56, 56);
            d.c.rect(avatar, (96, 140, 96, 255));
            d.c.text_center(avatar, &account.name.chars().take(1).collect::<String>(), d.s * 2, WHITE);
            d.c.text(rect.x + 76, rect.y + 12, &account.name, d.s, d.pal.text);
            d.c.text(rect.x + 76, rect.y + 12 + 7 * d.s, account_kind_label(account.kind), d.s, d.pal.subtext);
            d.buttons.push(Btn { rect, action: Action::SelectAccount(i), label: account.name.clone() });
            d.button(
                Rect::new(rect.x + rect.w - 92, rect.y + 14, 80, 44),
                "Delete",
                Action::DeleteAccount(i),
                BtnStyle::Danger,
            );
        }
        y += 82;
    }
    // Persistent first-run panel: while Minecraft files are missing
    // this screen always shows the next tappable step. Before this the
    // only explanation was a dismissible dialog; closing it left a
    // stale "LOGIN TO DOWNLOAD..." line and no visible way forward
    // (Ben's Note 20 screenshot, 2026-12-28, offline account selected).
    if !menu.ctx.resources_ready {
        let (imported, missing) = import_status(menu);
        let state = menu.first_run_state();
        let selected = menu.accounts.get(menu.selected_account);
        let (title, body) = if imported {
            (
                "Your Files Are Ready".to_string(),
                format!(
                    "Imported Java Edition files found in {}. Tap Assemble & Play: resources assemble on this phone and the game starts{}.",
                    import_dir(menu).display(),
                    selected
                        .map(|a| format!(" as {}", a.name))
                        .unwrap_or_default()
                ),
            )
        } else {
            match &state {
                FirstRunState::ReadyToAssemble => (
                    "Download Complete".into(),
                    "Minecraft files are downloaded. Tap Assemble & Play and the game starts.".into(),
                ),
                FirstRunState::ReadyToDownload { resumable } => (
                    "Download Minecraft".into(),
                    if *resumable {
                        "A Microsoft account that can download is saved. Tap Download Minecraft to resume from the files already on this phone; afterwards the game starts automatically.".into()
                    } else {
                        "A Microsoft account is saved. Tap Download Minecraft: files download from Mojang automatically, then the game starts.".into()
                    },
                ),
                FirstRunState::MicrosoftNotConfigured => (
                    "Minecraft Files Needed".into(),
                    format!(
                        "Microsoft sign-in is not configured yet (Azure app id missing), so automatic download cannot start. Either tap Add Microsoft Account to enter the Azure app id, or import your own Java Edition files into {}\n({}.jar + assets/indexes/36.json + assets/objects/; still missing: {}), then tap Check Imported Files.",
                        import_dir(menu).display(),
                        menu.ctx.version,
                        missing.join(", ")
                    ),
                ),
                FirstRunState::NeedsOwnership { account_name, kind } => (
                    "Minecraft Files Needed".into(),
                    format!(
                        "{account_name} ({}) is ready to play, but Minecraft files are not on this phone yet and {} accounts cannot download Mojang files.\n1) Add Microsoft Account (owns Java Edition): download starts automatically, then you play as {account_name}, no re-download.\n2) Import Own Files into {}\n({}.jar + assets/indexes/36.json + assets/objects/; still missing: {}), then Check Imported Files.",
                        kind.label(),
                        kind.label(),
                        import_dir(menu).display(),
                        menu.ctx.version,
                        missing.join(", ")
                    ),
                ),
                FirstRunState::DownloadedNeedsFacts => (
                    "Minecraft Files Downloaded".into(),
                    "Files are downloaded, but the bundled Horizon facts archive could not be read, so resources cannot assemble yet. Update/reinstall this app build.".into(),
                ),
                _ => (
                    "Download Minecraft".into(),
                    format!(
                        "Log in above. A Microsoft account that owns Java Edition downloads Minecraft automatically and the game starts. Ely.by/offline accounts play after the files exist: add that Microsoft account, or import your own Java Edition files into {}\n({}.jar + assets/indexes/36.json + assets/objects/).",
                        import_dir(menu).display(),
                        menu.ctx.version
                    ),
                ),
            }
        };
        let panel_h = (area.h * 46 / 100).clamp(240, 360);
        let panel = Rect::new(14, area.y + area.h - panel_h - 12, left_w - 14, panel_h);
        d.c.rect(panel, (52, 44, 24, 255));
        d.c.border(panel, d.pal.accent, 2);
        d.c.text(panel.x + 14, panel.y + 10, &title, d.s + 1, WHITE);
        d.c.wrapped(
            panel.x + 14,
            panel.y + 16 + 7 * d.s,
            panel.w - 28,
            &body,
            d.s,
            WHITE,
        );
        let btn_y = panel.y + panel.h - 72;
        if imported || matches!(state, FirstRunState::ReadyToAssemble) {
            let bw = (panel.w - 36) / 2;
            d.button(
                Rect::new(panel.x + 14, btn_y, bw, 58),
                "Assemble & Play",
                Action::Play,
                BtnStyle::Primary,
            );
            d.button(
                Rect::new(panel.x + 22 + bw, btn_y, bw, 58),
                "Import Own Files",
                Action::ImportOwnFiles,
                BtnStyle::Item,
            );
        } else if matches!(state, FirstRunState::ReadyToDownload { .. }) {
            let bw = (panel.w - 36) / 2;
            d.button(
                Rect::new(panel.x + 14, btn_y, bw, 58),
                "Download Minecraft",
                Action::ResumeGameDownload,
                BtnStyle::Primary,
            );
            d.button(
                Rect::new(panel.x + 22 + bw, btn_y, bw, 58),
                "Import Own Files",
                Action::ImportOwnFiles,
                BtnStyle::Item,
            );
        } else {
            let bw = (panel.w - 44) / 3;
            d.button(
                Rect::new(panel.x + 14, btn_y, bw, 58),
                "Add Microsoft Account",
                Action::AddMicrosoft,
                BtnStyle::Primary,
            );
            d.button(
                Rect::new(panel.x + 22 + bw, btn_y, bw, 58),
                "Import Own Files",
                Action::ImportOwnFiles,
                BtnStyle::Item,
            );
            d.button(
                Rect::new(panel.x + 30 + 2 * bw, btn_y, bw, 58),
                "Check Imported Files",
                Action::CheckImport,
                BtnStyle::Item,
            );
        }
    }
    let panel = right_panel(d, area);
    let inner = panel.inset(16);
    d.button(Rect::new(inner.x, inner.y + 10, inner.w, 64), "Return", Action::Back, BtnStyle::Item);
    account_card(menu, d, Rect::new(inner.x, inner.y + 94, inner.w, 76));
    if menu.auth_rx.is_some() {
        d.button(
            Rect::new(inner.x, inner.y + 182, inner.w, 52),
            "Cancel sign-in",
            Action::CancelAuth,
            BtnStyle::Danger,
        );
    }
    if let Some((code, url)) = &menu.device_code {
        let text = format!("Open {url} and enter code:\n{code}");
        d.c.wrapped(inner.x, inner.y + 246, inner.w, &text, d.s + 1, d.pal.text);
    }
    if !menu.auth_status.is_empty() {
        d.c.wrapped(inner.x, inner.y + 336, inner.w, &menu.auth_status, d.s, d.pal.subtext);
    }
}

fn draw_settings(menu: &mut Menu, d: &mut Draw, area: Rect) {
    // Right tab rail (fragment_settings settings_tab).
    let rail_w = (area.w * 24 / 100).max(220);
    let rail = Rect::new(area.x + area.w - rail_w, area.y, rail_w, area.h);
    d.c.rect(rail, d.pal.overlay);
    let tab_h = (area.h / 6).clamp(52, 88);
    for (i, name) in SETTING_TABS.iter().enumerate() {
        let style = if i == menu.setting_tab { BtnStyle::TabActive } else { BtnStyle::Tab };
        d.button(
            Rect::new(rail.x + 10, rail.y + 12 + i as i32 * (tab_h + 8), rail_w - 20, tab_h),
            name,
            Action::SettingTab(i),
            style,
        );
    }
    d.button(
        Rect::new(rail.x + 10, rail.y + area.h - 76, rail_w - 20, 60),
        "Return",
        Action::Back,
        BtnStyle::Item,
    );
    // Setting rows for the active tab.
    let list_w = area.w - rail_w - 28;
    let mut y = area.y + 12 - menu.scroll;
    for (idx, def) in SETTINGS.iter().enumerate().filter(|(_, s)| s.tab == menu.setting_tab) {
        let rect = Rect::new(14, y, list_w, 86);
        if y + 86 > area.y && y < area.y + area.h {
            d.c.rect(rect, d.pal.card);
            d.c.text(rect.x + 12, rect.y + 10, def.title, d.s, d.pal.text);
            d.c.wrapped(rect.x + 12, rect.y + 10 + 7 * d.s, list_w - 240, def.desc, (d.s - 1).max(1), d.pal.subtext);
            let ctrl = Rect::new(rect.x + rect.w - 216, rect.y + 16, 200, 54);
            match def.kind {
                SettingKind::Toggle => {
                    let on = menu.setting_bool(def.key);
                    d.button(
                        ctrl,
                        if on { "ON" } else { "OFF" },
                        Action::SettingToggle(idx),
                        if on { BtnStyle::TabActive } else { BtnStyle::Tab },
                    );
                }
                SettingKind::Range(_, _, _) => {
                    d.button(Rect::new(ctrl.x, ctrl.y, 48, 54), "-", Action::SettingStep(idx, -1), BtnStyle::Item);
                    d.c.rect(Rect::new(ctrl.x + 52, ctrl.y, 96, 54), d.pal.item);
                    d.c.text_center(
                        Rect::new(ctrl.x + 52, ctrl.y, 96, 54),
                        &menu.setting(def.key),
                        d.s,
                        d.pal.text,
                    );
                    d.button(Rect::new(ctrl.x + 152, ctrl.y, 48, 54), "+", Action::SettingStep(idx, 1), BtnStyle::Item);
                }
                SettingKind::Choice(options) => {
                    let cur = menu.setting_i32(def.key).clamp(0, options.len() as i32 - 1) as usize;
                    d.button(ctrl, options[cur], Action::SettingChoice(idx), BtnStyle::Item);
                }
                SettingKind::Action => {
                    d.button(ctrl, "Open", Action::SettingAction(idx), BtnStyle::Item);
                }
            }
        }
        y += 96;
    }
}

fn draw_version(menu: &mut Menu, d: &mut Draw, area: Rect) {
    let panel = right_panel(d, area);
    let inner = panel.inset(16);
    let left_w = area.w - panel.w - 28;
    match menu.screen {
        Screen::VersionList => {
            // Tabs All / Vanilla / Modded collapse to the single nightly
            // entry the PRD allows; search filters that one entry.
            let tabs = ["All", "Vanilla", "Modded"];
            for (i, tab) in tabs.iter().enumerate() {
                d.button(
                    Rect::new(14 + i as i32 * 150, area.y + 12, 140, 52),
                    tab,
                    Action::None,
                    if i == 0 { BtnStyle::TabActive } else { BtnStyle::Tab },
                );
            }
            let query = menu.version_query.to_lowercase();
            if query.is_empty() || menu.ctx.version.contains(&query) {
                let rect = Rect::new(14, area.y + 84, left_w, 84);
                d.c.rect(rect, d.pal.item_active);
                d.c.rect(Rect::new(rect.x + 10, rect.y + 10, 64, 64), d.pal.accent);
                d.c.text_center(Rect::new(rect.x + 10, rect.y + 10, 64, 64), "MC", d.s, WHITE);
                d.c.text(rect.x + 88, rect.y + 16, menu.ctx.version, d.s + 1, d.pal.text);
                d.c.text(
                    rect.x + 88,
                    rect.y + 16 + 8 * d.s,
                    &format!("Nightly {} - one entry per version", &menu.ctx.pin[..7]),
                    d.s,
                    d.pal.subtext,
                );
                d.buttons.push(Btn { rect, action: Action::Go(Screen::VersionManager), label: menu.ctx.version.into() });
            } else {
                d.label(14, area.y + 100, "No versions available to choose from!", true);
            }
            d.c.wrapped(
                14,
                area.y + 190,
                left_w,
                "Only nightly entries are listed. A newer nightly replaces this entry; it never adds a second one. 26.3 comes later as its own entry.",
                d.s,
                d.pal.subtext,
            );
            d.button(
                Rect::new(inner.x, inner.y + 10, inner.w, 58),
                if menu.version_query.is_empty() { "Search" } else { &menu.version_query },
                Action::VersionConfigField("search"),
                BtnStyle::Item,
            );
        }
        Screen::VersionManager => {
            d.label(14, area.y + 12, "Shortcuts", false);
            let shortcuts = [
                "Mod Management (.hmod)",
                "Game Path Folder",
                "Resource Pack Folder",
                "World Save Folder",
                "Shader Pack Folder",
                "Screenshot Folder",
                "Log Folder",
                "Crash Report Folder",
            ];
            let mut y = area.y + 12 + 8 * d.s - menu.scroll;
            for (i, name) in shortcuts.iter().enumerate() {
                if y + 58 > area.y && y < area.y + area.h {
                    d.item_row(Rect::new(14, y, left_w, 52), ">", name, Action::VersionShortcut(i));
                }
                y += 62;
            }
            d.button(Rect::new(inner.x, inner.y + 10, inner.w, 60), "Version Settings", Action::Go(Screen::VersionConfig), BtnStyle::Item);
            d.button(Rect::new(inner.x, inner.y + 82, inner.w, 60), "Update Game Version", Action::CheckNightly, BtnStyle::Item);
            d.c.wrapped(
                inner.x,
                inner.y + 160,
                inner.w,
                "Rename, copy and delete are not offered for the single nightly entry: updating replaces its contents in place.",
                d.s,
                d.pal.subtext,
            );
        }
        _ => {
            // VersionConfig (fragment_version_config; deleted fields absent).
            let rows: [(&str, String, &'static str); 5] = [
                ("Version Isolation", if menu.setting_bool("version_isolation") { "ON".into() } else { "OFF".into() }, "isolation"),
                ("Control Layout", menu.settings.get("version_control_layout").cloned().unwrap_or_else(|| "(Use global default)".into()), "control"),
                ("Custom Path", menu.ctx.external.display().to_string(), "path"),
                ("Renderer", ["Auto (Vulkan, then GLES)", "Vulkan", "GLES"][menu.setting_i32("renderer").clamp(0, 2) as usize].into(), "renderer"),
                ("Custom Info", menu.settings.get("custom_info_text").cloned().unwrap_or_else(|| "(Use global default)".into()), "custom_info"),
            ];
            let mut y = area.y + 12 - menu.scroll;
            d.label(14, y, "Version Settings", false);
            y += 9 * d.s;
            for (title, value, field) in rows {
                if y + 76 > area.y && y < area.y + area.h {
                    let rect = Rect::new(14, y, left_w, 70);
                    d.c.rect(rect, d.pal.card);
                    d.c.text(rect.x + 12, rect.y + 10, title, d.s, d.pal.text);
                    d.c.text(rect.x + 12, rect.y + 10 + 7 * d.s, &value, d.s, d.pal.subtext);
                    d.buttons.push(Btn { rect, action: Action::VersionConfigField(field), label: title.into() });
                }
                y += 82;
            }
            d.button(Rect::new(inner.x, inner.y + 10, inner.w, 60), "Update Game Version", Action::CheckNightly, BtnStyle::Item);
            d.button(Rect::new(inner.x, inner.y + 82, inner.w, 60), "Save", Action::Back, BtnStyle::Primary);
        }
    }
    d.button(
        Rect::new(inner.x, inner.y + inner.h - 76, inner.w, 62),
        "Return",
        Action::Back,
        BtnStyle::Item,
    );
}

const DOWNLOAD_TABS: [&str; 3] = ["Download Resource Pack", "Download World", "Download Shader Pack"];

fn draw_game_download(menu: &mut Menu, d: &mut Draw, area: Rect) {
    // First-run game download: the same screen is entered automatically
    // after login (and on later starts while files are missing), never
    // through a manual package. Progress is the real download::Progress
    // from Jalur C: phase, file count and byte count.
    let panel_w = (area.w * 72 / 100).clamp(420, 980);
    let panel = Rect::new(area.x + (area.w - panel_w) / 2, area.y + 24, panel_w, area.h - 48);
    d.c.rect(panel, d.pal.overlay);
    let inner = panel.inset(24);
    d.c.text(inner.x, inner.y, &format!("Download Minecraft {}", menu.ctx.version), d.s + 2, d.pal.text);
    let account_line = match menu.accounts.iter().find(|a| a.kind == AccountKind::Microsoft) {
        Some(a) => format!("Microsoft account: {}", a.name),
        None => "Microsoft account required for Mojang files".to_string(),
    };
    d.c.text(inner.x, inner.y + 34, &account_line, d.s, d.pal.subtext);
    let mut y = inner.y + 78;
    if let Some(progress) = &menu.game_progress {
        d.c.wrapped(inner.x, y, inner.w, &progress.phase, d.s + 1, d.pal.text);
        y += 64;
        let bar = Rect::new(inner.x, y, inner.w, 34);
        d.c.rect(bar, d.pal.item);
        let filled = (bar.w as f32 * progress.fraction()).round() as i32;
        if filled > 0 {
            d.c.rect(Rect::new(bar.x, bar.y, filled, bar.h), d.pal.accent);
        }
        d.c.border(bar, (0, 0, 0, 120), 2);
        d.c.text_center(bar, &format!("{:.0}%", progress.fraction() * 100.0), d.s, WHITE);
        y += 52;
        let files = if progress.files_total > 0 {
            format!("Files: {} / {}", progress.files_done, progress.files_total)
        } else {
            "Files: checking".to_string()
        };
        let bytes = if progress.bytes_total > 0 {
            format!("Downloaded: {} / {}", human_size(progress.bytes_done), human_size(progress.bytes_total))
        } else if progress.bytes_done > 0 {
            format!("Downloaded: {}", human_size(progress.bytes_done))
        } else {
            "Downloaded: 0 B".to_string()
        };
        d.c.text(inner.x, y, &files, d.s, d.pal.text);
        d.c.text(inner.x, y + 26, &bytes, d.s, d.pal.subtext);
        y += 70;
    } else if !menu.game_download_error.is_empty() {
        d.c.wrapped(inner.x, y, inner.w, &menu.game_download_error, d.s, d.pal.text);
        y += 110;
    } else {
        d.c.wrapped(
            inner.x,
            y,
            inner.w,
            "Minecraft files are ready to download from Mojang. The essential download is about 100 MB and resumes if the connection drops.",
            d.s,
            d.pal.text,
        );
        y += 90;
    }
    d.c.wrapped(
        inner.x,
        y,
        inner.w,
        "After the download, resources assemble on this phone and the game starts automatically. No manual file package is needed.",
        d.s,
        d.pal.subtext,
    );
    let btn_y = inner.y + inner.h - 70;
    let btn_w = (inner.w - 24) / 3;
    if menu.game_download_rx.is_some() {
        d.button(Rect::new(inner.x, btn_y, btn_w, 58), "Cancel download", Action::CancelGameDownload, BtnStyle::Danger);
    } else {
        d.button(Rect::new(inner.x, btn_y, btn_w, 58), "Resume download", Action::ResumeGameDownload, BtnStyle::Primary);
    }
    d.button(Rect::new(inner.x + btn_w + 12, btn_y, btn_w, 58), "Account", Action::Go(Screen::Account), BtnStyle::Item);
    d.button(Rect::new(inner.x + 2 * (btn_w + 12), btn_y, btn_w, 58), "Return", Action::Go(Screen::Home), BtnStyle::Item);
}

fn draw_download(menu: &mut Menu, d: &mut Draw, area: Rect) {
    let rail_w = (area.w * 26 / 100).max(240);
    let rail = Rect::new(area.x + area.w - rail_w, area.y, rail_w, area.h);
    d.c.rect(rail, d.pal.overlay);
    for (i, name) in DOWNLOAD_TABS.iter().enumerate() {
        d.button(
            Rect::new(rail.x + 10, rail.y + 12 + i as i32 * 84, rail_w - 20, 74),
            name,
            Action::DownloadTab(i),
            if i == menu.download_tab { BtnStyle::TabActive } else { BtnStyle::Tab },
        );
    }
    d.c.wrapped(
        rail.x + 12,
        rail.y + 280,
        rail_w - 24,
        "Search Platform: Modrinth\nMC Version: 26.4.1\nSort By: Relevance",
        d.s,
        d.pal.subtext,
    );
    d.button(
        Rect::new(rail.x + 10, rail.y + area.h - 150, rail_w - 20, 62),
        "Install from local",
        Action::DownloadLocal,
        BtnStyle::Item,
    );
    d.button(Rect::new(rail.x + 10, rail.y + area.h - 76, rail_w - 20, 62), "Return", Action::Back, BtnStyle::Item);
    let list_w = area.w - rail_w - 28;
    d.button(
        Rect::new(14, area.y + 12, list_w - 170, 58),
        if menu.download_query.is_empty() { "Search Name" } else { &menu.download_query },
        Action::DownloadSearch,
        BtnStyle::Item,
    );
    d.button(Rect::new(24 + list_w - 170, area.y + 12, 160, 58), "Search", Action::DownloadSearch, BtnStyle::Primary);
    let mut y = area.y + 86 - menu.scroll;
    if menu.download_items.is_empty() {
        d.label(14, y + 8, "Search to load resources. Install from local: put files in the folder shown in Files.", true);
    }
    for (i, item) in menu.download_items.clone().iter().enumerate() {
        let rect = Rect::new(14, y, list_w, 96);
        if y + 96 > area.y && y < area.y + area.h {
            d.c.rect(rect, d.pal.card);
            d.c.text(rect.x + 12, rect.y + 10, &item.title, d.s, d.pal.text);
            d.c.text(
                rect.x + 12,
                rect.y + 10 + 7 * d.s,
                &format!("Author: {}  Downloads: {}", item.author, item.downloads),
                (d.s - 1).max(1),
                d.pal.subtext,
            );
            d.c.wrapped(rect.x + 12, rect.y + 10 + 13 * d.s, list_w - 190, &item.description, (d.s - 1).max(1), d.pal.subtext);
            d.button(
                Rect::new(rect.x + rect.w - 150, rect.y + 20, 136, 56),
                "Download",
                Action::DownloadInstall(i),
                BtnStyle::Primary,
            );
            d.buttons.push(Btn { rect, action: Action::DownloadItem(i), label: item.title.clone() });
        }
        y += 108;
    }
}

fn refresh_files(menu: &mut Menu) {
    let root = if menu.file_root == 0 {
        menu.ctx.external.clone()
    } else {
        menu.ctx.game_dir.clone()
    };
    let dir = root.join(&menu.file_cwd);
    let mut entries = Vec::new();
    if let Ok(read) = fs::read_dir(&dir) {
        for entry in read.flatten() {
            let meta = entry.metadata().ok();
            entries.push(FileEntry {
                name: entry.file_name().to_string_lossy().to_string(),
                is_dir: meta.as_ref().map(|m| m.is_dir()).unwrap_or(false),
                size: meta.map(|m| m.len()).unwrap_or(0),
            });
        }
    }
    entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.cmp(&b.name)));
    if !menu.file_query.is_empty() {
        let q = menu.file_query.to_lowercase();
        entries.retain(|e| e.name.to_lowercase().contains(&q));
    }
    menu.file_selected = vec![false; entries.len()];
    menu.file_entries = entries;
}

fn draw_files(menu: &mut Menu, d: &mut Draw, area: Rect, hmods: bool) {
    let panel = right_panel(d, area);
    let inner = panel.inset(16);
    let left_w = area.w - panel.w - 28;
    if hmods {
        d.label(14, area.y + 12, "Mod Management (.hmod)", false);
        d.label(14, area.y + 12 + 8 * d.s, "MC: 26.4.1 - enable/disable renames .hmod <-> .hmod.disabled", true);
    } else {
        d.c.text(
            14,
            area.y + 12,
            &format!("/{}", menu.file_cwd.display()),
            d.s,
            d.pal.text,
        );
    }
    let mut y = area.y + 12 + 10 * d.s - menu.scroll;
    if menu.file_entries.is_empty() {
        d.c.rect(Rect::new(14, y, left_w, 60), d.pal.card);
        d.c.text_center(Rect::new(14, y, left_w, 60), "No files found!", d.s, d.pal.subtext);
    }
    for (i, entry) in menu.file_entries.iter().enumerate() {
        let rect = Rect::new(14, y, left_w, 58);
        if y + 58 > area.y && y < area.y + area.h {
            let selected = menu.file_selected.get(i).copied().unwrap_or(false);
            d.c.rect(rect, if selected { d.pal.item_active } else { d.pal.card });
            d.c.text(
                rect.x + 12,
                rect.y + (58 - 5 * d.s) / 2,
                &format!("{} {}", if entry.is_dir { "[DIR]" } else { "     " }, entry.name),
                d.s,
                d.pal.text,
            );
            if !entry.is_dir {
                let size = human_size(entry.size);
                let tw = d.c.text_w(&size, d.s);
                d.c.text(rect.x + rect.w - tw - 190, rect.y + (58 - 5 * d.s) / 2, &size, d.s, d.pal.subtext);
            }
            d.buttons.push(Btn { rect, action: Action::FileOpen(i), label: entry.name.clone() });
            if hmods && !entry.is_dir {
                let enabled = entry.name.ends_with(".hmod");
                d.button(
                    Rect::new(rect.x + rect.w - 176, rect.y + 7, 82, 44),
                    if enabled { "Disable" } else { "Enable" },
                    Action::HmodToggle(i),
                    BtnStyle::Item,
                );
                d.button(
                    Rect::new(rect.x + rect.w - 86, rect.y + 7, 76, 44),
                    "Delete",
                    Action::HmodDelete(i),
                    BtnStyle::Danger,
                );
            } else if !hmods {
                d.button(
                    Rect::new(rect.x + rect.w - 176, rect.y + 7, 82, 44),
                    "Rename",
                    Action::FileRename(i),
                    BtnStyle::Item,
                );
                d.button(
                    Rect::new(rect.x + rect.w - 86, rect.y + 7, 76, 44),
                    "Delete",
                    Action::FileDelete(i),
                    BtnStyle::Danger,
                );
            }
        }
        y += 66;
    }
    // Right operate panel.
    let mut by = inner.y + 10;
    let mut op = |d: &mut Draw, label: &str, action: Action, style: BtnStyle| {
        d.button(Rect::new(inner.x, by, inner.w, 56), label, action, style);
        by += 66;
    };
    if hmods {
        op(d, "Download Mod (.hmod)", Action::Go(Screen::Download), BtnStyle::Item);
        op(d, "Refresh", Action::Go(Screen::Hmods), BtnStyle::Item);
    } else {
        op(d, "External storage directory", Action::FileRoot(0), if menu.file_root == 0 { BtnStyle::TabActive } else { BtnStyle::Tab });
        op(d, "Custom Storage Path", Action::FileRoot(1), if menu.file_root == 1 { BtnStyle::TabActive } else { BtnStyle::Tab });
        op(d, "Up", Action::FileUp, BtnStyle::Item);
        op(d, "Create folder", Action::FileCreateFolder, BtnStyle::Item);
        op(d, "Add file (from input/)", Action::FileAdd, BtnStyle::Item);
        op(d, "Search", Action::FileSearch, BtnStyle::Item);
        op(
            d,
            if menu.file_multi { "Multi-select: ON" } else { "Enable multi-select mode" },
            Action::FileMultiToggle,
            BtnStyle::Item,
        );
        if menu.file_multi {
            op(d, "Select all", Action::FileSelectAll, BtnStyle::Item);
            op(d, "Delete selected", Action::FileDeleteSelected, BtnStyle::Danger);
        }
    }
    d.button(
        Rect::new(inner.x, inner.y + inner.h - 76, inner.w, 62),
        "Return",
        Action::Back,
        BtnStyle::Item,
    );
}

fn control_layout_names(external: &Path) -> Vec<String> {
    let dir = external.join("controls");
    let _ = fs::create_dir_all(&dir);
    let mut names = vec!["Default Control Layout".to_string()];
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.ends_with(".txt") && name != "default.txt" {
                names.push(name.trim_end_matches(".txt").to_string());
            }
        }
    }
    names.sort();
    names.dedup();
    names
}

fn draw_control_manager(menu: &mut Menu, d: &mut Draw, area: Rect) {
    let panel = right_panel(d, area);
    let inner = panel.inset(16);
    let left_w = area.w - panel.w - 28;
    d.label(14, area.y + 12, "Manage Control Layouts", false);
    d.label(14, area.y + 12 + 8 * d.s, "Long press the control layout to set it as the default control layout!", true);
    let default_layout = menu
        .settings
        .get("default_control_layout")
        .cloned()
        .unwrap_or_else(|| "Default Control Layout".into());
    let mut y = area.y + 12 + 18 * d.s - menu.scroll;
    for (i, name) in menu.control_layouts.clone().iter().enumerate() {
        let rect = Rect::new(14, y, left_w, 72);
        if y + 72 > area.y && y < area.y + area.h {
            d.c.rect(rect, if *name == default_layout { d.pal.item_active } else { d.pal.card });
            d.c.text(rect.x + 12, rect.y + 12, name, d.s, d.pal.text);
            d.c.text(
                rect.x + 12,
                rect.y + 12 + 7 * d.s,
                if *name == default_layout { "Default" } else { "Tap to edit" },
                d.s,
                d.pal.subtext,
            );
            d.buttons.push(Btn { rect, action: Action::ControlLayoutRow(i), label: name.clone() });
            d.button(Rect::new(rect.x + rect.w - 266, rect.y + 14, 82, 44), "Info", Action::ControlEditInfo(i), BtnStyle::Item);
            d.button(Rect::new(rect.x + rect.w - 176, rect.y + 14, 82, 44), "Default", Action::ControlSetDefault(i), BtnStyle::Item);
            d.button(Rect::new(rect.x + rect.w - 86, rect.y + 14, 76, 44), "Delete", Action::ControlDelete(i), BtnStyle::Danger);
        }
        y += 82;
    }
    let mut by = inner.y + 10;
    for (label, action) in [
        ("Create New Control Layout", Action::ControlCreate),
        ("Import Control Layout", Action::ControlImport),
        ("Search", Action::ControlSearch),
    ] {
        d.button(Rect::new(inner.x, by, inner.w, 60), label, action, BtnStyle::Item);
        by += 72;
    }
    d.button(Rect::new(inner.x, inner.y + inner.h - 76, inner.w, 62), "Return", Action::Back, BtnStyle::Item);
}

fn draw_control_editor(menu: &mut Menu, d: &mut Draw, area: Rect) {
    // Editor canvas: buttons at their normalized positions; tap selects,
    // drag moves. Right rail is the reference control menu.
    let rail_w = (area.w * 27 / 100).max(250);
    let canvas_rect = Rect::new(0, area.y, area.w - rail_w, area.h);
    d.c.rect(canvas_rect, (30, 36, 42, 255));
    d.c.wrapped(
        12,
        area.y + 8,
        canvas_rect.w - 24,
        "Tap the gear icon to open the menu. Tap a button to customize: edit, resize, delete, or remap",
        d.s,
        WHITE,
    );
    let scale = menu.setting_i32("button_scale") as f32 / 100.0;
    for (i, b) in menu.controls.clone().iter().enumerate() {
        let rect = Rect::new(
            canvas_rect.x + (b.x * canvas_rect.w as f32) as i32,
            canvas_rect.y + (b.y * canvas_rect.h as f32) as i32,
            (b.w * canvas_rect.w as f32 * scale) as i32,
            (b.h * canvas_rect.h as f32 * scale) as i32,
        );
        let alpha = (b.opacity.clamp(0.05, 1.0) * 200.0) as u8;
        let bg = if menu.editor_selected == Some(i) {
            (84, 176, 66, alpha)
        } else {
            (70, 80, 92, alpha)
        };
        d.c.rect(rect, bg);
        d.c.border(rect, (255, 255, 255, alpha), 1);
        let label = if menu.setting_bool("button_allcaps") {
            b.name.to_uppercase()
        } else {
            b.name.clone()
        };
        d.c.text_center(rect, &label, d.s, WHITE);
        d.buttons.push(Btn { rect, action: Action::EditorButton(i), label: b.name.clone() });
    }
    let rail = Rect::new(area.x + area.w - rail_w, area.y, rail_w, area.h);
    d.c.rect(rail, d.pal.overlay);
    let inner = rail.inset(12);
    let mut by = inner.y + 6 - menu.scroll;
    let mut row = |d: &mut Draw, label: &str, action: Action, style: BtnStyle| {
        if by + 50 > area.y && by < area.y + area.h {
            d.button(Rect::new(inner.x, by, inner.w, 48), label, action, style);
        }
        by += 56;
    };
    row(d, "Add Button", Action::EditorAdd("button"), BtnStyle::Item);
    row(d, "Add Drawer", Action::EditorAdd("drawer"), BtnStyle::Item);
    row(d, "Add Joystick", Action::EditorAdd("joystick"), BtnStyle::Item);
    row(d, "Add Sub-Button", Action::EditorAdd("sub"), BtnStyle::Item);
    if let Some(i) = menu.editor_selected {
        if let Some(b) = menu.controls.get(i).cloned() {
            row(d, &format!("Name: {}", b.name), Action::EditField("name"), BtnStyle::Item);
            row(d, &format!("Size: {} x {}", (b.w * 100.0) as i32, (b.h * 100.0) as i32), Action::EditField("size"), BtnStyle::Item);
            row(
                d,
                &format!(
                    "Mapping: {}",
                    b.keycodes.iter().filter(|k| **k != 0).map(|k| keycode_name(*k)).collect::<Vec<_>>().join(" + ")
                ),
                Action::EditField("mapping"),
                BtnStyle::Item,
            );
            row(d, &format!("Orientation: {}", ["Free", "Up", "Down", "Left", "Right"][b.orientation.min(4)]), Action::EditField("orientation"), BtnStyle::Item);
            row(d, &format!("Toggleable: {}", if b.toggle { "ON" } else { "OFF" }), Action::EditField("toggle"), BtnStyle::Item);
            row(d, &format!("Mouse Passthrough: {}", if b.passthru { "ON" } else { "OFF" }), Action::EditField("passthru"), BtnStyle::Item);
            row(d, &format!("Swipeable: {}", if b.swipeable { "ON" } else { "OFF" }), Action::EditField("swipeable"), BtnStyle::Item);
            row(d, &format!("Forward Lock: {}", if b.forward_lock { "ON" } else { "OFF" }), Action::EditField("forward_lock"), BtnStyle::Item);
            row(d, &format!("Force Finger Tracking: {}", if b.finger_tracking { "ON" } else { "OFF" }), Action::EditField("finger"), BtnStyle::Item);
            row(d, &format!("Button Opacity: {}%", (b.opacity * 100.0) as i32), Action::EditField("opacity"), BtnStyle::Item);
            row(d, &format!("Corner Radius: {}%", (b.corner * 100.0) as i32), Action::EditField("corner"), BtnStyle::Item);
            row(d, &format!("Stroke Width: {}%", (b.stroke_width * 100.0) as i32), Action::EditField("stroke"), BtnStyle::Item);
            row(d, &format!("Visibility In-Game: {}", if b.in_game { "ON" } else { "OFF" }), Action::EditField("in_game"), BtnStyle::Item);
            row(d, &format!("Visibility In-Menu: {}", if b.in_menu { "ON" } else { "OFF" }), Action::EditField("in_menu"), BtnStyle::Item);
            row(d, "Delete Button", Action::EditField("delete"), BtnStyle::Danger);
        }
    }
    row(d, "Button Snapping", Action::EditField("snapping"), BtnStyle::Item);
    row(d, "Select Default Control Layout", Action::EditorSelectDefault, BtnStyle::Item);
    row(d, "Load", Action::EditorLoad, BtnStyle::Item);
    row(d, "Save", Action::EditorSave, BtnStyle::Item);
    row(d, "Save and Exit", Action::EditorSaveExit, BtnStyle::Primary);
    row(d, "Save and Share", Action::EditorExport, BtnStyle::Item);
    row(d, "Exit Editor", Action::EditorExit, BtnStyle::Danger);
}

fn image_files(dir: &Path) -> Vec<String> {
    let _ = fs::create_dir_all(dir);
    let mut names = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.to_lowercase().ends_with(".png") {
                names.push(name);
            }
        }
    }
    names.sort();
    names
}

fn draw_custom_image(menu: &mut Menu, d: &mut Draw, area: Rect, background: bool) {
    let panel = right_panel(d, area);
    let inner = panel.inset(16);
    let left_w = area.w - panel.w - 28;
    let (title, dir) = if background {
        ("Custom Launcher Background Image", menu.ctx.external.join("backgrounds"))
    } else {
        ("Custom Virtual Mouse", menu.ctx.external.join("mouse"))
    };
    d.label(14, area.y + 12, title, false);
    if background {
        for (i, name) in ["Main Menu", "In-Game Interface"].iter().enumerate() {
            d.button(
                Rect::new(14 + i as i32 * 220, area.y + 12 + 9 * d.s, 210, 52),
                name,
                Action::BackgroundTarget(i),
                if i == menu.background_target { BtnStyle::TabActive } else { BtnStyle::Tab },
            );
        }
    }
    let files = image_files(&dir);
    let mut y = area.y + 12 + 20 * d.s - menu.scroll;
    if files.is_empty() {
        d.c.rect(Rect::new(14, y, left_w, 72), d.pal.card);
        d.c.wrapped(
            24,
            y + 10,
            left_w - 20,
            if background {
                "There are no background images here, please add some first!"
            } else {
                "The currently selected virtual mouse is the default virtual mouse"
            },
            d.s,
            d.pal.subtext,
        );
    }
    for (i, name) in files.iter().enumerate() {
        let rect = Rect::new(14, y, left_w, 64);
        if y + 64 > area.y && y < area.y + area.h {
            d.c.rect(rect, d.pal.card);
            d.c.text(rect.x + 12, rect.y + (64 - 5 * d.s) / 2, name, d.s, d.pal.text);
            d.buttons.push(Btn {
                rect,
                action: if background { Action::BackgroundSelect(i) } else { Action::MouseSelect(i) },
                label: name.clone(),
            });
        }
        y += 74;
    }
    d.c.wrapped(
        inner.x,
        inner.y + 90,
        inner.w,
        &format!("Put PNG files in:\n{}", dir.display()),
        d.s,
        d.pal.subtext,
    );
    d.button(
        Rect::new(inner.x, inner.y + 10, inner.w, 60),
        if background { "Add Background Image" } else { "Add Virtual Mouse" },
        if background { Action::BackgroundAdd } else { Action::MouseAdd },
        BtnStyle::Item,
    );
    if background {
        d.button(Rect::new(inner.x, inner.y + 190, inner.w, 60), "Reset background image", Action::BackgroundReset, BtnStyle::Item);
    }
    d.button(Rect::new(inner.x, inner.y + inner.h - 76, inner.w, 62), "Return", Action::Back, BtnStyle::Item);
}

fn draw_about(menu: &mut Menu, d: &mut Draw, area: Rect) {
    let panel = right_panel(d, area);
    let inner = panel.inset(16);
    let left_w = area.w - panel.w - 28;
    for (i, name) in ["About Minecraft", "Sponsors"].iter().enumerate() {
        d.button(
            Rect::new(14 + i as i32 * 230, area.y + 12, 220, 54),
            name,
            Action::AboutPage(i),
            if i == menu.about_page { BtnStyle::TabActive } else { BtnStyle::Tab },
        );
    }
    let body = if menu.about_page == 0 {
        format!(
            "Minecraft is a launcher that runs the Horizon engine (Minecraft {} nightly {}) on Android.\n\n\
             Software Version Name: {}\nSoftware Version Code: nightly {}\nVersion Status: personal use, not published\n\n\
             Contributors and Acknowledgements:\nThe Horizon project (LGPL-3.0-or-later) for the game engine.\n\n\
             Access Link / Access Space: use the buttons on the right.",
            menu.ctx.version, &menu.ctx.pin[..7], menu.ctx.version, &menu.ctx.pin[..7]
        )
    } else {
        "Acknowledgements to Sponsors:\nThe following are all the sponsors who support the development, thank you very much!\n\nTime and Total Amount\n(no sponsor list in this personal build)".to_string()
    };
    d.c.wrapped(14, area.y + 86 - menu.scroll, left_w, &body, d.s, d.pal.text);
    let mut by = inner.y + 10;
    for (label, action) in [
        ("Return", Action::Back),
        ("Sponsor Development", Action::AboutLink("sponsor")),
        ("GPL v3", Action::AboutLink("gpl")),
        ("Github", Action::AboutLink("github")),
        ("QQ", Action::AboutLink("qq")),
        ("Discord", Action::AboutLink("discord")),
    ] {
        d.button(Rect::new(inner.x, by, inner.w, 58), label, action, BtnStyle::Item);
        by += 70;
    }
    d.c.wrapped(
        inner.x,
        by + 6,
        inner.w,
        &format!("Minecraft {}\nNightly {}", menu.ctx.version, &menu.ctx.pin[..7]),
        d.s,
        d.pal.subtext,
    );
}

const CONTROLLER_BUTTONS: [&str; 17] = [
    "A", "B", "X", "Y", "Left Shoulder", "Right Shoulder", "Left Trigger", "Right Trigger",
    "Start", "Select", "D-Pad Up", "D-Pad Down", "D-Pad Left", "D-Pad Right",
    "Left Stick (Press)", "Right Stick (Press)", "Joystick",
];

fn draw_remap(menu: &mut Menu, d: &mut Draw, area: Rect) {
    let panel = right_panel(d, area);
    let inner = panel.inset(16);
    let left_w = area.w - panel.w - 28;
    d.label(14, area.y + 12, "Remap Controller Buttons", false);
    d.label(14, area.y + 12 + 8 * d.s, "Tap a row, then press a physical key. Expand to change key code.", true);
    let mut y = area.y + 12 + 18 * d.s - menu.scroll;
    for (i, name) in CONTROLLER_BUTTONS.iter().enumerate() {
        let rect = Rect::new(14, y, left_w, 56);
        if y + 56 > area.y && y < area.y + area.h {
            let capturing = menu.remap_capture == Some(i);
            d.c.rect(rect, if capturing { d.pal.item_active } else { d.pal.card });
            d.c.text(rect.x + 12, rect.y + (56 - 5 * d.s) / 2, name, d.s, d.pal.text);
            let bound = if capturing {
                format!("Press the {name} button")
            } else {
                menu.controller_map.get(*name).cloned().unwrap_or_else(|| "Unspecified".into())
            };
            let tw = d.c.text_w(&bound, d.s);
            d.c.text(rect.x + rect.w - tw - 16, rect.y + (56 - 5 * d.s) / 2, &bound, d.s, d.pal.subtext);
            d.buttons.push(Btn { rect, action: Action::RemapRow(i), label: name.to_string() });
        }
        y += 64;
    }
    d.button(Rect::new(inner.x, inner.y + 10, inner.w, 60), "Reset Controller Mapping", Action::SettingAction(usize::MAX), BtnStyle::Item);
    d.button(Rect::new(inner.x, inner.y + inner.h - 76, inner.w, 62), "Return", Action::Back, BtnStyle::Item);
}

fn draw_logs(menu: &mut Menu, d: &mut Draw, area: Rect) {
    let panel = right_panel(d, area);
    let inner = panel.inset(16);
    let left_w = area.w - panel.w - 28;
    d.label(14, area.y + 12, "Log Output:", false);
    let log_path = menu.ctx.external.join("logs/latest.log");
    let shell_path = menu.ctx.external.join("logs/shell.log");
    let text = fs::read_to_string(&log_path)
        .or_else(|_| fs::read_to_string(&shell_path))
        .unwrap_or_else(|_| "No log file yet.".into());
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(60);
    let mut y = area.y + 12 + 9 * d.s - menu.scroll;
    for line in &lines[start..] {
        if y > area.y && y < area.y + area.h {
            let shown: String = line.chars().take(110).collect();
            d.c.text(14, y, &shown, ((d.s - 1).max(1)).max(1), d.pal.text);
        }
        y += 7 * ((d.s - 1).max(1)).max(1);
    }
    let _ = left_w;
    d.button(Rect::new(inner.x, inner.y + 10, inner.w, 60), "Share log files", Action::ShareLogs, BtnStyle::Item);
    d.button(Rect::new(inner.x, inner.y + 82, inner.w, 60), "Open main directory", Action::OpenMainDir, BtnStyle::Item);
    d.c.wrapped(inner.x, inner.y + 160, inner.w, &format!("Logs:\n{}", menu.ctx.external.join("logs").display()), d.s, d.pal.subtext);
    d.button(Rect::new(inner.x, inner.y + inner.h - 76, inner.w, 62), "Return", Action::Back, BtnStyle::Item);
}

fn draw_notice(menu: &mut Menu, d: &mut Draw, w: i32, h: i32) {
    let rect = Rect::new(w / 5, h / 5, w * 3 / 5, h * 3 / 5);
    d.c.rect(Rect::new(0, 0, w, h), (0, 0, 0, 160));
    d.c.rect(rect, d.pal.card);
    d.c.text(rect.x + 20, rect.y + 18, "Notice", d.s + 1, d.pal.text);
    let body = if menu.ctx.external_shared {
        format!(
            "Game folder:\n{}\n\nLogs, resource packs, .hmod files and input live there. Big game data stays in internal app storage.",
            menu.ctx.external.display()
        )
    } else {
        format!(
            "The shared folder /storage/emulated/0/games/com.movtery.zalithlauncher is not writable yet, so this folder is used instead:\n{}\n\nGrant Zalith Reborn all-files access in Android Settings > Apps > Zalith Reborn > Permissions to use the shared folder.",
            menu.ctx.external.display()
        )
    };
    d.c.wrapped(rect.x + 20, rect.y + 60, rect.w - 40, &body, d.s, d.pal.text);
    d.button(
        Rect::new(rect.x + rect.w - 190, rect.y + rect.h - 84, 170, 62),
        "OK",
        Action::NoticeOk,
        BtnStyle::Primary,
    );
}

fn draw_dialog(menu: &mut Menu, d: &mut Draw, w: i32, h: i32) {
    let Some(dialog) = &menu.dialog else { return };
    let rect = Rect::new(w / 4, h / 4, w / 2, h / 2);
    d.c.rect(Rect::new(0, 0, w, h), (0, 0, 0, 160));
    d.c.rect(rect, d.pal.card);
    d.c.text(rect.x + 20, rect.y + 18, &dialog.title, d.s + 1, d.pal.text);
    d.c.wrapped(rect.x + 20, rect.y + 62, rect.w - 40, &dialog.body, d.s, d.pal.text);
    let labels = dialog.buttons.clone();
    let bw = (rect.w - 40) / labels.len().max(1) as i32;
    for (i, label) in labels.iter().enumerate() {
        d.button(
            Rect::new(rect.x + 20 + i as i32 * bw, rect.y + rect.h - 84, bw - 10, 62),
            label,
            Action::DialogButton(i),
            if i == labels.len() - 1 { BtnStyle::Primary } else { BtnStyle::Item },
        );
    }
}

/// The reference keyboard dialog layout (dialog_keyboard): function row,
/// number row, QWERTY rows, modifiers, navigation cluster and numpad,
/// plus a special-key strip and Close / Confirm.
fn draw_keyboard(menu: &mut Menu, d: &mut Draw, w: i32, h: i32) {
    let Some(kb) = &menu.keyboard else { return };
    let panel = Rect::new(w / 20, h / 12, w * 18 / 20, h * 10 / 12);
    d.c.rect(Rect::new(0, 0, w, h), (0, 0, 0, 170));
    d.c.rect(panel, d.pal.card);
    d.c.text(panel.x + 16, panel.y + 12, &kb.title, d.s, d.pal.text);
    let shown = if kb.mask {
        "*".repeat(kb.value.chars().count())
    } else {
        kb.value.clone()
    };
    let field = Rect::new(panel.x + 16, panel.y + 12 + 8 * d.s, panel.w - 32, 52);
    d.c.rect(field, d.pal.item);
    d.c.text(field.x + 10, field.y + (52 - 5 * d.s) / 2, &format!("{shown}_"), d.s, d.pal.text);
    let rows: Vec<Vec<&str>> = vec![
        vec!["Esc", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "Pause", "Insert", "Home"],
        vec!["`", "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "-", "=", "backspace", "End", "PGUp", "PGDn"],
        vec!["tab", "Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P", "[", "]", "\\", "Num Lock", "/", "*"],
        vec!["Caps Lock", "A", "S", "D", "F", "G", "H", "J", "K", "L", ";", "'", "Enter", "7", "8", "9"],
        vec!["Shift", "Z", "X", "C", "V", "B", "N", "M", ",", ".", "/", "Shift", "4", "5", "6"],
        vec!["Ctrl", "Alt", "Space", "Alt", "Ctrl", "Left", "Down", "Right", "Up", "1", "2", "3", "0", "."],
    ];
    let kb_top = field.y + 64;
    let row_h = ((panel.y + panel.h - 84 - kb_top) / rows.len() as i32).max(34);
    for (ri, row) in rows.iter().enumerate() {
        let total_weight: i32 = row
            .iter()
            .map(|k| match *k {
                "Space" => 6,
                "backspace" | "Caps Lock" | "Enter" | "Shift" | "tab" => 2,
                _ => 1,
            })
            .sum();
        let unit = (panel.w - 32) / total_weight.max(1);
        let mut x = panel.x + 16;
        for key in row {
            let weight = match *key {
                "Space" => 6,
                "backspace" | "Caps Lock" | "Enter" | "Shift" | "tab" => 2,
                _ => 1,
            };
            let rect = Rect::new(x, kb_top + ri as i32 * row_h, unit * weight - 4, row_h - 6);
            let label = if kb.shift || kb.caps {
                key.to_string()
            } else {
                key.to_lowercase()
            };
            d.button(rect, &label, Action::KeyboardKey(key.to_string()), BtnStyle::Item);
            x += unit * weight;
        }
    }
    d.button(
        Rect::new(panel.x + 16, panel.y + panel.h - 76, 170, 60),
        "Close",
        Action::KeyboardClose,
        BtnStyle::Item,
    );
    d.button(
        Rect::new(panel.x + panel.w - 200, panel.y + panel.h - 76, 184, 60),
        "Confirm",
        Action::KeyboardConfirm,
        BtnStyle::Primary,
    );
}

fn shifted(key: &str) -> String {
    match key {
        "`" => "~",
        "1" => "!",
        "2" => "@",
        "3" => "#",
        "4" => "$",
        "5" => "%",
        "6" => "^",
        "7" => "&",
        "8" => "*",
        "9" => "(",
        "0" => ")",
        "-" => "_",
        "=" => "+",
        "[" => "{",
        "]" => "}",
        "\\" => "|",
        ";" => ":",
        "'" => "\"",
        "," => "<",
        "." => ">",
        "/" => "?",
        other => other,
    }
    .to_string()
}

// ---------------------------------------------------------------- actions

fn go(menu: &mut Menu, screen: Screen) {
    menu.screen = screen;
    menu.scroll = 0;
    menu.dirty = true;
    match menu.screen {
        Screen::Files | Screen::Hmods => {
            if menu.screen == Screen::Hmods {
                menu.file_root = 0;
                menu.file_cwd = PathBuf::from("hmods");
            }
            refresh_files(menu);
        }
        Screen::ControlManager => {
            menu.control_layouts = control_layout_names(&menu.ctx.external);
        }
        _ => {}
    }
}

/// What the player's own imported Java Edition files look like right
/// now: ready to assemble, or the exact pieces still missing. This is
/// the same layout lib.rs assembles from (`input/<version>.jar` +
/// `input/assets/indexes/<id>.json` + `input/assets/objects/...`, or a
/// pre-assembled `input/resources/`), checked in the menu so importing
/// is never a dead end: before this, the menu never looked at `input/`,
/// so even a complete import bounced back to the ownership dialog and
/// Play could never reach the assemble in lib.rs.
fn import_status(menu: &Menu) -> (bool, Vec<String>) {
    let input = menu.ctx.external.join("input");
    if input.join("resources/horizon-resources.json").is_file() {
        return (true, Vec::new());
    }
    let mut missing = Vec::new();
    let jar = input.join(format!("{}.jar", menu.ctx.version));
    if !jar.is_file() {
        missing.push(format!("{}.jar", menu.ctx.version));
    }
    let indexes = input.join("assets/indexes");
    let index_ok = indexes.join("36.json").is_file() || {
        let jsons: Vec<_> = fs::read_dir(&indexes)
            .map(|r| {
                r.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|e| e == "json"))
                    .collect()
            })
            .unwrap_or_default();
        jsons.len() == 1
    };
    if !index_ok {
        missing.push("assets/indexes/36.json".into());
    }
    if count_files_capped(&input.join("assets/objects"), 1) == 0 {
        missing.push("assets/objects/ (asset store)".into());
    }
    if !menu.ctx.facts_present {
        missing.push(format!("horizon-facts-{}.zip", menu.ctx.version));
    }
    (missing.is_empty(), missing)
}

fn count_files_capped(dir: &Path, cap: usize) -> usize {
    let mut count = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        if let Ok(entries) = fs::read_dir(&d) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    count += 1;
                    if count >= cap {
                        return count;
                    }
                }
            }
        }
    }
    count
}

fn import_dir(menu: &Menu) -> PathBuf {
    menu.ctx.external.join("input")
}

fn microsoft_download_account(menu: &Menu) -> Option<Account> {
    // The account that plays and the account that may download Mojang's
    // files are separate: an Ely.by/offline player with an owning
    // Microsoft account also saved still downloads automatically, then
    // plays as the selected account.
    // A Microsoft account already known to own Java Edition wins over
    // one known not to; unknown accounts are tried (the download gate
    // re-verifies ownership with Mojang before fetching anything).
    let known_owner = AccountStore::open(&menu.ctx.internal).ok().and_then(|store| {
        menu.accounts
            .iter()
            .find(|a| {
                a.kind == AccountKind::Microsoft
                    && matches!(store.last_known_owns_java(a), Some((true, _)))
            })
            .cloned()
    });
    known_owner
        .or_else(|| {
            menu.accounts
                .get(menu.selected_account)
                .filter(|a| a.kind == AccountKind::Microsoft)
                .cloned()
        })
        .or_else(|| {
            menu.accounts
                .iter()
                .find(|a| a.kind == AccountKind::Microsoft)
                .cloned()
        })
}

fn show_ownership_needed(menu: &mut Menu, account_name: &str, kind: AccountKind) {
    go(menu, Screen::Account);
    menu.status.clear();
    menu.confirm(
        "Download Minecraft",
        format!(
            "Login complete: {account_name} ({}). Minecraft files are not on this phone yet, and {} accounts cannot download Mojang files.\n\n1) Add a Microsoft account that owns Java Edition: the download then starts automatically, and you still play as {account_name}.\n\n2) Or import your own Java Edition files into:\n{}\n({}.jar + assets/indexes/36.json + assets/objects/) and tap Check Imported Files.",
            kind.label(),
            kind.label(),
            import_dir(menu).display(),
            menu.ctx.version
        ),
        vec![
            ("Return", Action::None),
            ("Import own files", Action::ImportOwnFiles),
            ("Add Microsoft Account", Action::AddMicrosoft),
        ],
    );
}

fn show_microsoft_not_configured(menu: &mut Menu) {
    go(menu, Screen::Account);
    menu.status.clear();
    menu.confirm(
        "Microsoft Account",
        format!(
            "Microsoft sign-in is not configured in this build yet. The Azure app id belongs in the build variable MINECRAFT_MSA_CLIENT_ID, or on this device in:\n{}\n\nEly.by/offline login still works. For the game files, either enter the Azure app id and add an owning Microsoft account (download then starts automatically), or import your own Java Edition files into:\n{}\n({}.jar + assets/indexes/36.json + assets/objects/) and tap Check Imported Files.",
            crate::account::client_id_config_path(&menu.ctx.external).display(),
            import_dir(menu).display(),
            menu.ctx.version
        ),
        vec![
            ("Return", Action::None),
            ("Import own files", Action::ImportOwnFiles),
            ("Enter Azure app id", Action::AddMicrosoft),
        ],
    );
}

fn show_facts_missing(menu: &mut Menu) {
    // Normal builds bundle the Horizon facts archive inside the APK and
    // extract it before the menu, so this is a broken/old build or a
    // failed extraction, not a step for the player.
    go(menu, Screen::GameDownload);
    menu.game_progress = None;
    menu.game_download_error =
        "Minecraft files are downloaded, but the bundled Horizon facts archive could not be read, so resources cannot assemble yet. Update/reinstall this app build; importing horizon-facts-26.4.1.zip into input/ is only a test fallback.".into();
}

/// The final first-run flow Ben ordered (install -> login -> download ->
/// game), with no manual package step:
/// - resources already assembled: Home;
/// - no account: the Account/login screen first;
/// - an owning/unknown Microsoft account saved: the game-download screen
///   starts immediately and resumes verified files;
/// - Ely.by/offline only: login screen plus the ownership explanation,
///   because those accounts cannot lawfully fetch Mojang's files.
fn begin_first_run(menu: &mut Menu) {
    if menu.ctx.resources_ready {
        return;
    }
    // Own files imported while the app was closed: assemble and play
    // straight away (lib.rs runs the assemble), as the selected account.
    let (imported, _) = import_status(menu);
    menu.import_ready = imported;
    if imported && !menu.accounts.is_empty() {
        // Auto-assemble once per imported jar: if assemble failed last
        // open (incomplete object subset), reopening must land on the
        // panel with a manual Assemble & Play retry, not loop straight
        // back into the no-resources screen.
        let jar = import_dir(menu).join(format!("{}.jar", menu.ctx.version));
        let stamp = fs::metadata(&jar).map(|m| m.len()).unwrap_or(0).to_string();
        let marker = menu.ctx.external.join("config/import-auto-attempt.txt");
        if fs::read_to_string(&marker).map(|t| t.trim().to_string()).ok().as_deref()
            != Some(stamp.as_str())
        {
            let _ = fs::create_dir_all(marker.parent().unwrap_or(&menu.ctx.external));
            let _ = fs::write(&marker, &stamp);
            finish_play(menu);
            return;
        }
        go(menu, Screen::Account);
        return;
    }
    match menu.first_run_state() {
        FirstRunState::Ready | FirstRunState::ReadyToAssemble => {}
        FirstRunState::NeedsAccount => {
            go(menu, Screen::Account);
            menu.status.clear();
        }
        FirstRunState::MicrosoftNotConfigured => show_microsoft_not_configured(menu),
        FirstRunState::ReadyToDownload { .. } => start_game_download(menu, true),
        FirstRunState::NeedsOwnership { account_name, kind } => {
            if microsoft_download_account(menu).is_some()
                && crate::account::microsoft_client_id(&menu.ctx.external).is_some()
            {
                start_game_download(menu, true);
            } else if crate::account::microsoft_client_id(&menu.ctx.external).is_none()
                && menu.accounts.iter().any(|a| a.kind == AccountKind::Microsoft)
            {
                show_microsoft_not_configured(menu);
            } else {
                show_ownership_needed(menu, &account_name, kind);
            }
        }
        FirstRunState::DownloadedNeedsFacts => show_facts_missing(menu),
    }
}

/// Called after every successful login/account selection. While game
/// resources are missing this moves straight to the automatic download
/// (or straight into assemble+game when files are already complete);
/// it never waits for a separate Launch Game press.
fn after_login(menu: &mut Menu, account: &Account) {
    menu.reload_accounts();
    menu.status.clear();
    if !menu.ctx.resources_ready && import_status(menu).0 {
        menu.auth_status = format!("Login Complete: {}", account.name);
        finish_play(menu);
        return;
    }
    if menu.ctx.resources_ready {
        menu.toast(format!("Login Complete: {}", account.name));
        return;
    }
    match menu.first_run_state() {
        FirstRunState::Ready | FirstRunState::ReadyToAssemble => {
            menu.auth_status = format!("Login Complete: {}", account.name);
            finish_play(menu);
        }
        FirstRunState::ReadyToDownload { .. } => start_game_download(menu, true),
        FirstRunState::NeedsAccount => {
            go(menu, Screen::Account);
            menu.status.clear();
        }
        FirstRunState::MicrosoftNotConfigured => show_microsoft_not_configured(menu),
        FirstRunState::NeedsOwnership { account_name, kind } => {
            if microsoft_download_account(menu).is_some()
                && crate::account::microsoft_client_id(&menu.ctx.external).is_some()
            {
                start_game_download(menu, true);
            } else {
                show_ownership_needed(menu, &account_name, kind);
            }
        }
        FirstRunState::DownloadedNeedsFacts => show_facts_missing(menu),
    }
}

fn start_play(menu: &mut Menu) {
    if !menu.ctx.resources_ready && import_status(menu).0 {
        finish_play(menu);
        return;
    }
    if !menu.ctx.resources_ready {
        match menu.first_run_state() {
            FirstRunState::Ready | FirstRunState::ReadyToAssemble => {}
            FirstRunState::ReadyToDownload { .. } => {
                start_game_download(menu, true);
                return;
            }
            FirstRunState::NeedsAccount => {
                go(menu, Screen::Account);
                menu.status.clear();
                return;
            }
            FirstRunState::MicrosoftNotConfigured => {
                show_microsoft_not_configured(menu);
                return;
            }
            FirstRunState::NeedsOwnership { account_name, kind } => {
                if microsoft_download_account(menu).is_some()
                    && crate::account::microsoft_client_id(&menu.ctx.external).is_some()
                {
                    start_game_download(menu, true);
                } else {
                    show_ownership_needed(menu, &account_name, kind);
                }
                return;
            }
            FirstRunState::DownloadedNeedsFacts => {
                show_facts_missing(menu);
                return;
            }
        }
    }
    // Reference behaviour: launching without a Microsoft account warns
    // first; offline/other accounts are a backup, not a replacement.
    let has_microsoft = menu.accounts.iter().any(|a| a.kind == AccountKind::Microsoft);
    if !has_microsoft {
        menu.confirm(
            "Tip",
            "Please log in with at least one Minecraft premium account, we do not encourage launching Minecraft without a premium account.\n\nOffline accounts are a backup solution for players who cannot connect to the internet, not for players without a premium account.".into(),
            vec![
                ("Return", Action::None),
                ("Ignore and continue", Action::DialogButton(usize::MAX)),
            ],
        );
        return;
    }
    finish_play(menu);
}

fn finish_play(menu: &mut Menu) {
    // Account launch arguments (--session-file / --name) are added by
    // lib.rs from the sealed account store after the menu returns.
    menu.done = Some(Outcome::Play(Launch {
        extra_args: vec![
            "--render-distance".to_string(),
            menu.setting_i32("render_distance").clamp(2, 32).to_string(),
        ],
        worker_threads: menu.setting_i32("worker_threads").clamp(1, 16) as u32,
    }));
}

fn start_game_download(menu: &mut Menu, auto_launch: bool) {
    if menu.game_download_rx.is_some() {
        go(menu, Screen::GameDownload);
        return;
    }
    let Some(account) = microsoft_download_account(menu) else {
        let (name, kind) = menu
            .accounts
            .get(menu.selected_account)
            .map(|a| (a.name.clone(), a.kind))
            .unwrap_or_else(|| ("No account".into(), AccountKind::Offline));
        show_ownership_needed(menu, &name, kind);
        return;
    };
    let client_id = crate::account::microsoft_client_id(&menu.ctx.external);
    if client_id.is_none() {
        show_microsoft_not_configured(menu);
        return;
    }
    let internal = menu.ctx.internal.clone();
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_thread = cancel.clone();
    let (tx, rx) = channel();
    menu.game_download_rx = Some(rx);
    menu.game_download_cancel = Some(cancel);
    menu.auto_launch_after_download = auto_launch;
    menu.game_download_error.clear();
    menu.game_progress = Some(download::Progress {
        phase: "Checking Java Edition ownership".into(),
        ..download::Progress::default()
    });
    menu.progress = None;
    go(menu, Screen::GameDownload);
    std::thread::spawn(move || {
        let progress_tx = tx.clone();
        let result = AccountStore::open(&internal).and_then(|mut store| {
            download::download_first_time(
                &internal,
                &mut store,
                client_id.as_deref(),
                &account,
                DownloadScope::Essential,
                &cancel_thread,
                &|progress| {
                    let _ = progress_tx.send(GameDownloadMsg::Progress(progress.clone()));
                },
                &|_| {},
            )
        });
        match result {
            Ok(()) => {
                let _ = tx.send(GameDownloadMsg::Done);
            }
            Err(e) => {
                let _ = tx.send(GameDownloadMsg::Failed(e));
            }
        }
    });
}

fn install_local_download(menu: &mut Menu) {
    let input = menu.ctx.external.join("input");
    let mut files: Vec<PathBuf> = fs::read_dir(&input)
        .map(|r| r.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect())
        .unwrap_or_default();
    files.sort();
    let Some(src) = files.last().cloned() else {
        menu.toast(format!("Put a file in {} first, then Install from local", input.display()));
        return;
    };
    let dest_dir = match menu.download_tab {
        0 => menu.ctx.external.join("resourcepacks"),
        1 => menu.ctx.external.join("world-downloads"),
        _ => menu.ctx.external.join("shaderpacks"),
    };
    let _ = fs::create_dir_all(&dest_dir);
    let dest = dest_dir.join(src.file_name().unwrap_or_default());
    match fs::copy(&src, &dest) {
        Ok(_) => {
            if menu.download_tab == 1 && dest.extension().is_some_and(|x| x == "zip") {
                let name = dest.file_stem().unwrap_or_default().to_string_lossy().to_string();
                let save = menu.ctx.game_dir.join("saves").join(&name);
                match unzip_to(&dest, &save) {
                    Ok(n) => menu.toast(format!("World unpacked ({n} files) to saves/{name}")),
                    Err(e) => menu.toast(e),
                }
            } else {
                menu.toast(format!("Installed {}", dest.display()));
            }
        }
        Err(e) => menu.toast(format!("Install from local failed: {e}")),
    }
}

fn handle_action(menu: &mut Menu, action: Action) {
    menu.dirty = true;
    match action {
        Action::None => {}
        Action::Go(screen) => go(menu, screen),
        Action::Back => {
            let target = match menu.screen {
                Screen::VersionManager | Screen::VersionConfig => Screen::VersionList,
                Screen::ControlEditor => Screen::ControlManager,
                _ => Screen::Home,
            };
            go(menu, target);
        }
        Action::Play => start_play(menu),
        Action::OpenDownload => go(menu, Screen::Download),
        Action::OpenSettings => go(menu, Screen::Settings),
        Action::VersionRow => go(menu, Screen::VersionList),
        Action::VersionManagerGear => go(menu, Screen::VersionManager),
        Action::AccountRow => go(menu, Screen::Account),
        Action::NoticeOk => {
            menu.notice = false;
            menu.settings.insert("notice_seen".into(), "1".into());
            menu.save_settings();
        }
        Action::AddMicrosoft => {
            // Adding an owning Microsoft account only to download must
            // not switch who plays: remember an Ely.by/offline player
            // and restore them after sign-in (download still automatic,
            // then play as them, no re-download).
            menu.restore_account_id = menu
                .accounts
                .get(menu.selected_account)
                .filter(|a| a.kind != AccountKind::Microsoft)
                .map(|a| a.id());
            match crate::account::microsoft_client_id(&menu.ctx.external) {
                None => menu.open_keyboard(
                    "Microsoft Account - Azure app id (stored only on this device)",
                    String::new(),
                    false,
                    KbTarget::AzureId,
                ),
                Some(client_id) => {
                    let (tx, rx) = channel();
                    let cancel = Arc::new(AtomicBool::new(false));
                    menu.auth_rx = Some(rx);
                    menu.auth_cancel = Some(cancel.clone());
                    menu.auth_status = "Start Login!".into();
                    let internal = menu.ctx.internal.clone();
                    std::thread::spawn(move || {
                        microsoft_login(internal, client_id, cancel, tx)
                    });
                }
            }
        }
        Action::CancelAuth => {
            if let Some(cancel) = &menu.auth_cancel {
                cancel.store(true, Ordering::Relaxed);
            }
            menu.auth_status = "Cancelling sign-in".into();
        }
        Action::CancelGameDownload => {
            if let Some(cancel) = &menu.game_download_cancel {
                cancel.store(true, Ordering::Relaxed);
            }
            if let Some(progress) = &mut menu.game_progress {
                progress.phase = "Cancelling download".into();
            }
        }
        Action::ResumeGameDownload => start_game_download(menu, true),
        Action::ImportOwnFiles => {
            let (ready, missing) = import_status(menu);
            if ready {
                finish_play(menu);
            } else {
                menu.confirm(
                    "Import Own Java Edition Files",
                    format!(
                        "Copy your own Minecraft {} Java Edition files into this folder:\n{}\n\nNeeded there:\n{}.jar\nassets/indexes/36.json\nassets/objects/ (the asset store)\n\nStill missing now: {}\n\nWhen the copy finishes, tap Check Imported Files: resources assemble automatically and the game starts as your selected account. Reopening the app also detects them.",
                        menu.ctx.version,
                        import_dir(menu).display(),
                        menu.ctx.version,
                        missing.join(", ")
                    ),
                    vec![
                        ("Return", Action::None),
                        ("Open Input Folder", Action::OpenInputFolder),
                        ("Check Imported Files", Action::CheckImport),
                    ],
                );
            }
        }
        Action::CheckImport => {
            let (ready, missing) = import_status(menu);
            menu.import_ready = ready;
            if ready {
                finish_play(menu);
            } else {
                menu.confirm(
                    "Import Own Java Edition Files",
                    format!(
                        "Not complete yet in:\n{}\n\nStill missing: {}\n\nCopy those from your own Java Edition install, then check again.",
                        import_dir(menu).display(),
                        missing.join(", ")
                    ),
                    vec![
                        ("Return", Action::None),
                        ("Open Input Folder", Action::OpenInputFolder),
                        ("Check Again", Action::CheckImport),
                    ],
                );
            }
        }
        Action::OpenInputFolder => {
            menu.file_root = 0;
            menu.file_cwd = PathBuf::from("input");
            go(menu, Screen::Files);
        }
        Action::AddOffline => {
            menu.open_keyboard("Offline Account - Username", String::new(), false, KbTarget::OfflineName)
        }
        Action::AddOtherServer => {
            // Reference other-login: auth server choice, then email +
            // password. Ely.by is the server Ben asked for.
            menu.confirm(
                "Auth Server",
                "Ely.by\nUnified Passport and custom Yggdrasil servers need their server address; Ely.by is ready now.".into(),
                vec![("Return", Action::None), ("Ely.by", Action::DialogButton(usize::MAX - 1))],
            );
        }
        Action::SelectAccount(i) => {
            if let Some(account) = menu.accounts.get(i).cloned() {
                match AccountStore::open(&menu.ctx.internal)
                    .and_then(|mut store| store.select(&account.id()))
                {
                    Ok(()) => after_login(menu, &account),
                    Err(e) => menu.toast(e),
                }
            }
        }
        Action::DeleteAccount(i) => {
            menu.confirm(
                "Delete",
                "This account will be removed from the launcher, are you sure you want to do this?".into(),
                vec![("Return", Action::None), ("Confirm", Action::DialogButton(i))],
            );
            menu.settings.insert("pending_delete_account".into(), i.to_string());
        }
        Action::SettingTab(i) => {
            menu.setting_tab = i;
            menu.scroll = 0;
        }
        Action::SettingToggle(idx) => {
            if let Some(def) = SETTINGS.get(idx) {
                let next = if menu.setting_bool(def.key) { "0" } else { "1" };
                menu.settings.insert(def.key.into(), next.into());
                menu.save_settings();
            }
        }
        Action::SettingStep(idx, dir) => {
            if let Some(def) = SETTINGS.get(idx) {
                if let SettingKind::Range(min, max, step) = def.kind {
                    let next = (menu.setting_i32(def.key) + dir * step).clamp(min, max);
                    menu.settings.insert(def.key.into(), next.to_string());
                    menu.save_settings();
                }
            }
        }
        Action::SettingChoice(idx) => {
            if let Some(def) = SETTINGS.get(idx) {
                if let SettingKind::Choice(options) = def.kind {
                    let next = (menu.setting_i32(def.key) + 1).rem_euclid(options.len() as i32);
                    menu.settings.insert(def.key.into(), next.to_string());
                    menu.save_settings();
                }
            }
        }
        Action::SettingAction(idx) => {
            if idx == usize::MAX {
                menu.controller_map.clear();
                write_kv(&menu.ctx.external.join("config/controller-map.txt"), &menu.controller_map);
                menu.toast("Controller mapping has been reset");
                return;
            }
            let Some(def) = SETTINGS.get(idx) else { return };
            match def.key {
                "custom_mouse" => go(menu, Screen::CustomMouse),
                "custom_background" => go(menu, Screen::CustomBackground),
                "remap_controller" => go(menu, Screen::ControllerRemap),
                "wipe_controller" => {
                    menu.controller_map.clear();
                    write_kv(&menu.ctx.external.join("config/controller-map.txt"), &menu.controller_map);
                    menu.toast("Controller mapping has been reset");
                }
                "custom_info" => menu.open_keyboard(
                    "Custom Info",
                    menu.settings.get("custom_info_text").cloned().unwrap_or_default(),
                    false,
                    KbTarget::CustomInfo,
                ),
                "game_menu_memory_text" => menu.open_keyboard(
                    "Memory Info Prefix Text",
                    menu.settings.get("memory_text").cloned().unwrap_or_default(),
                    false,
                    KbTarget::MemoryText,
                ),
                "check_updates" => check_nightly(menu),
                "clear_cache" => {
                    let cache = menu.ctx.internal.join("cache");
                    let size = dir_size(&cache);
                    let _ = fs::remove_dir_all(&cache);
                    if size == 0 {
                        menu.toast("No cache files were found.");
                    } else {
                        menu.toast(format!(
                            "Cleaning complete. A total of {} of cache files were cleared this time.",
                            human_size(size)
                        ));
                    }
                }
                "allow_notifications" => {
                    menu.toast("Notification permission is granted in Android Settings > Apps > Minecraft > Notifications");
                }
                _ => {}
            }
        }
        Action::Scroll(delta) => {
            menu.scroll = (menu.scroll + delta).max(0);
        }
        Action::DownloadTab(i) => {
            menu.download_tab = i;
            menu.download_items.clear();
            menu.scroll = 0;
        }
        Action::DownloadSearch => {
            menu.open_keyboard("Search Name", menu.download_query.clone(), false, KbTarget::SearchDownload)
        }
        Action::DownloadItem(i) => {
            if let Some(item) = menu.download_items.get(i).cloned() {
                menu.confirm(
                    &item.title,
                    format!(
                        "Author: {}\nDownloads: {}\n\n{}",
                        item.author, item.downloads, item.description
                    ),
                    vec![("Return", Action::None), ("Download", Action::DownloadInstall(i))],
                );
            }
        }
        Action::DownloadLocal => install_local_download(menu),
        Action::DownloadInstall(i) => {
            if let Some(item) = menu.download_items.get(i).cloned() {
                let dest = match menu.download_tab {
                    0 => menu.ctx.external.join("resourcepacks"),
                    1 => menu.ctx.external.join("world-downloads"),
                    _ => menu.ctx.external.join("shaderpacks"),
                };
                let (tx, rx) = channel();
                menu.download_rx = Some(rx);
                menu.progress = Some(format!("Downloading {}", item.title));
                std::thread::spawn(move || modrinth_install(item, dest, tx));
            }
        }
        Action::FileRoot(i) => {
            menu.file_root = i;
            menu.file_cwd = PathBuf::new();
            refresh_files(menu);
        }
        Action::FileOpen(i) => {
            if menu.file_multi {
                if let Some(sel) = menu.file_selected.get_mut(i) {
                    *sel = !*sel;
                }
                let count = menu.file_selected.iter().filter(|s| **s).count();
                menu.toast(format!("Currently selected a total of {count} items"));
                return;
            }
            if let Some(entry) = menu.file_entries.get(i) {
                if entry.is_dir {
                    menu.file_cwd.push(&entry.name);
                    menu.scroll = 0;
                    refresh_files(menu);
                } else {
                    menu.toast(format!("{} ({})", entry.name, human_size(entry.size)));
                }
            }
        }
        Action::FileUp => {
            menu.file_cwd.pop();
            refresh_files(menu);
        }
        Action::FileCreateFolder => {
            menu.open_keyboard("Insert folder name", String::new(), false, KbTarget::NewFolder)
        }
        Action::FileAdd => {
            // Import = copy the newest file from input/ into this folder
            // (no system file picker without Java; the folder is the
            // documented drop point).
            let input = menu.ctx.external.join("input");
            let mut files: Vec<PathBuf> = fs::read_dir(&input)
                .map(|r| r.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect())
                .unwrap_or_default();
            files.sort();
            match files.last() {
                Some(src) => {
                    let root = if menu.file_root == 0 { &menu.ctx.external } else { &menu.ctx.game_dir };
                    let dest = root.join(&menu.file_cwd).join(src.file_name().unwrap_or_default());
                    match fs::copy(src, &dest) {
                        Ok(_) => {
                            menu.toast("File added successfully");
                            refresh_files(menu);
                        }
                        Err(e) => menu.toast(format!("Add file failed: {e}")),
                    }
                }
                None => menu.toast(format!("Put a file in {} first, then Add file", input.display())),
            }
        }
        Action::FileSearch => {
            menu.open_keyboard("Search", menu.file_query.clone(), false, KbTarget::SearchFiles)
        }
        Action::FileMultiToggle => {
            menu.file_multi = !menu.file_multi;
            if !menu.file_multi {
                menu.file_selected.iter_mut().for_each(|s| *s = false);
            }
        }
        Action::FileSelectAll => {
            let all = menu.file_selected.iter().all(|s| *s);
            menu.file_selected.iter_mut().for_each(|s| *s = !all);
        }
        Action::FileDeleteSelected => {
            menu.confirm(
                "Delete selected items?",
                "This operation will permanently delete all selected items, please proceed with caution!".into(),
                vec![("Return", Action::None), ("Confirm", Action::DialogButton(usize::MAX - 2))],
            );
        }
        Action::FileRename(i) => {
            if let Some(entry) = menu.file_entries.get(i) {
                let name = entry.name.clone();
                menu.open_keyboard("Rename", name, false, KbTarget::RenameFile(i));
            }
        }
        Action::FileDelete(i) => {
            if let Some(entry) = menu.file_entries.get(i) {
                let (name, is_dir) = (entry.name.clone(), entry.is_dir);
                menu.settings.insert("pending_delete_file".into(), i.to_string());
                menu.confirm(
                    "Delete",
                    if is_dir {
                        "Are you sure you want to delete this folder?\nWhen deleting a folder, all files inside this folder will be deleted as well.".into()
                    } else {
                        format!("Are you sure you want to delete this file?\n{name}")
                    },
                    vec![("Return", Action::None), ("Confirm", Action::DialogButton(usize::MAX - 3))],
                );
            }
        }
        Action::HmodToggle(i) => {
            if let Some(entry) = menu.file_entries.get(i) {
                let dir = menu.ctx.external.join("hmods");
                let from = dir.join(&entry.name);
                let to = if entry.name.ends_with(".hmod") {
                    dir.join(format!("{}.disabled", entry.name))
                } else {
                    dir.join(entry.name.trim_end_matches(".disabled"))
                };
                match fs::rename(&from, &to) {
                    Ok(()) => refresh_files(menu),
                    Err(e) => menu.toast(format!("Disable/Enable failed: {e}")),
                }
            }
        }
        Action::HmodDelete(i) => {
            if let Some(entry) = menu.file_entries.get(i) {
                let path = menu.ctx.external.join("hmods").join(&entry.name);
                match fs::remove_file(&path) {
                    Ok(()) => refresh_files(menu),
                    Err(e) => menu.toast(format!("Delete failed: {e}")),
                }
            }
        }
        Action::ControlLayoutRow(i) => {
            if let Some(name) = menu.control_layouts.get(i).cloned() {
                menu.controls = load_controls(&layout_path(menu, &name));
                menu.settings.insert("editing_control_layout".into(), name);
                menu.editor_selected = None;
                menu.editor_dirty = false;
                go(menu, Screen::ControlEditor);
            }
        }
        Action::ControlCreate => {
            let name = format!("Layout {}", now() % 100_000);
            menu.controls = default_controls();
            save_controls(&menu.ctx.external.join("controls").join(format!("{name}.txt")), &menu.controls);
            menu.control_layouts = control_layout_names(&menu.ctx.external);
            menu.toast(format!("Create New Control Layout: {name}"));
        }
        Action::ControlImport => {
            let input = menu.ctx.external.join("input");
            let mut copied = 0;
            if let Ok(entries) = fs::read_dir(&input) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if name.ends_with(".txt") || name.ends_with(".json") {
                        let dest = menu.ctx.external.join("controls").join(&name);
                        if fs::copy(entry.path(), &dest).is_ok() {
                            copied += 1;
                        }
                    }
                }
            }
            menu.control_layouts = control_layout_names(&menu.ctx.external);
            menu.toast(if copied > 0 {
                format!("Imported {copied} control layout file(s)")
            } else {
                format!("Put a control layout file in {} first", input.display())
            });
        }
        Action::ControlSearch => {
            menu.open_keyboard("Search", menu.control_query.clone(), false, KbTarget::SearchControls)
        }
        Action::ControlSetDefault(i) => {
            if let Some(name) = menu.control_layouts.get(i).cloned() {
                menu.settings.insert("default_control_layout".into(), name.clone());
                menu.save_settings();
                menu.toast(format!("Default Control Layout: {name}"));
            }
        }
        Action::ControlDelete(i) => {
            if let Some(name) = menu.control_layouts.get(i).cloned() {
                if name == "Default Control Layout" {
                    menu.toast("The default control layout cannot be deleted");
                } else {
                    let _ = fs::remove_file(menu.ctx.external.join("controls").join(format!("{name}.txt")));
                    menu.control_layouts = control_layout_names(&menu.ctx.external);
                }
            }
        }
        Action::ControlEditInfo(i) => {
            if let Some(name) = menu.control_layouts.get(i).cloned() {
                menu.settings.insert("editing_control_layout".into(), name.clone());
                menu.confirm(
                    "Edit Control Layout",
                    format!(
                        "File Name: {name}.txt\nLayout Name: {name}\nLayout Version: 8\nAuthor: -\nDescription: {}",
                        if name == "Default Control Layout" {
                            "This is the default control layout file. Click to manipulate this layout."
                        } else {
                            "This control layout has no description"
                        }
                    ),
                    vec![("Return", Action::None), ("Edit", Action::ControlLayoutRow(i))],
                );
            }
        }
        Action::EditorButton(i) => {
            menu.editor_selected = Some(i);
        }
        Action::EditorAdd(kind) => {
            let mut b = match kind {
                "drawer" => ControlButton::new("Drawer", -2, 0.45, 0.40, 0.12, 0.08),
                "joystick" => ControlButton::new("Joystick", 0, 0.08, 0.65, 0.14, 0.22),
                "sub" => ControlButton::new("Sub", 69, 0.50, 0.45, 0.08, 0.08),
                _ => ControlButton::new("Button", 69, 0.45, 0.45, 0.10, 0.08),
            };
            if kind == "joystick" {
                b.swipeable = true;
            }
            menu.controls.push(b);
            menu.editor_selected = Some(menu.controls.len() - 1);
            menu.editor_dirty = true;
        }
        Action::EditorSave => save_editor(menu, false),
        Action::EditorSaveExit => save_editor(menu, true),
        Action::EditorExport => {
            let name = menu
                .settings
                .get("editing_control_layout")
                .cloned()
                .unwrap_or_else(|| "Default Control Layout".into());
            let dest = menu.ctx.external.join(format!("{name}-shared.txt"));
            save_controls(&dest, &menu.controls);
            menu.toast(format!("Save and Share: {}", dest.display()));
        }
        Action::EditorLoad => {
            let name = menu
                .settings
                .get("editing_control_layout")
                .cloned()
                .unwrap_or_else(|| "Default Control Layout".into());
            menu.controls = load_controls(&layout_path(menu, &name));
            menu.editor_dirty = false;
            menu.toast("Load");
        }
        Action::EditorExit => {
            if menu.editor_dirty {
                menu.confirm(
                    "Exit?",
                    "The current modifications will not be saved. Are you sure you want to exit directly?".into(),
                    vec![("Return", Action::None), ("Confirm", Action::DialogButton(usize::MAX - 4))],
                );
            } else {
                go(menu, Screen::ControlManager);
            }
        }
        Action::EditorSelectDefault => go(menu, Screen::ControlManager),
        Action::EditField(field) => edit_field(menu, field),
        Action::BackgroundTarget(i) => menu.background_target = i,
        Action::BackgroundAdd => {
            let dir = menu.ctx.external.join("backgrounds");
            let _ = fs::create_dir_all(&dir);
            menu.toast(format!("Put PNG files in {}", dir.display()));
        }
        Action::MouseAdd => {
            let dir = menu.ctx.external.join("mouse");
            let _ = fs::create_dir_all(&dir);
            menu.toast(format!("Put PNG files in {}", dir.display()));
        }
        Action::BackgroundSelect(i) => {
            let files = image_files(&menu.ctx.external.join("backgrounds"));
            if let Some(name) = files.get(i) {
                let key = if menu.background_target == 0 { "background_main" } else { "background_game" };
                menu.settings.insert(key.into(), name.clone());
                menu.save_settings();
                menu.background_image = load_image(&menu.ctx.external.join("backgrounds").join(name));
                menu.toast(format!(
                    "Successfully set background image for {}: {name}",
                    if menu.background_target == 0 { "Main Menu" } else { "In-Game Interface" }
                ));
            }
        }
        Action::BackgroundReset => {
            let key = if menu.background_target == 0 { "background_main" } else { "background_game" };
            menu.settings.remove(key);
            menu.save_settings();
            menu.background_image = None;
            menu.toast("Reset background image");
        }
        Action::MouseSelect(i) => {
            let files = image_files(&menu.ctx.external.join("mouse"));
            if let Some(name) = files.get(i) {
                menu.settings.insert("virtual_mouse".into(), name.clone());
                menu.save_settings();
                menu.toast(format!("Successfully set virtual mouse: {name}"));
            }
        }
        Action::AboutPage(i) => menu.about_page = i,
        Action::AboutLink(which) => {
            let text = match which {
                "gpl" => "GPL v3 - https://www.gnu.org/licenses/gpl-3.0.html",
                "github" => "Github - https://github.com/horizon-rust/horizon",
                "qq" => "QQ group link is not part of this personal Minecraft build",
                "discord" => "Discord link is not part of this personal Minecraft build",
                _ => "Support My Development - thank you very much!",
            };
            menu.confirm("Access Link", format!("Will access this link in the browser:\n{text}"), vec![("OK", Action::None)]);
        }
        Action::RemapRow(i) => menu.remap_capture = Some(i),
        Action::VersionShortcut(i) => match i {
            0 => go(menu, Screen::Hmods),
            1 => {
                menu.file_root = 1;
                menu.file_cwd = PathBuf::new();
                go(menu, Screen::Files);
            }
            2 => {
                menu.file_root = 0;
                menu.file_cwd = PathBuf::from("resourcepacks");
                go(menu, Screen::Files);
            }
            3 => {
                menu.file_root = 1;
                menu.file_cwd = PathBuf::from("saves");
                go(menu, Screen::Files);
            }
            4 => {
                menu.file_root = 0;
                menu.file_cwd = PathBuf::from("shaderpacks");
                go(menu, Screen::Files);
            }
            5 => {
                menu.file_root = 1;
                menu.file_cwd = PathBuf::from("screenshots");
                go(menu, Screen::Files);
            }
            6 => go(menu, Screen::Logs),
            _ => {
                menu.file_root = 0;
                menu.file_cwd = PathBuf::from("crash-reports");
                go(menu, Screen::Files);
            }
        },
        Action::VersionConfigField(field) => match field {
            "search" => menu.open_keyboard("Search", menu.version_query.clone(), false, KbTarget::SearchVersion),
            "isolation" => {
                let next = if menu.setting_bool("version_isolation") { "0" } else { "1" };
                menu.settings.insert("version_isolation".into(), next.into());
                menu.save_settings();
            }
            "control" => go(menu, Screen::ControlManager),
            "path" => {
                menu.file_root = 0;
                menu.file_cwd = PathBuf::new();
                go(menu, Screen::Files);
            }
            "renderer" => {
                let next = (menu.setting_i32("renderer") + 1).rem_euclid(3);
                menu.settings.insert("renderer".into(), next.to_string());
                menu.save_settings();
            }
            "custom_info" => menu.open_keyboard(
                "Custom Info",
                menu.settings.get("custom_info_text").cloned().unwrap_or_default(),
                false,
                KbTarget::CustomInfo,
            ),
            _ => {}
        },
        Action::CheckNightly => check_nightly(menu),
        Action::ShareLogs => {
            // No share sheet without Java: bundle the logs into one file
            // in the shared folder and show its path.
            let mut bundle = String::new();
            for name in ["shell.log", "latest.log"] {
                if let Ok(text) = fs::read_to_string(menu.ctx.external.join("logs").join(name)) {
                    bundle.push_str(&format!("===== {name} =====\n{text}\n"));
                }
            }
            let dest = menu.ctx.external.join("minecraft-logs.txt");
            match fs::write(&dest, bundle) {
                Ok(()) => menu.confirm(
                    "Share log files",
                    format!("Log files bundled at:\n{}\nSend that file.", dest.display()),
                    vec![("OK", Action::None)],
                ),
                Err(e) => menu.toast(format!("Share log files failed: {e}")),
            }
        }
        Action::OpenMainDir => {
            menu.file_root = 0;
            menu.file_cwd = PathBuf::new();
            go(menu, Screen::Files);
        }
        Action::DialogButton(i) => handle_dialog_button(menu, i),
        Action::KeyboardKey(key) => handle_keyboard_key(menu, &key),
        Action::KeyboardClose => menu.keyboard = None,
        Action::KeyboardConfirm => confirm_keyboard(menu),
    }
}

fn save_editor(menu: &mut Menu, exit: bool) {
    let name = menu
        .settings
        .get("editing_control_layout")
        .cloned()
        .unwrap_or_else(|| "Default Control Layout".into());
    save_controls(&layout_path(menu, &name), &menu.controls);
    menu.editor_dirty = false;
    menu.toast("Saved");
    if exit {
        go(menu, Screen::ControlManager);
    }
}

fn layout_path(menu: &Menu, name: &str) -> PathBuf {
    if name == "Default Control Layout" {
        menu.ctx.external.join("controls/default.txt")
    } else {
        menu.ctx.external.join("controls").join(format!("{name}.txt"))
    }
}

fn edit_field(menu: &mut Menu, field: &str) {
    let Some(i) = menu.editor_selected else { return };
    if field == "name" {
        if let Some(b) = menu.controls.get(i) {
            let name = b.name.clone();
            menu.open_keyboard("Button Name", name, false, KbTarget::ControlName);
        }
        return;
    }
    if field == "delete" {
        if i < menu.controls.len() {
            menu.controls.remove(i);
            menu.editor_selected = None;
            menu.editor_dirty = true;
        }
        return;
    }
    if field == "snapping" {
        let next = if menu.setting_bool("button_snapping") { "0" } else { "1" };
        menu.settings.insert("button_snapping".into(), next.into());
        menu.save_settings();
        menu.toast(format!("Button Snapping: {}", if next == "1" { "ON" } else { "OFF" }));
        return;
    }
    if let Some(b) = menu.controls.get_mut(i) {
        match field {
            "size" => {
                b.w = if b.w >= 0.20 { 0.05 } else { b.w + 0.01 };
                b.h = if b.h >= 0.20 { 0.04 } else { b.h + 0.01 };
            }
            "mapping" => {
                // Cycle the primary mapping through common keys; the
                // full key picker is the keyboard dialog in-game.
                const KEYS: [i32; 16] = [-3, -4, -1, -2, -5, 87, 65, 83, 68, 32, 340, 69, 84, 256, 258, 292];
                let pos = KEYS.iter().position(|k| *k == b.keycodes[0]).unwrap_or(0);
                b.keycodes[0] = KEYS[(pos + 1) % KEYS.len()];
            }
            "orientation" => b.orientation = (b.orientation + 1) % 5,
            "toggle" => b.toggle = !b.toggle,
            "passthru" => b.passthru = !b.passthru,
            "swipeable" => b.swipeable = !b.swipeable,
            "forward_lock" => b.forward_lock = !b.forward_lock,
            "finger" => b.finger_tracking = !b.finger_tracking,
            "opacity" => b.opacity = if b.opacity >= 1.0 { 0.2 } else { (b.opacity + 0.1).min(1.0) },
            "corner" => b.corner = if b.corner >= 1.0 { 0.0 } else { (b.corner + 0.1).min(1.0) },
            "stroke" => b.stroke_width = if b.stroke_width >= 1.0 { 0.0 } else { (b.stroke_width + 0.1).min(1.0) },
            "in_game" => b.in_game = !b.in_game,
            "in_menu" => b.in_menu = !b.in_menu,
            _ => {}
        }
        menu.editor_dirty = true;
    }
}

fn check_nightly(menu: &mut Menu) {
    let (tx, rx) = channel();
    menu.download_rx = Some(rx);
    menu.progress = Some("Check for Updates".into());
    let pin = menu.ctx.pin.to_string();
    std::thread::spawn(move || {
        let result = http_json(
            agent()
                .get("https://api.github.com/repos/horizon-rust/horizon/releases/tags/nightly")
                .set("User-Agent", "Minecraft launcher (personal use)")
                .call(),
        );
        match result {
            Ok(v) => {
                let name = v.get("name").and_then(|x| x.as_str()).unwrap_or("Nightly");
                let _ = tx.send(DownloadMsg::Done(format!(
                    "New Version Detected check: {name}. Installed nightly pin {}. A newer nightly replaces the {} entry in place after it is ported and proven.",
                    &pin[..7],
                    "26.4.1"
                )));
            }
            Err(e) => {
                let _ = tx.send(DownloadMsg::Failed(format!(
                    "Network error, unable to check for updates at the moment!\n{e}"
                )));
            }
        }
    });
}

fn handle_dialog_button(menu: &mut Menu, i: usize) {
    // Sentinel indices carry the confirm actions that need menu state.
    match i {
        usize::MAX => {
            menu.dialog = None;
            finish_play(menu);
            return;
        }
        x if x == usize::MAX - 5 => {
            menu.dialog = None;
            start_game_download(menu, true);
            return;
        }
        x if x == usize::MAX - 1 => {
            menu.dialog = None;
            menu.open_keyboard("Ely.by - Email or Username", String::new(), false, KbTarget::ElyUser);
            return;
        }
        x if x == usize::MAX - 2 => {
            menu.dialog = None;
            let root = if menu.file_root == 0 { menu.ctx.external.clone() } else { menu.ctx.game_dir.clone() };
            let mut deleted = 0;
            for (idx, entry) in menu.file_entries.iter().enumerate() {
                if menu.file_selected.get(idx).copied().unwrap_or(false) {
                    let path = root.join(&menu.file_cwd).join(&entry.name);
                    let ok = if entry.is_dir {
                        fs::remove_dir_all(&path).is_ok()
                    } else {
                        fs::remove_file(&path).is_ok()
                    };
                    if ok {
                        deleted += 1;
                    }
                }
            }
            menu.toast(format!("Deleted {deleted} item(s)"));
            refresh_files(menu);
            return;
        }
        x if x == usize::MAX - 3 => {
            menu.dialog = None;
            if let Some(idx) = menu.settings.get("pending_delete_file").and_then(|v| v.parse::<usize>().ok()) {
                if let Some(entry) = menu.file_entries.get(idx) {
                    let root = if menu.file_root == 0 { menu.ctx.external.clone() } else { menu.ctx.game_dir.clone() };
                    let path = root.join(&menu.file_cwd).join(&entry.name);
                    let result = if entry.is_dir {
                        fs::remove_dir_all(&path)
                    } else {
                        fs::remove_file(&path)
                    };
                    match result {
                        Ok(()) => refresh_files(menu),
                        Err(e) => menu.toast(format!("Delete failed: {e}")),
                    }
                }
            }
            return;
        }
        x if x == usize::MAX - 4 => {
            menu.dialog = None;
            menu.editor_dirty = false;
            go(menu, Screen::ControlManager);
            return;
        }
        _ => {}
    }
    let Some(dialog) = menu.dialog.take() else { return };
    if let Some(action) = dialog.on_button.get(i).cloned() {
        if matches!(action, Action::DialogButton(_)) {
            // Account deletion confirm carries the account index.
            if let Action::DialogButton(idx) = action {
                if let Some(account) = menu.accounts.get(idx).cloned() {
                    match AccountStore::open(&menu.ctx.internal)
                        .and_then(|mut store| store.sign_out(&account.id()))
                    {
                        Ok(()) => {
                            menu.reload_accounts();
                            menu.toast("Account removed");
                        }
                        Err(e) => menu.toast(e),
                    }
                }
            }
        } else {
            handle_action(menu, action);
        }
    }
}

fn handle_keyboard_key(menu: &mut Menu, key: &str) {
    let Some(kb) = &mut menu.keyboard else { return };
    match key {
        "backspace" => {
            kb.value.pop();
        }
        "Caps Lock" => kb.caps = !kb.caps,
        "Shift" => kb.shift = !kb.shift,
        "Space" => kb.value.push(' '),
        "tab" => kb.value.push('\t'),
        "Enter" => confirm_keyboard(menu),
        "Esc" => menu.keyboard = None,
        k if k.chars().count() == 1 => {
            let ch = k.chars().next().unwrap();
            if kb.shift {
                kb.value.push_str(&shifted(k));
                kb.shift = false;
            } else if kb.caps || ch.is_ascii_digit() || !ch.is_ascii_alphabetic() {
                kb.value.push(ch);
            } else {
                kb.value.push(ch.to_ascii_lowercase());
            }
        }
        _ => {}
    }
    menu.dirty = true;
}

fn confirm_keyboard(menu: &mut Menu) {
    let Some(kb) = menu.keyboard.take() else { return };
    let value = kb.value.trim().to_string();
    match kb.target {
        KbTarget::OfflineName => {
            if value.is_empty() {
                menu.toast("Username cannot be empty!");
                return;
            }
            match AccountStore::open(&menu.ctx.internal)
                .and_then(|mut store| store.add_offline(&value))
            {
                Ok(account) => after_login(menu, &account),
                Err(_) => menu.confirm(
                    "Warning",
                    "A valid username only supports English letters, numbers, and underscores. The username length must be between 3 and 16 characters. Otherwise, the game may fail to function properly.".into(),
                    vec![("Return", Action::None)],
                ),
            }
        }
        KbTarget::ElyUser => {
            menu.ely_user = value;
            menu.open_keyboard("Ely.by - Password", String::new(), true, KbTarget::ElyPass);
        }
        KbTarget::ElyPass => {
            menu.ely_password = kb.value.clone();
            let (tx, rx) = channel();
            menu.auth_rx = Some(rx);
            menu.auth_status = "Login".into();
            let internal = menu.ctx.internal.clone();
            let user = menu.ely_user.clone();
            let password = menu.ely_password.clone();
            std::thread::spawn(move || elyby_login(internal, user, password, None, tx));
        }
        KbTarget::ElyTotp => {
            let (tx, rx) = channel();
            menu.auth_rx = Some(rx);
            menu.auth_status = "Login".into();
            let internal = menu.ctx.internal.clone();
            let user = menu.ely_user.clone();
            let password = std::mem::take(&mut menu.ely_password);
            std::thread::spawn(move || {
                elyby_login(internal, user, password, Some(value), tx)
            });
        }
        KbTarget::AzureId => {
            if value.is_empty() {
                menu.toast("Azure app id cannot be empty");
                return;
            }
            let path = crate::account::client_id_config_path(&menu.ctx.external);
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            match fs::write(&path, format!("{value}\n")) {
                Ok(()) if crate::account::microsoft_client_id(&menu.ctx.external).is_some() => {
                    handle_action(menu, Action::AddMicrosoft)
                }
                Ok(()) => menu.toast("That Azure app id is not a GUID"),
                Err(e) => menu.toast(format!("Could not save Azure app id: {e}")),
            }
        }
        KbTarget::SearchDownload => {
            menu.download_query = value.clone();
            let kind = ["resourcepack", "world", "shader"][menu.download_tab.min(2)];
            let (tx, rx) = channel();
            menu.download_rx = Some(rx);
            menu.progress = Some("Loading".into());
            std::thread::spawn(move || modrinth_search(kind, value, tx));
        }
        KbTarget::SearchFiles => {
            menu.file_query = value;
            refresh_files(menu);
        }
        KbTarget::SearchVersion => menu.version_query = value,
        KbTarget::SearchControls => {
            menu.control_query = value.to_lowercase();
            menu.control_layouts = control_layout_names(&menu.ctx.external)
                .into_iter()
                .filter(|n| n.to_lowercase().contains(&menu.control_query))
                .collect();
        }
        KbTarget::NewFolder => {
            if value.is_empty() {
                menu.toast("This field cannot be empty");
                return;
            }
            let root = if menu.file_root == 0 { &menu.ctx.external } else { &menu.ctx.game_dir };
            match fs::create_dir_all(root.join(&menu.file_cwd).join(&value)) {
                Ok(()) => refresh_files(menu),
                Err(e) => menu.toast(format!("Create folder failed: {e}")),
            }
        }
        KbTarget::RenameFile(i) => {
            if let Some(entry) = menu.file_entries.get(i) {
                let root = if menu.file_root == 0 { menu.ctx.external.clone() } else { menu.ctx.game_dir.clone() };
                let from = root.join(&menu.file_cwd).join(&entry.name);
                let to = root.join(&menu.file_cwd).join(&value);
                if to.exists() {
                    menu.toast("File name conflicts with an existing file!");
                } else {
                    match fs::rename(&from, &to) {
                        Ok(()) => refresh_files(menu),
                        Err(e) => menu.toast(format!("Rename failed: {e}")),
                    }
                }
            }
        }
        KbTarget::CustomInfo => {
            menu.settings.insert("custom_info_text".into(), value);
            menu.save_settings();
        }
        KbTarget::MemoryText => {
            menu.settings.insert("memory_text".into(), value);
            menu.save_settings();
        }
        KbTarget::ControlName => {
            if let Some(i) = menu.editor_selected {
                if let Some(b) = menu.controls.get_mut(i) {
                    b.name = value;
                    menu.editor_dirty = true;
                }
            }
        }
        KbTarget::LayoutName | KbTarget::LayoutAuthor | KbTarget::LayoutDesc | KbTarget::LayoutVersion => {}
    }
    menu.dirty = true;
}

// ---------------------------------------------------------------- run loop

fn poll_channels(menu: &mut Menu) {
    // Collect first, act after: after_login/finish_play need the whole
    // &mut Menu, which cannot coexist with a borrowed channel receiver.
    let auth_msgs: Vec<AuthMsg> = match &menu.auth_rx {
        Some(rx) => rx.try_iter().collect(),
        None => Vec::new(),
    };
    let mut auth_finished = false;
    let mut logged_in: Option<Account> = None;
    let mut ely_two_factor = false;
    for msg in auth_msgs {
        menu.dirty = true;
        match msg {
            AuthMsg::Status(s) => menu.auth_status = s,
            AuthMsg::DeviceCode { user_code, url } => {
                menu.device_code = Some((user_code, url));
            }
            AuthMsg::Done(account) => {
                menu.auth_status = format!("Login Complete: {}", account.name);
                menu.device_code = None;
                menu.ely_password.clear();
                auth_finished = true;
                logged_in = Some(account);
            }
            AuthMsg::ElyTwoFactor => {
                menu.auth_status = "This Ely.by account uses two-factor authentication".into();
                auth_finished = true;
                ely_two_factor = true;
            }
            AuthMsg::Failed(e) => {
                menu.auth_status = format!("Login failed: {e}");
                menu.device_code = None;
                menu.ely_password.clear();
                auth_finished = true;
            }
        }
    }
    if auth_finished {
        menu.auth_rx = None;
        menu.auth_cancel = None;
    }
    if ely_two_factor {
        menu.open_keyboard(
            "Ely.by - Two-factor code",
            String::new(),
            true,
            KbTarget::ElyTotp,
        );
    }
    if let Some(account) = logged_in {
        if account.kind == AccountKind::Microsoft {
            if let Some(restore_id) = menu.restore_account_id.take() {
                if let Ok(mut store) = AccountStore::open(&menu.ctx.internal) {
                    let _ = store.select(&restore_id);
                }
            }
        } else {
            menu.restore_account_id = None;
        }
        after_login(menu, &account);
    }

    let game_msgs: Vec<GameDownloadMsg> = match &menu.game_download_rx {
        Some(rx) => rx.try_iter().collect(),
        None => Vec::new(),
    };
    let mut game_outcome: Option<Result<(), String>> = None;
    for msg in game_msgs {
        menu.dirty = true;
        match msg {
            GameDownloadMsg::Progress(progress) => {
                menu.game_progress = Some(progress);
            }
            GameDownloadMsg::Done => game_outcome = Some(Ok(())),
            GameDownloadMsg::Failed(e) => game_outcome = Some(Err(e)),
        }
    }
    if let Some(outcome) = game_outcome {
        menu.game_download_rx = None;
        menu.game_download_cancel = None;
        menu.progress = None;
        match outcome {
            Ok(()) => {
                if menu.auto_launch_after_download {
                    menu.auth_status =
                        "Download complete. Assembling resources and starting the game.".into();
                    finish_play(menu);
                } else {
                    go(menu, Screen::Home);
                    menu.toast(
                        "Download complete. Press Launch Game to assemble resources and play.",
                    );
                }
            }
            Err(e) => {
                menu.game_progress = None;
                menu.game_download_error = format!(
                    "Download stopped: {e}\n\nFinished files stay on this phone. Resume download continues from verified files."
                );
                go(menu, Screen::GameDownload);
            }
        }
    }

    let download_msgs: Vec<DownloadMsg> = match &menu.download_rx {
        Some(rx) => rx.try_iter().collect(),
        None => Vec::new(),
    };
    for msg in download_msgs {
        menu.dirty = true;
        match msg {
            DownloadMsg::Results(items) => {
                menu.progress = None;
                if items.is_empty() {
                    menu.toast("No related resources found!");
                }
                menu.download_items = items;
                menu.scroll = 0;
            }
            DownloadMsg::Progress(s) => menu.progress = Some(s),
            DownloadMsg::Done(s) => {
                menu.progress = None;
                // World downloads unpack into saves.
                let mut unpacked = false;
                if menu.download_tab == 1 && menu.screen == Screen::Download {
                    let dir = menu.ctx.external.join("world-downloads");
                    if let Ok(entries) = fs::read_dir(&dir) {
                        let mut zips: Vec<PathBuf> = entries
                            .flatten()
                            .map(|e| e.path())
                            .filter(|p| p.extension().is_some_and(|x| x == "zip"))
                            .collect();
                        zips.sort();
                        if let Some(zip) = zips.last() {
                            let name = zip
                                .file_stem()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string();
                            let dest = menu.ctx.game_dir.join("saves").join(&name);
                            match unzip_to(zip, &dest) {
                                Ok(n) => menu.toast(format!(
                                    "{s}\nWorld unpacked ({n} files) to saves/{name}"
                                )),
                                Err(e) => menu.toast(format!("{s}\n{e}")),
                            }
                            unpacked = true;
                        }
                    }
                }
                if !unpacked {
                    menu.toast(s);
                }
            }
            DownloadMsg::Failed(e) => {
                menu.progress = None;
                menu.toast(e);
            }
        }
    }
}

pub fn run(app: &AndroidApp, ctx: Context) -> Outcome {
    for sub in [
        "config", "controls", "backgrounds", "mouse", "shaderpacks", "world-downloads",
    ] {
        let _ = fs::create_dir_all(ctx.external.join(sub));
    }
    let settings = read_kv(&ctx.external.join("config/settings.txt"));
    let (accounts, selected_account) = load_accounts(&ctx.internal);
    let background_image = settings
        .get("background_main")
        .and_then(|name| load_image(&ctx.external.join("backgrounds").join(name)));
    let controller_map = read_kv(&ctx.external.join("config/controller-map.txt"));
    // First run goes straight to login/download; the notice waits until
    // resources exist so it never blocks install -> login -> game.
    let notice = ctx.resources_ready && !settings.contains_key("notice_seen");
    let mut menu = Menu {
        ctx,
        screen: Screen::Home,
        settings,
        accounts,
        selected_account,
        buttons: Vec::new(),
        pressed: None,
        scroll: 0,
        setting_tab: 0,
        download_tab: 0,
        download_query: String::new(),
        download_items: Vec::new(),
        download_rx: None,
        auth_rx: None,
        auth_status: String::new(),
        device_code: None,
        ely_user: String::new(),
        ely_password: String::new(),
        auth_cancel: None,
        game_download_rx: None,
        game_download_cancel: None,
        game_progress: None,
        game_download_error: String::new(),
        auto_launch_after_download: false,
        restore_account_id: None,
        import_ready: false,
        tick: 0,
        status: String::new(),
        progress: None,
        dialog: None,
        keyboard: None,
        notice,
        file_root: 0,
        file_cwd: PathBuf::new(),
        file_entries: Vec::new(),
        file_multi: false,
        file_selected: Vec::new(),
        file_query: String::new(),
        controls: default_controls(),
        control_layouts: Vec::new(),
        control_query: String::new(),
        editor_selected: None,
        editor_drag: None,
        editor_dirty: false,
        background_target: 0,
        background_image,
        about_page: 0,
        remap_capture: None,
        controller_map,
        version_query: String::new(),
        done: None,
        dirty: true,
        window_ready: false,
        destroyed: false,
    };
    begin_first_run(&mut menu);
    let mut canvas: Option<Canvas> = None;
    let mut touch_down: Option<(i32, i32, Instant)> = None;
    let mut touch_moved = false;
    let mut last_y: i32 = 0;
    loop {
        if let Some(outcome) = menu.done.take() {
            return outcome;
        }
        if menu.destroyed {
            return Outcome::Exit;
        }
        poll_channels(&mut menu);
        menu.tick += 1;
        // While the first-run panel is up, notice imported files
        // appearing (copy finishing in another app) within ~2 seconds
        // and refresh the panel to Assemble & Play. No auto-launch
        // mid-copy: reopen/Resume auto-plays, here it is one tap.
        if menu.tick % 40 == 0
            && !menu.ctx.resources_ready
            && matches!(menu.screen, Screen::Account | Screen::Home)
        {
            let ready = import_status(&menu).0;
            if ready != menu.import_ready {
                menu.import_ready = ready;
                menu.dirty = true;
                if ready {
                    menu.toast("Imported files found: tap Assemble & Play");
                }
            }
        }
        app.poll_events(Some(Duration::from_millis(50)), |event| {
            match event {
                PollEvent::Main(MainEvent::InitWindow { .. }) => {
                    menu.window_ready = true;
                    menu.dirty = true;
                }
                PollEvent::Main(MainEvent::TerminateWindow { .. }) => {
                    menu.window_ready = false;
                }
                PollEvent::Main(MainEvent::Destroy) => {
                    menu.destroyed = true;
                }
                PollEvent::Main(MainEvent::Resume { .. }) => {
                    menu.dirty = true;
                    // Returned from a file manager after copying own
                    // files in: detect and assemble+play automatically.
                    if !menu.ctx.resources_ready
                        && menu.dialog.is_none()
                        && menu.keyboard.is_none()
                        && !menu.accounts.is_empty()
                        && import_status(&menu).0
                    {
                        finish_play(&mut menu);
                    }
                }
                _ => {}
            }
            // android-activity 0.6.1 has no input_events(callback);
            // the lending iterator is the only input API.
            if let Ok(mut iter) = app.input_events_iter() {
              loop {
                let read_input = iter.next(|input| {
                match input {
                    InputEvent::MotionEvent(motion) => {
                        if motion.pointer_count() == 0 {
                            return InputStatus::Handled;
                        }
                        let pointer = motion.pointer_at_index(0);
                        let (x, y) = (pointer.x() as i32, pointer.y() as i32);
                        match motion.action() {
                            MotionAction::Down => {
                                touch_down = Some((x, y, Instant::now()));
                                touch_moved = false;
                                last_y = y;
                                menu.pressed = menu
                                    .buttons
                                    .iter()
                                    .rposition(|b| b.rect.contains(x, y));
                                if menu.screen == Screen::ControlEditor {
                                    if let Some(idx) = menu.pressed {
                                        if let Some(btn) = menu.buttons.get(idx) {
                                            if let Action::EditorButton(i) = btn.action {
                                                menu.editor_drag = Some(i);
                                                menu.editor_selected = Some(i);
                                            }
                                        }
                                    }
                                }
                                menu.dirty = true;
                            }
                            MotionAction::Move => {
                                if let Some(i) = menu.editor_drag {
                                    if let Some((w, h)) = window_size(app) {
                                        let rail_w = (w * 27 / 100).max(250);
                                        let canvas_w = (w - rail_w).max(1) as f32;
                                        let top_h = (h * 9 / 100).max(44);
                                        let canvas_h = (h - top_h).max(1) as f32;
                                        let snapping = menu.setting_bool("button_snapping");
                                        if let Some(b) = menu.controls.get_mut(i) {
                                            b.x = (x as f32 / canvas_w - b.w / 2.0).clamp(0.0, 0.98);
                                            b.y = ((y - top_h) as f32 / canvas_h - b.h / 2.0)
                                                .clamp(0.0, 0.98);
                                            if snapping {
                                                b.x = (b.x * 50.0).round() / 50.0;
                                                b.y = (b.y * 50.0).round() / 50.0;
                                            }
                                            menu.editor_dirty = true;
                                        }
                                    }
                                    menu.dirty = true;
                                } else if menu.keyboard.is_none() && menu.dialog.is_none() {
                                    if let Some((down_x, down_y, _)) = touch_down {
                                        if (x - down_x).abs() > 12 || (y - down_y).abs() > 12 {
                                            touch_moved = true;
                                        }
                                    }
                                    if touch_moved {
                                        let dy = last_y - y;
                                        if dy.abs() > 2 {
                                            menu.scroll = (menu.scroll + dy).max(0);
                                            menu.dirty = true;
                                        }
                                    }
                                }
                                last_y = y;
                            }
                            MotionAction::Up | MotionAction::Cancel => {
                                let held = touch_down
                                    .map(|(_, _, t)| t.elapsed())
                                    .unwrap_or_default();
                                let was_dragging = menu.editor_drag.take().is_some();
                                if !was_dragging && !touch_moved {
                                    if let Some(idx) = menu.pressed {
                                        if let Some(btn) = menu.buttons.get(idx) {
                                            if btn.rect.contains(x, y) {
                                                let action = btn.action.clone();
                                                // Long press a control layout
                                                // sets it as default.
                                                if held >= Duration::from_millis(600) {
                                                    if let Action::ControlLayoutRow(i) = action {
                                                        handle_action(&mut menu, Action::ControlSetDefault(i));
                                                        menu.pressed = None;
                                                        touch_down = None;
                                                        touch_moved = false;
                                                        return InputStatus::Handled;
                                                    }
                                                }
                                                handle_action(&mut menu, action);
                                            }
                                        }
                                    }
                                }
                                menu.pressed = None;
                                touch_down = None;
                                touch_moved = false;
                                menu.dirty = true;
                            }
                            _ => {}
                        }
                    }
                    InputEvent::KeyEvent(key) => {
                        if key.action() == KeyAction::Down {
                            if let Some(i) = menu.remap_capture.take() {
                                if let Some(name) = CONTROLLER_BUTTONS.get(i) {
                                    menu.controller_map
                                        .insert(name.to_string(), format!("{:?}", key.key_code()));
                                    write_kv(
                                        &menu.ctx.external.join("config/controller-map.txt"),
                                        &menu.controller_map,
                                    );
                                    menu.toast(format!("{name} -> {:?}", key.key_code()));
                                }
                            } else if key.key_code() == Keycode::Back {
                                if menu.keyboard.is_some() {
                                    menu.keyboard = None;
                                } else if menu.dialog.is_some() {
                                    menu.dialog = None;
                                } else if menu.notice {
                                    handle_action(&mut menu, Action::NoticeOk);
                                } else if menu.screen == Screen::Home {
                                    menu.done = Some(Outcome::Exit);
                                } else {
                                    handle_action(&mut menu, Action::Back);
                                }
                            }
                            menu.dirty = true;
                        }
                    }
                    _ => {}
                }
                InputStatus::Handled
                });
                if !read_input {
                    break;
                }
              }
            }
        });
        if menu.window_ready && menu.dirty {
            if let Some((w, h)) = window_size(app) {
                let need_new = canvas
                    .as_ref()
                    .map(|c| c.w != w || c.h != h)
                    .unwrap_or(true);
                if need_new {
                    canvas = Some(Canvas::new(w, h));
                }
                if let Some(canvas) = &mut canvas {
                    draw(&mut menu, canvas);
                    present(app, canvas);
                }
                menu.dirty = false;
            }
        }
    }
}

/// One static frame shown while resources assemble after Launch Game.
pub fn draw_message(app: &AndroidApp, title: &str, body: &str) {
    // The window may need a poll cycle to exist after the menu returns.
    for _ in 0..20 {
        if let Some((w, h)) = window_size(app) {
            let mut canvas = Canvas::new(w, h);
            let s = (h / 220).clamp(2, 5);
            canvas.rect(Rect::new(0, 0, w, h), (18, 22, 27, 255));
            canvas.text(40, h / 3, title, s * 2, WHITE);
            canvas.wrapped(40, h / 3 + 16 * s, w - 80, body, s, (200, 210, 218, 255));
            present(app, &canvas);
            return;
        }
        app.poll_events(Some(Duration::from_millis(50)), |_| {});
    }
}
