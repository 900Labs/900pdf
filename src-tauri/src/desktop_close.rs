use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{App, AppHandle, Emitter, Listener, Manager};

#[derive(Default)]
pub(crate) struct DesktopCloseGuard(AtomicBool);

pub(crate) fn guard_ready(handle: &AppHandle) -> bool {
    handle
        .try_state::<DesktopCloseGuard>()
        .is_some_and(|guard| guard.0.load(Ordering::Acquire))
}

pub(crate) fn reset_guard(handle: &AppHandle) {
    #[cfg(target_os = "macos")]
    tao::platform::macos::reply_to_termination(false);
    handle
        .state::<DesktopCloseGuard>()
        .0
        .store(false, Ordering::Release);
}

pub(crate) fn install(app: &App) {
    let handle = app.handle().clone();
    app.listen("desktop-close-guard-ready", move |_| {
        handle
            .state::<DesktopCloseGuard>()
            .0
            .store(true, Ordering::Release);
    });
    let handle = app.handle().clone();
    app.listen("desktop-close-confirmed", move |_| {
        #[cfg(target_os = "macos")]
        if tao::platform::macos::reply_to_termination(true) {
            return;
        }
        handle.exit(0);
    });
    #[cfg(target_os = "macos")]
    app.listen("desktop-close-cancelled", |_| {
        tao::platform::macos::reply_to_termination(false);
    });
}

pub(crate) fn request_close(handle: &AppHandle) -> bool {
    if !guard_ready(handle) {
        return false;
    }
    let Some(window) = handle.get_webview_window("main") else {
        return false;
    };
    #[cfg(target_os = "macos")]
    if let Err(error) = handle.show() {
        log::warn!("Failed to show 900PDF for close confirmation: {error}");
    }
    if let Err(error) = window
        .unminimize()
        .and_then(|_| window.show())
        .and_then(|_| window.set_focus())
    {
        log::warn!("Failed to reveal the window for close confirmation: {error}");
    }
    if let Err(error) = window.emit_to("main", "desktop-close-requested", ()) {
        log::error!("Failed to request desktop close confirmation: {error}");
        #[cfg(target_os = "macos")]
        tao::platform::macos::reply_to_termination(false);
    }
    true
}

#[cfg(target_os = "macos")]
pub(crate) fn menu(handle: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{Menu, MenuItem, WINDOW_SUBMENU_ID};

    let menu = Menu::default(handle)?;
    let items = menu.items()?;
    // Reserve Command+W for the current PDF tab. The window controls and
    // Window > Close Window still run the app-wide guard.
    let file = items
        .get(1)
        .and_then(|item| item.as_submenu())
        .ok_or_else(|| std::io::Error::other("Missing the default macOS File menu"))?;
    file.remove_at(0)?;
    file.prepend(&MenuItem::with_id(
        handle,
        "900pdf-close-tab",
        "Close Tab",
        true,
        Some("Command+W"),
    )?)?;

    let window_item = menu
        .get(WINDOW_SUBMENU_ID)
        .ok_or_else(|| std::io::Error::other("Missing the default macOS Window menu"))?;
    let window = window_item
        .as_submenu()
        .ok_or_else(|| std::io::Error::other("Invalid default macOS Window menu"))?;
    let close_index = window
        .items()?
        .len()
        .checked_sub(1)
        .ok_or_else(|| std::io::Error::other("Missing the default macOS Close Window item"))?;
    window.remove_at(close_index)?;
    window.append(&MenuItem::with_id(
        handle,
        "900pdf-close-window",
        "Close Window",
        true,
        None::<&str>,
    )?)?;

    Ok(menu)
}

#[cfg(target_os = "macos")]
pub(crate) fn handle_menu(handle: &AppHandle, event: tauri::menu::MenuEvent) {
    match event.id().as_ref() {
        "900pdf-close-window" => {
            if !request_close(handle) {
                handle.exit(0);
            }
        }
        "900pdf-close-tab" => {
            if !guard_ready(handle) {
                handle.exit(0);
            } else if let Err(error) = handle.emit_to("main", "desktop-close-tab-requested", ()) {
                log::error!("Failed to request desktop tab close: {error}");
            }
        }
        _ => {}
    }
}
