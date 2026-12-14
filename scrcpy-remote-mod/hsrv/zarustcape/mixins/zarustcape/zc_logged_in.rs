fn zc_logged_in(game: &mut crate::game::Game<'_>, player: u128, name: &str) {
    let _ = name;
    crate::game::zarustcape::on_logged_in(game, player);
}
