fn vc_logged_in(game: &mut crate::game::Game<'_>, player: u128, name: &str) {
    crate::game::voicechat::on_logged_in(game, player, name);
}
