//! Kinema desktop entry point (thin bootstrap; the editor itself lives in the library).

use eframe::egui;
use kinema_app::app::KinemaApp;

// On Android the entry point is `kinema_app::android_main` in the library (cdylib);
// this empty main only exists so the binary target still links there.
#[cfg(target_os = "android")]
fn main() {}

#[cfg(not(target_os = "android"))]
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
