fn vc_register(commands: &mut Vec<horizon_client::mod_api::NativeCommand>) {
    crate::game::voicechat::register_commands(commands);
}
