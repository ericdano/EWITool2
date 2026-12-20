#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // no console window on Windows

use eframe::egui;
use ewitool_app::app;

fn main() -> eframe::Result {
    // Windows release builds have no console of their own, so the
    // command-line options (--fetch, --midi-check, --smoke) would print
    // nothing. Borrow the console they were started from, if any.
    #[cfg(windows)]
    if std::env::args().len() > 1 {
        use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
        // SAFETY: no pointers involved; fails harmlessly without a console.
        unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }

    // Used by release checks to confirm an installed build starts.
    if std::env::args().any(|a| a == "--smoke") {
        println!("{} {} started", app::APP_NAME, app::APP_VERSION);
        return Ok(());
    }

    let args: Vec<String> = std::env::args().collect();

    // Look for a newer release; `--update --install` installs it over this
    // copy without relaunching (for testing updates).
    if args.iter().any(|a| a == "--update") {
        if let Err(e) = ewitool_app::update::cli(&args) {
            eprintln!("Update: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }

    // Troubleshooting: list MIDI ports and look for the EWI without the GUI.
    if let Some(i) = args.iter().position(|a| a == "--midi-check") {
        if let Err(e) = ewitool_app::midi::diagnose(args.get(i + 1).map(String::as_str)) {
            eprintln!("MIDI error: {e}");
        }
        return Ok(());
    }

    // Back up the EWI's patches without the GUI.
    if let Some(i) = args.iter().position(|a| a == "--fetch") {
        let (Some(port), Some(file)) = (args.get(i + 1), args.get(i + 2)) else {
            eprintln!("usage: ewitool2 --fetch <MIDI port> <file.syx>");
            std::process::exit(2);
        };
        if let Err(e) = ewitool_app::midi::fetch_to_file(port, std::path::Path::new(file)) {
            eprintln!("Fetch failed: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }

    #[cfg(target_os = "ios")]
    ios_log::init();
    // Started by an update: let the old version quit first.
    ewitool_app::update::after_launch();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(app::APP_NAME)
        .with_inner_size([1280.0, 860.0])
        .with_min_inner_size([800.0, 500.0]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icons/logo.png"))
    {
        viewport = viewport.with_icon(icon);
    }

    eframe::run_native(
        app::APP_NAME,
        eframe::NativeOptions {
            viewport,
            wgpu_options: wgpu_options(),
            ..Default::default()
        },
        Box::new(|cc| {
            #[allow(unused_mut)]
            let mut app = app::App::new();
            // A real macOS menu bar instead of menus inside the window.
            #[cfg(target_os = "macos")]
            app.install_native_menu(&cc.egui_ctx);
            let _ = cc;
            Ok(Box::new(app))
        }),
    )
}

/// Ask the GPU for exactly the limits it has: egui-wgpu's defaults ask for
/// more than the iOS simulator offers (max_inter_stage_shader_variables).
#[cfg(target_os = "ios")]
fn wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::egui_wgpu::{wgpu, WgpuSetup, WgpuSetupCreateNew};
    use std::sync::Arc;
    eframe::egui_wgpu::WgpuConfiguration {
        wgpu_setup: WgpuSetup::CreateNew(WgpuSetupCreateNew {
            device_descriptor: Arc::new(|adapter| wgpu::DeviceDescriptor {
                label: Some("egui wgpu device"),
                required_limits: adapter.limits(),
                ..Default::default()
            }),
            // eframe fills in the display handle.
            ..WgpuSetupCreateNew::without_display_handle()
        }),
        ..Default::default()
    }
}

#[cfg(not(target_os = "ios"))]
fn wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
    Default::default()
}

/// iOS has no terminal: send eframe/wgpu warnings and errors to stderr,
/// which `xcrun simctl launch --console` and Xcode show.
#[cfg(target_os = "ios")]
mod ios_log {
    struct Stderr;
    impl log::Log for Stderr {
        fn enabled(&self, m: &log::Metadata) -> bool {
            m.level() <= log::Level::Warn
        }
        fn log(&self, r: &log::Record) {
            if self.enabled(r.metadata()) {
                eprintln!("[{} {}] {}", r.level(), r.target(), r.args());
            }
        }
        fn flush(&self) {}
    }
    pub fn init() {
        if log::set_logger(&Stderr).is_ok() {
            log::set_max_level(log::LevelFilter::Warn);
        }
    }
}
