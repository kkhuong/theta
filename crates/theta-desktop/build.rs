fn main() {
    // The bridge's commands (src/bridge.rs, COMMANDS): the build makes an `allow-<command>`
    // permission for each, and the window gets exactly these at run time (bridge::capability).
    let manifest = tauri_build::AppManifest::new().commands(&[
        "desktop_ready",
        "desktop_open_panel",
        "desktop_save_panel",
        "desktop_autosave_path",
        "desktop_set_edited",
        "desktop_note_recent",
        "desktop_recent",
        "desktop_forget_recent",
        "desktop_menu_state",
        "desktop_show_sims_folder",
        "desktop_choose_sims_folder",
        "desktop_choose_reference_folder",
        "desktop_keep_reference_folders",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("tauri build step");
}
