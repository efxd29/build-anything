//! Jembatan JNI ke layanan Android yang tidak tersedia lewat NDK murni:
//! clipboard, membuka URL (Intent), path APK, refresh rate display.
//! Ini padanan Android dari layanan desktop GPUI, ditulis sendiri di atas
//! `jni` + `AndroidApp` (bukan modul fork mana pun).

use android_activity::AndroidApp;
use anyhow::{anyhow, Result};
use jni::objects::{JObject, JString, JValue};
use jni::{JNIEnv, JavaVM};

/// Jalankan closure dengan `JNIEnv` + objek Activity (global ref tak dimiliki;
/// jangan di-delete). Exception Java dibersihkan agar tidak meracuni panggilan
/// JNI berikutnya.
fn with_activity<T>(
    app: &AndroidApp,
    f: impl FnOnce(&mut JNIEnv, &JObject) -> Result<T>,
) -> Result<T> {
    // SAFETY: vm_as_ptr/activity_as_ptr valid selama AndroidApp hidup, dan
    // closure hanya memakai keduanya selama panggilan ini.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }
        .map_err(|e| anyhow!("JavaVM::from_raw gagal: {e}"))?;
    let mut guard = vm
        .attach_current_thread()
        .map_err(|e| anyhow!("attach_current_thread gagal: {e}"))?;
    let env: &mut JNIEnv = &mut guard;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr() as jni::sys::jobject) };
    let result = f(env, &activity);
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    // JObject jni 0.21 tidak mengimplementasikan Drop, jadi global ref
    // Activity yang tidak kita miliki tidak akan terhapus oleh wrapper ini.
    result
}

fn call_object<'local>(
    env: &mut JNIEnv<'local>,
    obj: &JObject,
    name: &str,
    sig: &str,
    args: &[JValue],
) -> Result<JObject<'local>> {
    let value = env
        .call_method(obj, name, sig, args)
        .map_err(|e| anyhow!("call {name}{sig} gagal: {e}"))?;
    let object = value
        .l()
        .map_err(|e| anyhow!("hasil {name} bukan objek: {e}"))?;
    if object.is_null() {
        return Err(anyhow!("{name} mengembalikan null"));
    }
    Ok(object)
}

fn java_string<'local>(env: &mut JNIEnv<'local>, text: &str) -> Result<JString<'local>> {
    env.new_string(text)
        .map_err(|e| anyhow!("new_string gagal: {e}"))
}

fn object_to_string(env: &mut JNIEnv, obj: &JObject) -> Result<String> {
    // CharSequence/String -> toString()
    let string_obj = call_object(env, obj, "toString", "()Ljava/lang/String;", &[])?;
    let jstring = JString::from(string_obj);
    let java_str = env
        .get_string(&jstring)
        .map_err(|e| anyhow!("get_string gagal: {e}"))?;
    Ok(String::from(java_str))
}

/// Tulis teks ke clipboard sistem (ClipboardManager.setPrimaryClip).
pub fn clipboard_write_text(app: &AndroidApp, text: &str) -> Result<()> {
    with_activity(app, |env, activity| {
        let service_name = java_string(env, "clipboard")?;
        let manager = call_object(
            env,
            activity,
            "getSystemService",
            "(Ljava/lang/String;)Ljava/lang/Object;",
            &[JValue::Object(&service_name)],
        )?;
        let label = java_string(env, "gpui")?;
        let value = java_string(env, text)?;
        let clip_data_class = env
            .find_class("android/content/ClipData")
            .map_err(|e| anyhow!("find ClipData gagal: {e}"))?;
        let clip = env
            .call_static_method(
                &clip_data_class,
                "newPlainText",
                "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;",
                &[JValue::Object(&label), JValue::Object(&value)],
            )
            .map_err(|e| anyhow!("ClipData.newPlainText gagal: {e}"))?
            .l()
            .map_err(|e| anyhow!("hasil newPlainText bukan objek: {e}"))?;
        env.call_method(
            &manager,
            "setPrimaryClip",
            "(Landroid/content/ClipData;)V",
            &[JValue::Object(&clip)],
        )
        .map_err(|e| anyhow!("setPrimaryClip gagal: {e}"))?;
        Ok(())
    })
}

/// Baca teks dari clipboard sistem. `Ok(None)` bila kosong/bukan teks.
pub fn clipboard_read_text(app: &AndroidApp) -> Result<Option<String>> {
    with_activity(app, |env, activity| {
        let service_name = java_string(env, "clipboard")?;
        let manager = call_object(
            env,
            activity,
            "getSystemService",
            "(Ljava/lang/String;)Ljava/lang/Object;",
            &[JValue::Object(&service_name)],
        )?;
        let has_clip = env
            .call_method(&manager, "hasPrimaryClip", "()Z", &[])
            .map_err(|e| anyhow!("hasPrimaryClip gagal: {e}"))?
            .z()
            .unwrap_or(false);
        if !has_clip {
            return Ok(None);
        }
        let clip = call_object(
            env,
            &manager,
            "getPrimaryClip",
            "()Landroid/content/ClipData;",
            &[],
        )?;
        let count = env
            .call_method(&clip, "getItemCount", "()I", &[])
            .map_err(|e| anyhow!("getItemCount gagal: {e}"))?
            .i()
            .unwrap_or(0);
        if count <= 0 {
            return Ok(None);
        }
        let item = call_object(
            env,
            &clip,
            "getItemAt",
            "(I)Landroid/content/ClipData$Item;",
            &[JValue::Int(0)],
        )?;
        let text = call_object(
            env,
            &item,
            "coerceToText",
            "(Landroid/content/Context;)Ljava/lang/CharSequence;",
            &[JValue::Object(activity)],
        )?;
        Ok(Some(object_to_string(env, &text)?))
    })
}

/// Buka URL lewat Intent ACTION_VIEW (browser/aplikasi terkait).
pub fn open_url(app: &AndroidApp, url: &str) -> Result<()> {
    with_activity(app, |env, activity| {
        let url_string = java_string(env, url)?;
        let uri_class = env
            .find_class("android/net/Uri")
            .map_err(|e| anyhow!("find Uri gagal: {e}"))?;
        let uri = env
            .call_static_method(
                &uri_class,
                "parse",
                "(Ljava/lang/String;)Landroid/net/Uri;",
                &[JValue::Object(&url_string)],
            )
            .map_err(|e| anyhow!("Uri.parse gagal: {e}"))?
            .l()
            .map_err(|e| anyhow!("hasil Uri.parse bukan objek: {e}"))?;
        let intent_class = env
            .find_class("android/content/Intent")
            .map_err(|e| anyhow!("find Intent gagal: {e}"))?;
        let action = java_string(env, "android.intent.action.VIEW")?;
        let intent = env
            .new_object(
                &intent_class,
                "(Ljava/lang/String;Landroid/net/Uri;)V",
                &[JValue::Object(&action), JValue::Object(&uri)],
            )
            .map_err(|e| anyhow!("new Intent gagal: {e}"))?;
        env.call_method(
            activity,
            "startActivity",
            "(Landroid/content/Intent;)V",
            &[JValue::Object(&intent)],
        )
        .map_err(|e| anyhow!("startActivity gagal: {e}"))?;
        Ok(())
    })
}

/// Path file APK aplikasi ini (Context.getPackageCodePath).
pub fn app_path(app: &AndroidApp) -> Result<std::path::PathBuf> {
    with_activity(app, |env, activity| {
        let path = call_object(
            env,
            activity,
            "getPackageCodePath",
            "()Ljava/lang/String;",
            &[],
        )?;
        Ok(std::path::PathBuf::from(object_to_string(env, &path)?))
    })
}

/// Refresh rate display utama dalam Hz, best-effort.
pub fn display_refresh_rate_hz(app: &AndroidApp) -> Option<f32> {
    with_activity(app, |env, activity| {
        let window_manager = call_object(
            env,
            activity,
            "getWindowManager",
            "()Landroid/view/WindowManager;",
            &[],
        )?;
        let display = call_object(
            env,
            &window_manager,
            "getDefaultDisplay",
            "()Landroid/view/Display;",
            &[],
        )?;
        let rate = env
            .call_method(&display, "getRefreshRate", "()F", &[])
            .map_err(|e| anyhow!("getRefreshRate gagal: {e}"))?
            .f()
            .map_err(|e| anyhow!("hasil getRefreshRate bukan float: {e}"))?;
        Ok(rate)
    })
    .ok()
    .filter(|rate| rate.is_finite() && *rate > 0.0)
}

/// Akhiri activity (Activity.finish) — padanan quit desktop.
pub fn finish_activity(app: &AndroidApp) -> Result<()> {
    with_activity(app, |env, activity| {
        env.call_method(activity, "finish", "()V", &[])
            .map_err(|e| anyhow!("finish gagal: {e}"))?;
        Ok(())
    })
}
