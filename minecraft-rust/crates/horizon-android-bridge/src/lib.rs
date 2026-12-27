//! Jembatan Android saja: shell Zalith 1 (UI/fitur utuh) -> engine Horizon
//! Rust original (Nightly desktop asli). Tidak ada mesin Java/JVM di sini.
//!
//! Alur Play: Zalith login Microsoft resmi -> tulis session file +
//! horizon-launch.json (gameDir/home/resources/sessionFile) -> buka
//! HorizonGameActivity (GameActivity, lib_name=horizon_android) ->
//! `android_main` di sini membaca config itu, memasang seam
//! (HORIZON_HOME, HORIZON_SESSION_FILE, HORIZON_ANDROID_ARGS berisi
//! argumen Launch API resmi Horizon), menyerahkan AndroidApp ke winit
//! lewat `horizon_client::android_seam`, lalu menjalankan game resmi
//! persis seperti executable desktop: `horizon_official::register()`
//! + `horizon_game::main()` (entry::prepare -> entry::start).
//!
//! Input kontrol virtual Zalith (LayerController) masuk lewat JNI
//! CallbackBridge (pengganti jni GLFW lama yang dibuang) ke antrean
//! seam, lalu game mengurasnya tiap idle step sebagai WindowEvent.
//! Engine tertanam di APK sebagai libhorizon_android.so; yang diunduh
//! belakangan hanya data hasil prepare dari file Minecraft milik
//! pengguna sesudah login Microsoft resmi.

use horizon_client::android_seam::{push_input, ShellInput};

/// Versi yang tertanam. Satu versi saja.
pub const MINECRAFT_VERSION: &str = "26.4.1";
pub const HORIZON_NIGHTLY: &str = "2026-12-25-0342a42";
pub const HORIZON_COMMIT: &str = "0342a42bd8279d6d5ba4b06ef6f3271b797f5667";

/// Titik masuk native dari HorizonBridge.kt (JNI).
#[no_mangle]
pub extern "system" fn Java_com_movtery_zalithlauncher_horizon_HorizonBridge_nativeVersion(
    mut env: jni::JNIEnv,
    _class: jni::objects::JClass,
) -> jni::sys::jstring {
    env.new_string("Horizon Nightly 2026-12-25-0342a42 / Minecraft 26.4.1")
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

// --- CallbackBridge: pengganti jni GLFW lama, tujuan antrean seam ---

#[no_mangle]
pub extern "system" fn Java_org_lwjgl_glfw_CallbackBridge_nativeSetUseInputStackQueue(
    _env: jni::JNIEnv,
    _class: jni::objects::JClass,
    _use_queue: jni::sys::jboolean,
) {
}

#[no_mangle]
pub extern "system" fn Java_org_lwjgl_glfw_CallbackBridge_nativeSendChar(
    _env: jni::JNIEnv,
    _class: jni::objects::JClass,
    codepoint: jni::sys::jchar,
) -> jni::sys::jboolean {
    if let Some(c) = char::from_u32(codepoint as u32) {
        push_input(ShellInput::Char(c));
    }
    jni::sys::JNI_TRUE
}

#[no_mangle]
pub extern "system" fn Java_org_lwjgl_glfw_CallbackBridge_nativeSendCharMods(
    _env: jni::JNIEnv,
    _class: jni::objects::JClass,
    _codepoint: jni::sys::jchar,
    _mods: jni::sys::jint,
) -> jni::sys::jboolean {
    // Char polosnya sudah dikirim nativeSendChar; mods tidak dobel.
    jni::sys::JNI_TRUE
}

#[no_mangle]
pub extern "system" fn Java_org_lwjgl_glfw_CallbackBridge_nativeSendKey(
    _env: jni::JNIEnv,
    _class: jni::objects::JClass,
    key: jni::sys::jint,
    _scancode: jni::sys::jint,
    action: jni::sys::jint,
    mods: jni::sys::jint,
) {
    push_input(ShellInput::Key {
        code: key,
        down: action != 0,
        mods,
    });
}

#[no_mangle]
pub extern "system" fn Java_org_lwjgl_glfw_CallbackBridge_nativeSendCursorPos(
    _env: jni::JNIEnv,
    _class: jni::objects::JClass,
    x: jni::sys::jfloat,
    y: jni::sys::jfloat,
) {
    push_input(ShellInput::Cursor {
        x: x as f64,
        y: y as f64,
    });
}

#[no_mangle]
pub extern "system" fn Java_org_lwjgl_glfw_CallbackBridge_nativeSendMouseButton(
    _env: jni::JNIEnv,
    _class: jni::objects::JClass,
    button: jni::sys::jint,
    action: jni::sys::jint,
    _mods: jni::sys::jint,
) {
    push_input(ShellInput::MouseButton {
        button,
        down: action != 0,
    });
}

#[no_mangle]
pub extern "system" fn Java_org_lwjgl_glfw_CallbackBridge_nativeSendScroll(
    _env: jni::JNIEnv,
    _class: jni::objects::JClass,
    x: jni::sys::jdouble,
    y: jni::sys::jdouble,
) {
    push_input(ShellInput::Scroll { x, y });
}

#[no_mangle]
pub extern "system" fn Java_org_lwjgl_glfw_CallbackBridge_nativeSendScreenSize(
    _env: jni::JNIEnv,
    _class: jni::objects::JClass,
    width: jni::sys::jint,
    height: jni::sys::jint,
) {
    push_input(ShellInput::Resize {
        width: width.max(1) as u32,
        height: height.max(1) as u32,
    });
}

#[no_mangle]
pub extern "system" fn Java_org_lwjgl_glfw_CallbackBridge_nativeSetWindowAttrib(
    _env: jni::JNIEnv,
    _class: jni::objects::JClass,
    _attrib: jni::sys::jint,
    _value: jni::sys::jint,
) {
}

#[no_mangle]
pub extern "system" fn Java_org_lwjgl_glfw_CallbackBridge_getCurrentFps(
    _env: jni::JNIEnv,
    _class: jni::objects::JClass,
) -> jni::sys::jint {
    0
}

// --- Entry Android: GameActivity -> game resmi ---

#[cfg(target_os = "android")]
mod android_entry {
    use std::path::PathBuf;

    /// Config yang ditulis shell sebelum membuka HorizonGameActivity.
    #[derive(Default)]
    struct LaunchConfig {
        game_dir: String,
        home: String,
        resources: String,
        session_file: String,
        width: u32,
        height: u32,
    }

    fn read_config(internal: &std::path::Path) -> LaunchConfig {
        let mut config = LaunchConfig {
            game_dir: "/storage/emulated/0/Minecraft".into(),
            home: "/storage/emulated/0/Minecraft/.horizon-home".into(),
            resources: "/storage/emulated/0/Minecraft/resources/26.4.1".into(),
            session_file: String::new(),
            width: 1280,
            height: 720,
        };
        if let Ok(text) = std::fs::read_to_string(internal.join("horizon-launch.json")) {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
                let get = |key: &str| {
                    value
                        .get(key)
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                };
                if let Some(v) = get("gameDir") {
                    config.game_dir = v;
                }
                if let Some(v) = get("home") {
                    config.home = v;
                }
                if let Some(v) = get("resources") {
                    config.resources = v;
                }
                if let Some(v) = get("sessionFile") {
                    config.session_file = v;
                }
                if let Some(v) = value.get("width").and_then(|v| v.as_u64()) {
                    config.width = (v as u32).max(1);
                }
                if let Some(v) = value.get("height").and_then(|v| v.as_u64()) {
                    config.height = (v as u32).max(1);
                }
            }
        }
        config
    }

    /// Log diagnostik awal native, ditulis sebelum engine start dan
    /// di-flush tiap baris, supaya tahap berhentinya proses game
    /// terbukti dari file di folder game, bukan tebakan.
    fn native_log(game_dir: &str, message: &str) {
        use std::io::Write;
        eprintln!("HorizonNative: {message}");
        let path = PathBuf::from(game_dir).join("horizon-native.log");
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let _ = writeln!(file, "[{stamp}] {message}");
            let _ = file.flush();
        }
    }

    static ENGINE_STARTED: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);

    // Log #47 membuktikan proses :game mati berulang sebelum
    // lifecycle callback mana pun, tanpa panic tercatat. Handler
    // sinyal ini menulis sinyal kematiannya ke horizon-crash.log
    // (fd dibuka sebelum engine start, handler hanya write() yang
    // async-signal-safe), lalu meneruskan sinyal ke handler default
    // supaya perilaku crash Android tidak berubah.
    static CRASH_FD: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

    // Tes #68 (27 Des 2026): panic poll thread sembuh, engine tembus
    // main_with + "Horizon 0.1.0" + wasm cache, lalu mati SIGSEGV
    // berulang (layar putih, proses :game restart loop). Handler ini
    // menulis fault addr + si_code + PC + SP dari siginfo/ucontext
    // arm64 supaya akar (stack overflow vs null deref) terbukti,
    // bukan ditebak. Layout: siginfo si_code di offset 8, si_addr
    // di offset 16; ucontext arm64 uc_mcontext mulai 168:
    // fault_address 168, regs 176..424, sp 424, pc 432.
    extern "C" fn crash_handler(sig: i32, info: *const u8, ctx: *const u8) {
        unsafe {
            let fd = CRASH_FD.load(std::sync::atomic::Ordering::SeqCst);
            if fd >= 0 {
                // Tes #69 (27 Des 2026): handler versi ini tidak
                // menulis apa pun (crash log tidak berubah, tidak ada
                // Fatal signal di logcat) padahal proses mati di
                // run_with berulang. Jadi tulis bertahap: baris
                // sinyal dulu persis gaya #68 yang terbukti menulis,
                // baru baris detail fault addr. Handler jalan di
                // altstack (lihat install) supaya stack utama yang
                // habis tidak ikut membunuh handler.
                let mut buf = [0u8; 192];
                let mut pos = 0usize;
                let mut push = |bytes: &[u8], buf: &mut [u8; 192], pos: &mut usize| {
                    for b in bytes {
                        if *pos < buf.len() {
                            buf[*pos] = *b;
                            *pos += 1;
                        }
                    }
                };
                push(b"CRASH sinyal ", &mut buf, &mut pos);
                push_dec(sig as i64, &mut buf, &mut pos);
                push(b"\n", &mut buf, &mut pos);
                libc_write(fd, buf.as_ptr(), pos);
                pos = 0;
                push(b"CRASH detail sinyal ", &mut buf, &mut pos);
                push_dec(sig as i64, &mut buf, &mut pos);
                if !info.is_null() {
                    let code = (info.add(8) as *const i32).read_unaligned();
                    let addr = (info.add(16) as *const usize).read_unaligned();
                    push(b" code ", &mut buf, &mut pos);
                    push_dec(code as i64, &mut buf, &mut pos);
                    push(b" addr 0x", &mut buf, &mut pos);
                    push_hex(addr, &mut buf, &mut pos);
                }
                if !ctx.is_null() {
                    let sp = (ctx.add(424) as *const usize).read_unaligned();
                    let pc = (ctx.add(432) as *const usize).read_unaligned();
                    push(b" sp 0x", &mut buf, &mut pos);
                    push_hex(sp, &mut buf, &mut pos);
                    push(b" pc 0x", &mut buf, &mut pos);
                    push_hex(pc, &mut buf, &mut pos);
                }
                push(b"\n", &mut buf, &mut pos);
                libc_write(fd, buf.as_ptr(), pos);
            }
            libc_signal(sig, 0); // SIG_DFL
            libc_raise(sig);
        }
    }

    fn push_dec(mut n: i64, buf: &mut [u8; 192], pos: &mut usize) {
        if n < 0 {
            if *pos < buf.len() {
                buf[*pos] = b'-';
                *pos += 1;
            }
            n = -n;
        }
        let mut digits = [0u8; 20];
        let mut d = 0;
        if n == 0 {
            digits[d] = b'0';
            d += 1;
        }
        while n > 0 {
            digits[d] = b'0' + (n % 10) as u8;
            n /= 10;
            d += 1;
        }
        while d > 0 {
            d -= 1;
            if *pos < buf.len() {
                buf[*pos] = digits[d];
                *pos += 1;
            }
        }
    }

    fn push_hex(n: usize, buf: &mut [u8; 192], pos: &mut usize) {
        let mut started = false;
        for shift in (0..16).rev() {
            let nib = ((n >> (shift * 4)) & 0xf) as u8;
            if nib != 0 || started || shift == 0 {
                started = true;
                if *pos < buf.len() {
                    buf[*pos] = if nib < 10 { b'0' + nib } else { b'a' + nib - 10 };
                    *pos += 1;
                }
            }
        }
    }

    extern "C" {
        #[link_name = "write"]
        fn libc_write(fd: i32, buf: *const u8, count: usize) -> isize;
        #[link_name = "signal"]
        fn libc_signal(sig: i32, handler: usize) -> usize;
        #[link_name = "sigaction"]
        fn libc_sigaction(sig: i32, act: *const u8, old: *mut u8) -> i32;
        #[link_name = "sigaltstack"]
        fn libc_sigaltstack(ss: *const u8, old: *mut u8) -> i32;
        #[link_name = "raise"]
        fn libc_raise(sig: i32) -> i32;
        #[link_name = "open"]
        fn libc_open(path: *const u8, flags: i32, mode: i32) -> i32;
    }

    fn install_crash_handler(game_dir: &str) {
        let path = format!("{game_dir}/horizon-crash.log\0");
        // O_WRONLY|O_CREAT|O_APPEND di Linux/Android.
        let fd = unsafe { libc_open(path.as_ptr(), 0o1 | 0o100 | 0o2000, 0o644) };
        if fd >= 0 {
            CRASH_FD.store(fd, std::sync::atomic::Ordering::SeqCst);
            // Altstack 64 KiB: handler tetap punya stack walau stack
            // thread android_main habis (dugaan stack overflow di
            // run_with, tes #68/#69). stack_t bionic arm64: ss_sp 0,
            // ss_flags 8, ss_size 16. SA_ONSTACK = 0x08000000.
            static mut ALTSTACK: [u8; 65536] = [0; 65536];
            let mut ss = [0u8; 24];
            ss[0..8].copy_from_slice(
                &(std::ptr::addr_of_mut!(ALTSTACK) as usize).to_ne_bytes(),
            );
            ss[16..24].copy_from_slice(&65536usize.to_ne_bytes());
            let alt_rc = unsafe { libc_sigaltstack(ss.as_ptr(), std::ptr::null_mut()) };
            native_log(
                game_dir,
                &format!("sigaltstack rc={alt_rc} untuk handler crash"),
            );
            for sig in [4, 6, 7, 8, 11] {
                // SIGILL, SIGABRT, SIGBUS, SIGFPE, SIGSEGV.
                // struct sigaction bionic arm64: handler 0,
                // sa_mask 8..136, sa_flags 136, sa_restorer 144.
                // SA_SIGINFO = 4, SA_ONSTACK = 0x08000000.
                let mut act = [0u8; 152];
                act[0..8].copy_from_slice(&(crash_handler as usize).to_ne_bytes());
                act[136..140].copy_from_slice(&(4i32 | 0x0800_0000).to_ne_bytes());
                unsafe { libc_sigaction(sig, act.as_ptr(), std::ptr::null_mut()) };
            }
            native_log(game_dir, "handler crash terpasang (SIGILL/SIGABRT/SIGBUS/SIGFPE/SIGSEGV)");
        } else {
            native_log(game_dir, "handler crash GAGAL membuka horizon-crash.log");
        }
    }

    #[no_mangle]
    fn android_main(app: android_activity::AndroidApp) {
        let internal: PathBuf = app
            .internal_data_path()
            .unwrap_or_else(|| PathBuf::from("/data/data/com.movtery.zalithlauncher/files"));
        let config = read_config(&internal);
        for dir in [&config.game_dir, &config.home] {
            let _ = std::fs::create_dir_all(dir);
        }
        native_log(
            &config.game_dir,
            &format!(
                "android_main mulai: gameDir={} home={} resources={} {}x{} sesi={}",
                config.game_dir,
                config.home,
                config.resources,
                config.width,
                config.height,
                if config.session_file.is_empty() { "offline" } else { "microsoft" }
            ),
        );
        install_crash_handler(&config.game_dir);
        #[cfg(target_arch = "aarch64")]
        {
            let sp: usize;
            unsafe { std::arch::asm!("mov {}, sp", out(reg) sp) };
            native_log(&config.game_dir, &format!("android_main sp awal 0x{sp:x}"));
        }
        // Panic native ikut tercatat di file yang sama.
        let panic_dir = config.game_dir.clone();
        let previous_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            native_log(&panic_dir, &format!("PANIC native: {info}"));
            previous_hook(info);
        }));
        // Seam lingkungan: persis variabel yang dibaca engine desktop.
        std::env::set_var("HORIZON_HOME", &config.home);
        if !config.session_file.is_empty() {
            std::env::set_var("HORIZON_SESSION_FILE", &config.session_file);
        }
        // Argumen Launch API resmi Horizon (docs/api/launch.md), satu
        // argumen per baris; entry::prepare membacanya di Android.
        let mut args = vec![
            "--game-dir".to_string(),
            config.game_dir.clone(),
            "--home".to_string(),
            config.home.clone(),
            "--resources".to_string(),
            config.resources.clone(),
            "--fullscreen".to_string(),
            "--width".to_string(),
            config.width.to_string(),
            "--height".to_string(),
            config.height.to_string(),
        ];
        if !config.session_file.is_empty() {
            args.push("--session-file".to_string());
            args.push(config.session_file.clone());
        }
        std::env::set_var("HORIZON_ANDROID_ARGS", args.join("\n"));
        std::env::set_current_dir(&config.game_dir).ok();

        // Activity bisa ter-recreate berkali-kali (terbukti di log
        // #46: android_main berulang 51 kali). Engine hanya boleh
        // start sekali per proses; panggilan berikutnya parkir,
        // bukan menjalankan engine kedua yang berebut surface.
        if ENGINE_STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
            native_log(
                &config.game_dir,
                "android_main berulang di proses yang sama: engine sudah jalan, thread ini parkir",
            );
            loop {
                std::thread::park();
            }
        }
        native_log(&config.game_dir, "menyerahkan AndroidApp ke seam, menjalankan engine");
        horizon_client::android_seam::set_android_app(app);
        native_log(&config.game_dir, "TAHAP AndroidApp tersimpan, engine di thread android_main");
        // GameActivity mewajibkan poll events dari thread utama
        // android_main. Terbukti di tes #67 Note 20: engine di
        // thread spawn 136 MiB panic di android-activity
        // game_activity/mod.rs:463 "Application tried to poll
        // events from non-main thread" sesudah entry::prepare
        // lolos. Jadi engine jalan langsung di thread ini.
        native_log(&config.game_dir, "TAHAP register official");
        horizon_official::register();
        native_log(&config.game_dir, "TAHAP register official selesai, masuk horizon_game::main");
        horizon_game::main();
        native_log(&config.game_dir, "TAHAP horizon_game::main selesai");
        native_log(&config.game_dir, "engine selesai/keluar dari run_main");
    }
}
