mod commands;
mod error;
mod processing;
mod setup;
mod util;
mod video;

use commands::{local_video, pipeline, setup as setup_commands, video_info, video_url};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            video_url::probe_video_url,
            local_video::probe_local_video,
            local_video::extract_frames,
            video_info::capabilities,
            setup_commands::install_tool,
            setup_commands::start_ollama,
            setup_commands::set_ollama_model,
            setup_commands::pull_ollama_model,
            setup_commands::open_external,
            pipeline::run_pipeline,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tutoX");
}
