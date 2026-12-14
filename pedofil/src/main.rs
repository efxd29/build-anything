fn main() -> eframe::Result {
    eframe::run_native(
        "Pedofil",
        eframe::NativeOptions::default(),
        Box::new(|_cc| Ok(Box::new(main::PedofilApp::default()))),
    )
}
