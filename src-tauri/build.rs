/// Every IPC command must be listed here. Tauri then generates an `allow-<command>` permission,
/// and a window can only call the commands its capability grants.
const COMMANDS: &[&str] = &[
    // workspaces.rs
    "list_workspaces",
    "save_workspace",
    "delete_workspace",
    "clear_workspace_data",
    "check_server_health",
    "open_workspace",
    "open_offline_studio",
    // fonts.rs
    "list_local_fonts",
    "read_local_font",
    // designs.rs
    "pick_designs",
    "convert_design",
    "read_design",
    "drop_design",
    // fig_importer
    "analyze_fig_libraries",
    "import_fig_file",
    "take_opened_files",
    "import_penpot_offline",
    // mcp
    "mcp_canvas_subscribe",
    "mcp_command_response",
    "mcp_canvas_status",
    "mcp_status",
    "mcp_client_config",
    // settings.rs, updates.rs, lib.rs
    "app_info",
    "change_settings",
    "claude_seen",
    "update_status",
    "check_for_update",
    "update_later",
    "install_update",
    "launcher_ready",
    // setup
    "setup_info",
    "setup_folder",
    "setup_running",
    "setup_close_app",
    "setup_install",
    "setup_cancel",
    "setup_finish",
    "setup_details",
    "setup_uninstall",
    "setup_apply",
    "setup_license",
    "setup_ready",
    "setup_quit",
];

fn main() {
    let manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("tauri-build failed");
}
