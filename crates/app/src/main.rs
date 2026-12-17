//! Kinema desktop entry point (thin bootstrap; the editor itself lives in the library).

use eframe::egui;
use kinema_app::app::KinemaApp;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([960.0, 600.0])
            .with_title("Kinema"),
        ..Default::default()
    };
    eframe::run_native(
        "Kinema",
        options,
        Box::new(|cc| Ok(Box::new(KinemaApp::new(cc)))),
    )
}
