//! Kinema editor UI as a library, so the Android entry point can reuse the exact same
//! `KinemaApp` instead of copy-pasting the desktop `main`.

pub mod app;

/// File access behind a trait: on Android this will be backed by SAF (`content://` URIs)
/// instead of raw paths, without changing the editor.
pub trait ProjectStorage {
    fn read(&self, path: &str) -> Result<String, String>;
    fn write(&self, path: &str, data: &str) -> Result<(), String>;
}

/// Plain filesystem storage (desktop).
pub struct DesktopStorage;

impl ProjectStorage for DesktopStorage {
    fn read(&self, path: &str) -> Result<String, String> {
        std::fs::read_to_string(path).map_err(|e| e.to_string())
    }

    fn write(&self, path: &str, data: &str) -> Result<(), String> {
        std::fs::write(path, data).map_err(|e| e.to_string())
    }
}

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
