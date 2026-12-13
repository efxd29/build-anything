fn vc_logged_out(game: &mut crate::game::Game<'_>, player: u128, name: &str) {
    let _ = name;
    crate::game::voicechat::on_logged_out(game, player);
}
