//! Kinema editor UI as a library, so the Android entry point can reuse the exact same
//! `KinemaApp` instead of copy-pasting the desktop `main`.

pub mod app;

/// Android entry point (called by the Gradle `MainActivity` wrapper through
/// `android-activity`). Build with `cargo ndk -t arm64-v8a build --release`.
#[cfg(target_os = "android")]
#[no_mangle]
pub fn android_main(android_app: winit::platform::android::activity::AndroidApp) {
    let options = eframe::NativeOptions {
        event_loop_builder: Some(Box::new(move |builder| {
            use winit::platform::android::EventLoopBuilderExtAndroid;
            builder.with_android_app(android_app);
        })),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Kinema",
        options,
        Box::new(|cc| Ok(Box::new(app::KinemaApp::new(cc)))),
    );
}
