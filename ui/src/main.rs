//! Ploceus desktop UI (egui + wgpu). Designs are `.weave` files built by the
//! Rust kernel (`real.rs`); the chat runs Ploceus's agent (`agent.rs`).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod access;
mod agent;
mod agent_browser;
mod agent_tools;
mod alerts;
mod american;
mod app;
mod assemble;
mod assembly;
mod awake;
mod backdrop;
mod blur;
mod brands;
mod browser;
mod browser_engine;
#[path = "../browser/src/proto.rs"]
mod browser_proto;
mod browser_setup;
mod cells;
mod changes;
mod chat;
mod chrome;
mod data;
mod dials;
mod draft;
mod home;
mod vcs;
mod drive_thumbs;
mod thumb_cache;
mod editor;
mod endpoint;
mod export;
mod explorer;
mod exports;
mod files;
mod hardware;
mod history;
mod icons;
mod import;
mod lucide;
mod mark;
mod model_view;
mod models;
mod momentum;
mod moving;
mod prefs;
mod pages;
#[cfg(target_os = "linux")]
mod portal;
mod providers;
mod real;
mod rename;
mod reset;
mod save_bar;
mod saving;
mod settings;
mod shows;
mod slider;
mod simulation;
mod system_theme;
mod theme;
mod tutorial;
mod viewer;
mod widgets;

/// The smallest the window gets, in the screen's own points.
pub const MIN_WINDOW: [f32; 2] = [1036.0, 660.0];

fn main() {
    // Test hook: run the agent's browser tools without a window.
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--browse") {
        std::process::exit(agent_browser::cli(args.get(i + 1).map(String::as_str).unwrap_or("")));
    }
    // The agent's app tools without a window (for the sidecar and agent-eval): prints
    // {"url", "token"} on one line and serves until stdin closes.
    if args.iter().any(|a| a == "--tools-server") {
        std::process::exit(agent_tools::serve_headless());
    }
    reset::finish();
    // (What a check solved is what its page shows.)
    ploceus_eval::sim::fea::keep_whole();
    let icon = image::load_from_memory(include_bytes!("../assets/icon.png")).ok().map(|i| {
        let i = i.to_rgba8();
        egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }
    });
    // Ploceus.app has its own (`mac/Ploceus.icon`), which macOS draws as it does everyone's; one
    // set here would take its place for as long as the app runs. (An empty one sets none.)
    let icon = if in_mac_app() { Some(egui::IconData::default()) } else { icon };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Ploceus")
        .with_app_id("ploceus-build")
        .with_inner_size([1560.0, 980.0])
        .with_min_inner_size(MIN_WINDOW);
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
    // (Returns once the window is closed and the app, with what it runs, is dropped.)
    let ran = eframe::run_native("Ploceus", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))));
    if let Err(e) = &ran {
        eprintln!("Error: {e:?}");
    }
    quit(ran.is_err() as i32)
}

/// Whether this runs from a macOS app, and not as a program by itself.
fn in_mac_app() -> bool {
    cfg!(target_os = "macos") && std::env::current_exe().is_ok_and(|e| e.parent().is_some_and(|d| d.ends_with("Contents/MacOS")))
}

/// Ends the process without the C library's exit handlers. Those take the graphics drivers
/// (EGL, Mesa, LLVM) apart while other threads still run, and one of them may be in the drivers:
/// egui's screenshot thread holds the GPU device too, nobody waits for it, and when it is the last
/// to let go it closes the drivers itself. Both at once corrupted the heap. Nothing is
/// saved by exit handlers: chats, settings and files are written as they change.
fn quit(code: i32) -> ! {
    use std::io::Write as _;
    let _ = std::io::stdout().flush();
    // SAFETY: ends the process; nothing runs after it.
    #[cfg(unix)]
    unsafe {
        libc::_exit(code)
    }
    // (Windows ends the other threads before it takes libraries apart.)
    #[cfg(not(unix))]
    std::process::exit(code)
}
