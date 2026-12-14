//! Sanity — DaisyDisk for code comprehension.
//!
//! The pipeline, in the order it runs:
//!
//! ```text
//!   scan.rs      walk the repo (honoring .gitignore), group files by directory
//!   parse.rs     tree-sitter → functions, with signatures and doc comments
//!   heuristic.rs the offline surprise proxy + the measured doc-coverage term
//!   surprise.rs  the model-backed scorer, when one is available
//!   churn.rs     git history → the stability axis
//!   model.rs     the tree, LOC-weighted aggregation, temperature and quadrants
//! ```
//!
//! The one invariant worth stating at the top: **size is lines, color is
//! surprise, and they are independent.** Size is the axis everyone copies and the axis
//! that tells you nothing. Color is the product.

pub mod agentapi;
pub mod assessment;
pub mod blame;
pub mod churn;
pub mod cli;
pub mod clones;
#[cfg(feature = "gui")]
pub mod commands;
pub mod edges;
pub mod edits;
pub mod harness;
pub mod heuristic;
pub mod history;
pub mod findings;
pub mod links;
pub mod mcp;
pub mod model;
pub mod parse;
pub mod reports;
pub mod scan;
pub mod scancache;
pub mod screen;
pub mod search;
pub mod stamp;
pub mod surprise;
pub mod tangle;
pub mod trace;
pub mod treecache;
pub mod watch;

/// Where the macOS traffic lights sit inside the overlay titlebar.
///
/// ONLY the window builder can set this. `trafficLightPosition` is not a tauri.conf.json
/// key — it isn't in Tauri's schema, so putting it there is accepted and silently
/// ignored — and there is no runtime setter on Window. That is why the window is built
/// here rather than declared in config. The wordmark sets the top bar's layout, and the
/// inset follows it: the buttons share the wordmark's centerline.
#[cfg(all(feature = "gui", target_os = "macos"))]
pub(crate) const TRAFFIC_LIGHTS: (f64, f64) = (16.0, 22.0);

/// Build the main window in code, because the traffic-light inset above cannot be
/// expressed in config. Everything else here is what tauri.conf.json used to declare.
#[cfg(feature = "gui")]
fn build_window(app: &tauri::AppHandle) {
    use tauri::{WebviewUrl, WebviewWindowBuilder};

    let builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("Sanity")
        // The default opens larger than the minimum, but not by much: the sunburst is a
        // circle in a rectangle, so height is the binding constraint and a window that
        // starts at its own floor has no room to show anything is adjustable.
        .inner_size(1440.0, 900.0)
        // The rings need radius before they need anything else — squeezed below this the
        // inner ring collapses to unreadable slivers and the detail panel starts wrapping
        // every label. Better to refuse the size than to render a picture that cannot be
        // read and let the user conclude the tool is illegible.
        .min_inner_size(1280.0, 720.0);

    // The overlay titlebar and the inset are macOS-only APIs — they don't merely behave
    // differently elsewhere, they don't exist, so calling them unguarded fails to compile
    // on Linux and Windows. Other platforms keep their standard decorations.
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(TRAFFIC_LIGHTS.0, TRAFFIC_LIGHTS.1));

    if let Err(e) = builder.build() {
        eprintln!("sanity: main window failed to build: {e}");
    }
}

/// The three appearance items, kept so their checkmarks can be moved.
///
/// Managed as app state because a radio group has to be updated as a group: picking Dark
/// means clearing Light and System, and the handler needs all three to do it.
#[cfg(feature = "gui")]
pub struct ThemeMenu {
    pub light: tauri::menu::CheckMenuItem<tauri::Wry>,
    pub dark: tauri::menu::CheckMenuItem<tauri::Wry>,
    pub system: tauri::menu::CheckMenuItem<tauri::Wry>,
}

#[cfg(feature = "gui")]
impl ThemeMenu {
    /// Show `which` as the active one. Called from the menu handler and from the frontend
    /// on startup — the preference lives in the webview's localStorage, so Rust cannot
    /// know it at build time and the menu would otherwise open with nothing ticked.
    pub fn select(&self, which: &str) {
        let _ = self.light.set_checked(which == "light");
        let _ = self.dark.set_checked(which == "dark");
        let _ = self.system.set_checked(which == "system");
    }
}

/// The app menu.
///
/// It exists because appearance needs a home and a settings panel does not. There was
/// one — reachable only after this menu was built, since nothing had ever set
/// `showSettings` — and it emptied out: the model configuration went with Ollama, and the
/// delete-all-readings button went when readings moved into the repo, where `rm -rf
/// .sanity` does the same job against a diff you can read. What was left was one
/// three-way toggle behind a modal behind a keystroke.
///
/// The menu is otherwise the platform default, rebuilt rather than extended because Tauri
/// gives no way to insert items into the stock menu. Everything else here is a predefined
/// item, so the standard behaviors (Hide, Quit, copy/paste, ⌘W) stay the system's rather
/// than being reimplemented badly.
///
/// **Windows and Linux get a menu bar on the window, and it carries everything that has no
/// other way in.** Appearance and Export Report are reachable from nowhere else, so a
/// window without this menu has no theme override and no PDF. What it leaves out is what
/// those platforms already have or cannot honor: the Sanity submenu is a macOS convention
/// (Hide and Hide Others exist nowhere else), Edit and Window exist on macOS only because
/// the stock menu that provided ⌘C, ⌘V and ⌘M was replaced, and Install Command Line Tool
/// links `current_exe`, which on Windows is not a name a shell runs and inside an AppImage is
/// a mount that is gone once the app quits.
#[cfg(feature = "gui")]
fn build_menu(app: &tauri::AppHandle) -> tauri::Result<(tauri::menu::Menu<tauri::Wry>, ThemeMenu)> {
    use tauri::menu::{AboutMetadata, CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};

    // **The one thing a downloaded app cannot do for itself.** A Homebrew install puts
    // `sanity` on PATH through the cask's `binary` stanza; a DMG leaves a bundle in
    // /Applications with the binary buried in `Contents/MacOS`, which nothing links out of.
    // The first-run card offers this too, but onboarding is seen once and this is needed
    // whenever somebody wants the terminal half — so it lives where an app's one-off setup
    // actions belong, the same place editors put theirs.
    #[cfg(target_os = "macos")]
    let install_cli =
        MenuItem::with_id(app, "install-cli", "Install Command Line Tool…", true, None::<&str>)?;
    #[cfg(target_os = "macos")]
    let app_menu = Submenu::with_items(
        app,
        "Sanity",
        true,
        &[
            &PredefinedMenuItem::about(app, None, Some(AboutMetadata::default()))?,
            &PredefinedMenuItem::separator(app)?,
            &install_cli,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::hide(app, None)?,
            &PredefinedMenuItem::hide_others(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::quit(app, None)?,
        ],
    )?;
    // "Add Project…", which is what ⌘O does again.
    //
    // It has been all three things this menu can be. It said "Open Project…" and opened a
    // repo; then opening by hand was removed and it was quietly repointed at the connect
    // sheet while keeping its name, which is a menu doing something other than what it
    // says; then it was renamed "Connect an Agent…" to match where it actually went.
    //
    // Adding a repo by hand is the entrance now — a reader has no working directory and
    // cannot name one — so the item goes back to naming a repo, and this time the label and
    // the destination agree.
    let open_item =
        MenuItem::with_id(app, "open-project", "Add Project…", true, Some("CmdOrCtrl+O"))?;
    // A report of the repo on screen. Always enabled: the window decides whether it can make
    // one right now — nothing open, a replay up, findings still being counted — and says so in
    // the dialog, which is a sentence where a greyed item would be a riddle.
    let report_item = MenuItem::with_id(
        app,
        "export-report",
        "Export Report as PDF…",
        true,
        Some("CmdOrCtrl+Shift+E"),
    )?;
    #[cfg(target_os = "macos")]
    let file_menu = Submenu::with_items(
        app,
        "File",
        true,
        &[&open_item, &PredefinedMenuItem::separator(app)?, &report_item],
    )?;
    // Exit is where Windows looks for it. GTK has no predefined Quit and drops the item
    // without an error, so on Linux the File menu ends at the report and the window's close
    // button is the way out — which is that platform's convention anyway.
    #[cfg(not(target_os = "macos"))]
    let file_menu = Submenu::with_items(
        app,
        "File",
        true,
        &[
            &open_item,
            &PredefinedMenuItem::separator(app)?,
            &report_item,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::quit(app, Some("Exit"))?,
        ],
    )?;

    // Without an Edit menu the standard clipboard shortcuts stop working in text fields —
    // on macOS ⌘C and ⌘V are menu items, not free behavior, so replacing the stock menu
    // silently breaks typing anywhere until they are put back.
    #[cfg(target_os = "macos")]
    let edit_menu = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ],
    )?;
    // Appearance lives here rather than in a panel: it is one setting, it is a radio
    // group, and macOS has had a place for exactly that shape since before this app.
    let light = CheckMenuItem::with_id(app, "theme-light", "Light", true, false, None::<&str>)?;
    let dark = CheckMenuItem::with_id(app, "theme-dark", "Dark", true, false, None::<&str>)?;
    let system = CheckMenuItem::with_id(app, "theme-system", "System", true, true, None::<&str>)?;
    let view_menu = Submenu::with_items(
        app,
        "View",
        true,
        &[&Submenu::with_items(app, "Appearance", true, &[&light, &dark, &system])?],
    )?;

    #[cfg(target_os = "macos")]
    let menu = {
        let window_menu = Submenu::with_items(
            app,
            "Window",
            true,
            &[&PredefinedMenuItem::minimize(app, None)?, &PredefinedMenuItem::close_window(app, None)?],
        )?;
        Menu::with_items(app, &[&app_menu, &file_menu, &edit_menu, &view_menu, &window_menu])?
    };
    // About is the one thing from the Sanity submenu worth carrying over: it is where the
    // version is, which is the first question about any bug report. Named here because only
    // macOS fills an empty `AboutMetadata` from the bundle; elsewhere the dialog shows only
    // what it is handed.
    #[cfg(not(target_os = "macos"))]
    let menu = {
        let info = app.package_info();
        let about = AboutMetadata {
            name: Some("Sanity".into()),
            version: Some(info.version.to_string()),
            ..Default::default()
        };
        let help_menu = Submenu::with_items(
            app,
            "Help",
            true,
            &[&PredefinedMenuItem::about(app, Some("About Sanity"), Some(about))?],
        )?;
        Menu::with_items(app, &[&file_menu, &view_menu, &help_menu])?
    };
    Ok((menu, ThemeMenu { light, dark, system }))
}

#[cfg(feature = "gui")]
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    run_opening(None)
}

/// The window, opening `repo` once it is up — `sanity .`. See [`cli::launch_target`].
#[cfg(feature = "gui")]
pub fn run_opening(repo: Option<std::path::PathBuf>) {
    // Shared with the loopback agent API so an MCP client can see the scan that is
    // currently on screen — the whole point is that the human and the agent are looking
    // at the same thing.
    let state: agentapi::Shared = Default::default();
    let api_state = state.clone();

    tauri::Builder::default()
        .manage(state)
        .setup(move |_app| {
            build_window(_app.handle());
            crate::harness::warm();
            // Off the launch path: `readdir` and `unlink` over a few hundred names, holding
            // nothing anybody is waiting for. See `reports::sweep_slots` for what it takes.
            std::thread::spawn(crate::reports::sweep_slots);
            {
                use tauri::{Emitter, Manager};
                match build_menu(_app.handle()) {
                    Ok((menu, themes)) => {
                        let _ = _app.set_menu(menu);
                        _app.manage(themes);
                        _app.on_menu_event(|app, event| {
                            if event.id() == "open-project" {
                                for w in app.webview_windows().values() {
                                    let _ = w.emit("open-project", ());
                                }
                                return;
                            }
                            // Emitted rather than run here, so the window reports the
                            // outcome. The link either lands somewhere already on PATH or
                            // it does not, and that distinction is the whole answer — a
                            // menu item that silently succeeds tells nobody which happened.
                            if event.id() == "install-cli" {
                                for w in app.webview_windows().values() {
                                    let _ = w.emit("install-cli", ());
                                }
                                return;
                            }
                            // The report is drawn from the map on screen, so only the window
                            // can make one — see `web/src/lib/report.ts`.
                            if event.id() == "export-report" {
                                for w in app.webview_windows().values() {
                                    let _ = w.emit("export-report", ());
                                }
                                return;
                            }
                            let Some(which) = event.id().0.strip_prefix("theme-") else {
                                return;
                            };
                            if let Some(themes) = app.try_state::<ThemeMenu>() {
                                themes.select(which);
                            }
                            // The webview owns the preference and its persistence; Rust
                            // owns the checkmarks. Neither keeps a copy of the other's
                            // state, which is what stops the two drifting.
                            for w in app.webview_windows().values() {
                                let _ = w.emit("set-theme", which);
                            }
                        });
                    }
                    // A menu that fails to build must not take the app with it — losing
                    // ⌘, is a smaller problem than losing the window.
                    Err(e) => eprintln!("sanity: menu unavailable: {e}"),
                }
            }
            // Bring back whatever was open before. The window follows the active
            // project as soon as it reappears, so a restart lands you where you were.
            // The window's own emitter, so a launch draws the map assembling exactly as
            // adding a project does — see `scan-shape`.
            let shape_app = _app.handle().clone();
            let tick_app = _app.handle().clone();
            agentapi::restore(
                api_state.clone(),
                move |key: &str, files: &[crate::scan::ShapeFile]| {
                    use tauri::Emitter;
                    let _ = shape_app
                        .emit("scan-shape", crate::scan::ShapeBatch { project: key, files });
                },
                move |key: &str, p: &crate::scan::Progress| {
                    use tauri::Emitter;
                    let _ = tick_app
                        .emit("scan-progress", crate::scan::Tick { project: key, progress: p });
                },
            );
            // Stamped here for the same reason `serve` stamps it: read lazily on the first
            // `/health`, it would describe whatever binary is at this path by then. The
            // window is never retired over it — a CLI on a newer build says so and carries
            // on — but a wrong answer would send that warning to the wrong person.
            let _ = agentapi::build_id();
            if let Some(repo) = repo {
                tauri::async_runtime::spawn(agentapi::open_for_person(api_state.clone(), repo));
            }
            tauri::async_runtime::spawn(async move {
                if let Err(e) = agentapi::serve(api_state).await {
                    eprintln!("agent API not available: {e}");
                }
            });
            Ok(())
        })
        // Opening a second copy should focus the window you already have, not start a
        // second scan of the same repo. A second copy started as `sanity .` hands over the
        // repo it was asked for, and this window opens it: the other process has already
        // checked the path and recorded it, and exits the moment this runs.
        //
        // No arguments counts as a terminal here. The launcher case `launch_target` guards
        // against does not reach this: a second double-click activates the running app
        // rather than starting a process.
        .plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
            use tauri::Manager;
            let args = argv.get(1..).unwrap_or_default();
            if let Ok(Some(repo)) = cli::launch_target(args, std::path::Path::new(&cwd), true) {
                let state = app.state::<agentapi::Shared>().inner().clone();
                tauri::async_runtime::spawn(agentapi::open_for_person(state, repo));
            }
            if let Some(w) = app.webview_windows().values().next() {
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            commands::scan_repo,
            commands::stop_scan,
            commands::stop_history,
            commands::history_tables,
            commands::history_log,
            commands::history_scoped,
            commands::repo_remote,
            commands::history_deltas,
            commands::history_funcs,
            commands::languages,
            commands::sync_theme_menu,
            commands::read_source,
            commands::open_code_window,
            commands::agent_reports,
            commands::projects,
            commands::project_scan,
            commands::file_functions,
            commands::search_project,
            commands::project_report,
            commands::save_rule,
            commands::delete_rule,
            commands::reset_rule,
            commands::balance_rules,
            commands::apply_balance,
            commands::stock_rules,
            commands::decide_finding,
            commands::undecide_finding,
            commands::project_decisions,
            commands::function_links,
            commands::function_forks,
            commands::function_sources,
            commands::function_history,
            commands::commit_detail,
            commands::scan_history,
            commands::warm_history,
            commands::trace_project,
            commands::stop_trace,
            commands::estimate_trace,
            commands::explain_trace,
            commands::set_explain_trace,
            commands::add_project,
            commands::harnesses,
            commands::read_curve,
            commands::forget_project,
            commands::reset_project,
            commands::reorder_projects,
            commands::select_project,
            commands::install_cli,
            commands::cli_status,
            commands::set_reader,
            commands::start_check,
            commands::stop_check,
            commands::save_movie,
            commands::save_pdf,
            commands::repo_head,
        ])
        .build(tauri::generate_context!())
        .expect("error while running sanity")
        .run(|_app, event| {
            // The backend is a thread in THIS process, so quitting the window takes the
            // server with it — but the endpoint file naming it survived, and every later
            // caller was sent to a dead port. `mcp.rs` then read the surviving file as
            // "something is there, this is transient" and told readers to retry into a
            // hole. Withdrawing the claim is what makes the app's exit legible to the
            // shim: nothing answering AND no file is a state `sanity_open` knows how to
            // fix by starting a backend.
            if let tauri::RunEvent::Exit = event {
                // Before the claim is withdrawn, because the readers still need the
                // backend's address to be told to stop being useful. They are children of
                // this process and nothing about quitting a window kills them: left alone
                // they would go on spending tokens on readings with nowhere to land.
                use tauri::Manager;
                if let Some(state) = _app.try_state::<agentapi::Shared>() {
                    agentapi::stop_all_runs(&state);
                }
                agentapi::release_endpoint(std::process::id());
            }
        });
}
