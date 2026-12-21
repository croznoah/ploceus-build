//! Panda Build desktop UI (egui + wgpu), a 1:1 port of the old Svelte UI.
//! Designs opened from `.panda` files are built by the Rust kernel (`real.rs`);
//! the agent and the other panels still show dummy data.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agent;
mod agent_browser;
mod app;
mod assembly;
mod backdrop;
mod blur;
mod brands;
mod browser;
mod browser_engine;
#[path = "../browser/src/proto.rs"]
mod browser_proto;
mod browser_setup;
mod chat;
mod chrome;
mod code;
mod data;
mod home;
mod vcs;
mod drive_thumbs;
mod editor;
mod export;
mod files;
mod hardware;
mod history;
mod icons;
mod lucide;
mod model_view;
mod models;
mod momentum;
mod params;
mod properties;
mod real;
mod rename;
mod settings;
mod simulation;
mod theme;
mod tutorial;
mod viewer;
mod widgets;

fn main() -> eframe::Result {
    // Test hook: run the agent's browser tools without a window.
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--browse") {
        std::process::exit(agent_browser::cli(args.get(i + 1).map(String::as_str).unwrap_or("")));
    }
    let icon = image::load_from_memory(include_bytes!("../assets/icon.png")).ok().map(|i| {
        let i = i.to_rgba8();
        egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Panda Build")
        .with_app_id("panda-build")
        .with_inner_size([1560.0, 980.0])
        .with_min_inner_size([900.0, 600.0]);
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    // macOS keeps its traffic lights over our header; elsewhere our own controls.
    viewport = if chrome::is_mac() {
        viewport.with_titlebar_shown(false).with_title_shown(false).with_fullsize_content_view(true)
    } else {
        // Transparent: on Linux the page is drawn inset, with its own rounded corners and shadow.
        viewport.with_decorations(false).with_transparent(cfg!(target_os = "linux"))
    };
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        multisampling: 1,
        depth_buffer: 0,
        ..Default::default()
    };
    eframe::run_native("Panda Build", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
