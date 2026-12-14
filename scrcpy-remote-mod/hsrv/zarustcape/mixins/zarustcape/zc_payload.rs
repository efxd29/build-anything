fn zc_payload(game: &mut crate::game::Game<'_>, player: u128, channel: &str, data: &[u8]) {
    crate::game::zarustcape::on_payload(game, player, channel, data);
}
