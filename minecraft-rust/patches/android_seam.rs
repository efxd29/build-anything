//! Android seam (Zalith 1 shell): the only Android-specific surface the
//! desktop-original engine needs. The shell hands over the winit
//! `AndroidApp` (NativeActivity) before the game starts, and pushes
//! virtual-control input (Zalith LayerController, GLFW keycodes) into a
//! queue the game drains each idle step as synthetic window events.
//! Everything else is the unmodified desktop engine.
use std::collections::VecDeque;
use std::sync::Mutex;

/// One virtual-control input event from the shell.
#[derive(Clone, Copy, Debug)]
pub enum ShellInput {
    /// GLFW keycode, pressed/released, GLFW modifier bits.
    Key { code: i32, down: bool, mods: i32 },
    /// A typed character (chat / text fields).
    Char(char),
    /// Pointer position in window pixels.
    Cursor { x: f64, y: f64 },
    /// GLFW mouse button (0 left, 1 right, 2 middle), pressed/released.
    MouseButton { button: i32, down: bool },
    /// Scroll offsets (lines).
    Scroll { x: f64, y: f64 },
    /// Window size in pixels.
    Resize { width: u32, height: u32 },
}

static QUEUE: Mutex<VecDeque<ShellInput>> = Mutex::new(VecDeque::new());

/// Called by the shell bridge (JNI) for every virtual-control event.
pub fn push_input(event: ShellInput) {
    if let Ok(mut queue) = QUEUE.lock() {
        // Never let a stuck shell grow the queue without bound.
        if queue.len() < 4096 {
            queue.push_back(event);
        }
    }
}

/// Drained by the game each idle step.
pub(crate) fn drain_input() -> Vec<ShellInput> {
    QUEUE
        .lock()
        .map(|mut queue| queue.drain(..).collect())
        .unwrap_or_default()
}

#[cfg(target_os = "android")]
static ANDROID_APP: Mutex<Option<winit::platform::android::activity::AndroidApp>> =
    Mutex::new(None);

/// The shell's NativeActivity handle, set before the game starts.
/// winit on Android can only build its event loop from this.
#[cfg(target_os = "android")]
/// Tahap start engine ditulis ke horizon-native.log di folder game
/// (induk HORIZON_HOME), supaya tahap abort terbukti dari file.
pub fn stage_log(message: &str) {
    use std::io::Write;
    eprintln!("HorizonNative: {message}");
    if let Ok(home) = std::env::var("HORIZON_HOME") {
        let path = std::path::Path::new(&home).join("../horizon-native.log");
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "TAHAP {message}");
            let _ = file.flush();
        }
    }
}

pub fn set_android_app(app: winit::platform::android::activity::AndroidApp) {
    if let Ok(mut slot) = ANDROID_APP.lock() {
        *slot = Some(app);
    }
}

/// Build the winit event loop: on Android from the shell's AndroidApp,
/// everywhere else exactly as desktop.
pub(crate) fn event_loop() -> Result<winit::event_loop::EventLoop<()>, winit::error::EventLoopError> {
    #[cfg(target_os = "android")]
    {
        use winit::platform::android::EventLoopBuilderExtAndroid;
        let app = ANDROID_APP
            .lock()
            .ok()
            .and_then(|mut slot| slot.take())
            .expect("Android: shell must set_android_app before starting Horizon");
        stage_log("membuat winit event loop dari AndroidApp");
        let result = winit::event_loop::EventLoop::builder()
            .with_android_app(app)
            .build();
        stage_log(&format!("winit event loop selesai dibuat: {:?}", result.is_ok()));
        result
    }
    #[cfg(not(target_os = "android"))]
    {
        winit::event_loop::EventLoop::new()
    }
}

/// GLFW keycode (what Zalith's controls emit) to winit physical key.
pub(crate) fn glfw_key(code: i32) -> Option<winit::keyboard::KeyCode> {
    use winit::keyboard::KeyCode::*;
    Some(match code {
        32 => Space,
        39 => Quote,
        44 => Comma,
        45 => Minus,
        46 => Period,
        47 => Slash,
        48 => Digit0,
        49 => Digit1,
        50 => Digit2,
        51 => Digit3,
        52 => Digit4,
        53 => Digit5,
        54 => Digit6,
        55 => Digit7,
        56 => Digit8,
        57 => Digit9,
        59 => Semicolon,
        61 => Equal,
        65 => KeyA,
        66 => KeyB,
        67 => KeyC,
        68 => KeyD,
        69 => KeyE,
        70 => KeyF,
        71 => KeyG,
        72 => KeyH,
        73 => KeyI,
        74 => KeyJ,
        75 => KeyK,
        76 => KeyL,
        77 => KeyM,
        78 => KeyN,
        79 => KeyO,
        80 => KeyP,
        81 => KeyQ,
        82 => KeyR,
        83 => KeyS,
        84 => KeyT,
        85 => KeyU,
        86 => KeyV,
        87 => KeyW,
        88 => KeyX,
        89 => KeyY,
        90 => KeyZ,
        91 => BracketLeft,
        92 => Backslash,
        93 => BracketRight,
        96 => Backquote,
        161 => IntlBackslash,
        256 => Escape,
        257 => Enter,
        258 => Tab,
        259 => Backspace,
        260 => Insert,
        261 => Delete,
        262 => ArrowRight,
        263 => ArrowLeft,
        264 => ArrowDown,
        265 => ArrowUp,
        266 => PageUp,
        267 => PageDown,
        268 => Home,
        269 => End,
        280 => CapsLock,
        281 => ScrollLock,
        282 => NumLock,
        283 => PrintScreen,
        284 => Pause,
        290 => F1,
        291 => F2,
        292 => F3,
        293 => F4,
        294 => F5,
        295 => F6,
        296 => F7,
        297 => F8,
        298 => F9,
        299 => F10,
        300 => F11,
        301 => F12,
        320 => Numpad0,
        321 => Numpad1,
        322 => Numpad2,
        323 => Numpad3,
        324 => Numpad4,
        325 => Numpad5,
        326 => Numpad6,
        327 => Numpad7,
        328 => Numpad8,
        329 => Numpad9,
        330 => NumpadDecimal,
        331 => NumpadDivide,
        332 => NumpadMultiply,
        333 => NumpadSubtract,
        334 => NumpadAdd,
        335 => NumpadEnter,
        336 => NumpadEqual,
        340 => ShiftLeft,
        341 => ControlLeft,
        342 => AltLeft,
        343 => SuperLeft,
        344 => ShiftRight,
        345 => ControlRight,
        346 => AltRight,
        347 => SuperRight,
        348 => ContextMenu,
        _ => return None,
    })
}
