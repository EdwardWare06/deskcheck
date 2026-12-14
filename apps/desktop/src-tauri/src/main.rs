// No console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod exam_mode;
mod instructor;
mod integrity;
mod live;
mod practice;
mod preflight;
mod relay;

use std::sync::Arc;

use tauri::{Manager, RunEvent, WindowEvent};

use crate::exam_mode::ExamMode;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,deskcheck=debug".into()),
        )
        .init();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        // Updates are checked from the web view, which keeps them off exam
        // screens (src/updates). The feed and public key are in tauri.conf.json.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let sink: deskcheck_lockdown::EventSink = Arc::new(move |event| integrity::on_event(&handle, event));
            app.manage(ExamMode::new(sink));
            app.manage(practice::PracticeState::default());
            app.manage(live::LiveState::default());
            app.manage(instructor::Hosting::default());
            app.manage(instructor::Grading::default());
            Ok(())
        })
        .on_window_event(|window, event| {
            let mode = window.state::<ExamMode>();
            match event {
                WindowEvent::Focused(focused) => mode.focus_changed(*focused),
                WindowEvent::CloseRequested { api, .. } if mode.is_locked() => {
                    // Closing the exam window is not possible while locked; the
                    // student submits instead.
                    api.prevent_close();
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            exam_mode::exam_begin,
            exam_mode::exam_end,
            integrity::report_integrity,
            live::live_join,
            live::live_journal,
            live::live_run,
            live::live_submit,
            live::live_ask,
            live::live_leave,
            live::live_resume_info,
            practice::practice_start,
            practice::practice_submit,
            practice::practice_run,
            preflight::preflight,
            preflight::app_info,
            instructor::library::library_list,
            instructor::library::library_read,
            instructor::library::library_save,
            instructor::library::library_save_source,
            instructor::library::library_create,
            instructor::library::library_duplicate,
            instructor::library::library_delete,
            instructor::library::library_import,
            instructor::library::library_export,
            instructor::library::exam_languages,
            instructor::hosting::host_start,
            instructor::hosting::host_sessions,
            instructor::hosting::host_resume,
            instructor::hosting::host_current,
            instructor::hosting::host_snapshot,
            instructor::hosting::host_command,
            instructor::hosting::host_detail,
            instructor::hosting::host_stop,
            instructor::hosting::host_discard,
            instructor::hosting::host_results,
            instructor::hosting::host_environment,
            instructor::hosting::host_relay_status,
            instructor::hosting::session_list,
            instructor::hosting::session_results,
            instructor::hosting::session_snapshot,
            instructor::hosting::session_detail,
            instructor::hosting::session_replay,
            instructor::hosting::session_delete,
            instructor::grading::grading_sheet,
            instructor::grading::grading_progress,
            instructor::grading::grade_set,
            instructor::grading::grading_run_tests,
            instructor::grading::runner_status,
            instructor::stats::session_stats,
            instructor::accommodations::accommodations_get,
            instructor::accommodations::accommodations_set,
            instructor::hosting::save_csv,
            instructor::canvas::canvas_status,
            instructor::canvas::canvas_connect,
            instructor::canvas::canvas_disconnect,
            instructor::canvas::canvas_courses,
            instructor::canvas::canvas_students,
            instructor::canvas::canvas_assignments,
            instructor::canvas::canvas_export,
            instructor::canvas::session_canvas_link,
            instructor::canvas::canvas_link_session,
        ])
        .build(tauri::generate_context!())
        .expect("failed to build the Deskcheck app");

    app.run(|handle, event| {
        if let RunEvent::ExitRequested { api, .. } = event
            && handle.state::<ExamMode>().is_locked() {
                api.prevent_exit();
            }
    });
}
