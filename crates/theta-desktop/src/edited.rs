//! The unsaved-changes mark of the platform. macOS: the dot in the window's close button
//! (`NSWindow.documentEdited`), while the title stays "theta". Windows and Linux have no such
//! convention for a window whose title does not name a file: nothing is shown there (the close
//! prompt still asks before unsaved results are lost).

use tauri::WebviewWindow;

#[cfg(target_os = "macos")]
pub fn set(window: &WebviewWindow, edited: bool) {
    use objc2::rc::Retained;
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    // The window is found among the application's windows by its address (compared, never
    // dereferenced), so this takes no unsafe code.
    let Ok(target) = window.ns_window() else {
        return;
    };
    let target = target as usize;
    let _ = window.run_on_main_thread(move || {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let app = NSApplication::sharedApplication(mtm);
        for w in app.windows().iter() {
            if Retained::as_ptr(&w) as usize == target {
                w.setDocumentEdited(edited);
            }
        }
    });
}

#[cfg(not(target_os = "macos"))]
pub fn set(_window: &WebviewWindow, _edited: bool) {}
