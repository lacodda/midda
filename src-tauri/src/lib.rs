//! midda-desktop: the Tauri door onto midda-core.
//!
//! The window owns no scanning logic. It opens a folder, polls how the read
//! and the upkeep are going, and reads rows out of the tree — everything
//! about what a byte means lives in the core, so the command line
//! (`midda-cli`) gets the same answers without a second implementation to
//! keep in step.

mod elevate;
mod explorer;
mod own;
mod session;
mod settings;
mod volumes;

use midda_core::home::Home;
use tauri::Manager as _;
use tauri_plugin_window_state::StateFlags;

/// Build and run the desktop application.
pub fn run() {
    let launch = elevate::parse(std::env::args());
    // A window started by "accelerate" opens only once the one that started it
    // has closed: two WebViews at different elevation cannot share one data
    // directory — and the closing one saves the index the new one opens.
    if let Some(pid) = launch.after {
        elevate::wait_for(pid);
    }
    // Where the core says, so the command line keeps the same log and reads
    // the same rules. The folders are the ones Tauri keeps the WebView's own
    // data in.
    let home = Home::of_this_account().unwrap_or_else(|| {
        let otherwise = std::env::temp_dir().join("midda");
        Home::at(otherwise.clone(), otherwise)
    });
    if midda_core::platform::is_elevated() {
        elevate::keep_apart(&home);
    }

    let app = tauri::Builder::default()
        .manage(session::Session::new(&home))
        .manage(settings::Memory::new(&home))
        .setup(|app| {
            show_if_the_page_never_does(app.handle());
            std::thread::spawn(explorer::mend);
            Ok(())
        })
        .plugin(tauri_plugin_dialog::init())
        // Where the window was and how large. Not whether it was shown: the
        // window opens hidden and is shown by the page once it has painted.
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED)
                .build(),
        )
        .manage(elevate::Pending::new(launch.open))
        .invoke_handler(tauri::generate_handler![
            volumes::list_volumes,
            settings::remembered,
            settings::remember,
            explorer::folder_menu,
            explorer::set_folder_menu,
            session::start_scan,
            session::open_picture,
            session::scan_progress,
            session::cancel_scan,
            session::rescan,
            session::list_children,
            session::trail_to,
            session::trail_to_path,
            session::treemap,
            session::changes_since,
            session::snapshots,
            session::take_snapshot,
            session::save_as_file,
            session::delete_snapshot,
            session::compare_snapshots,
            session::comparison_report,
            session::top_growth,
            session::findings,
            session::fills,
            session::cleanup_reach,
            session::run_cleanup,
            session::disks,
            session::docker_usage,
            session::layers,
            session::compress_entry,
            session::cancel_compress,
            session::delete_findings,
            session::cancel_delete,
            session::deletion_log,
            session::duplicates,
            session::cancel_search,
            session::link_copies,
            session::cancel_link,
            own::own_rules,
            own::read_rules_again,
            own::add_rules_file,
            own::save_rules_file,
            own::remove_rules_file,
            own::open_rules_folder,
            own::keep_entry,
            own::let_go,
            elevate::acceleration,
            elevate::accelerate,
            elevate::launch_request,
        ])
        .build(tauri::generate_context!())
        .expect("error while building the midda application");

    app.run(|app, event| {
        // The index is saved on the way out, however the way out was taken:
        // the close button, "accelerate", the end of the session.
        if let tauri::RunEvent::Exit = event
            && let Some(session) = app.try_state::<session::Session>()
        {
            session.close();
        }
    });
}

/// How long the page has to show the window before this side does.
///
/// The page shows it the moment the splash has painted, which on any machine
/// is well under a second; three is a margin, not an estimate.
const SHOW_DEADLINE: std::time::Duration = std::time::Duration::from_secs(3);

/// Shows the window after [`SHOW_DEADLINE`] if the page has not.
///
/// The window is created hidden (`tauri.conf.json`) so that nothing white is
/// ever seen before the splash, and the page shows it. A page that failed
/// before its first line - a bundle that did not load, a module that threw on
/// import - would then leave a running process with no window at all, and a
/// second launch would look like the first one failing too. A window that
/// appears late and says what went wrong in its console is the better failure.
/// `show` on a window already shown does nothing.
fn show_if_the_page_never_does(app: &tauri::AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    std::thread::spawn(move || {
        std::thread::sleep(SHOW_DEADLINE);
        // Nothing to report to: if the window cannot be shown, it is gone.
        let _ = window.show();
    });
}
