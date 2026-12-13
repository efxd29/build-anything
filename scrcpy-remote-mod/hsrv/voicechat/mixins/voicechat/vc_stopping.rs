fn vc_stopping(dedicated: bool) {
    let _ = dedicated;
    crate::game::voicechat::shutdown();
}
