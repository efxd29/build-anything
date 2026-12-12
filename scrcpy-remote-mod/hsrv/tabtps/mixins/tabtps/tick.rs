// Once a server tick, as it starts: the tick times the server itself recorded
// (`native_tick_times`, what `/tick query` reads) go to the meter, and once a
// second every player on gets the line under their Tab list (`native_tab_list`).
fn tick(game: &mut crate::game::Game<'_>, phase: horizon_client::mod_api::ServerTickPhase) {
    if !matches!(
        phase,
        horizon_client::mod_api::ServerTickPhase::ServerTickStart { .. }
    ) {
        return;
    }
    let times = game.native_tick_times();
    let Some(reading) = crate::game::tabtps::tick(std::time::Instant::now(), &times) else {
        return;
    };
    let footer = crate::game::tabtps::footer(reading).into_iter().fold(
        horizon_client::text::Text::empty(),
        |text, (run, color)| text.append(horizon_client::text::Text::colored(run, color)),
    );
    let header = horizon_client::text::Text::empty();
    for player in game.native_server_players() {
        game.native_tab_list(player.uuid, &header, &footer);
    }
}
