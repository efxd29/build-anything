fn vc_command(
    game: &mut crate::game::Game<'_>,
    player: &horizon_client::mod_api::NativeServerPlayer,
    command: &str,
    ran: &mut bool,
) {
    if crate::game::voicechat::perform_command(game, player.uuid, player.permission, command) {
        *ran = true;
    }
}
