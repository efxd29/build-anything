fn zc_logged_out(game: &mut crate::game::Game<'_>, player: u128, name: &str) {
    let _ = name;
    crate::game::zarustcape::on_logged_out(game, player);
}
