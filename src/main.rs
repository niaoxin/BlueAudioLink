#![windows_subsystem = "windows"]

mod audio_monitor;
mod bt_manager;
mod config;
mod diagnostics;
mod icon;
mod shortcut;
mod theme;
mod tray;
mod ui;

use bt_manager::BtController;
use config::AppConfig;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
};

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn main() {
    // CLI shortcut management for portable package scripts
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a.eq_ignore_ascii_case("--install-shortcuts")) {
        let _ = shortcut::set_start_menu_shortcut(true);
        let _ = shortcut::set_desktop_shortcut(true);
        return;
    }
    if args.iter().any(|a| a.eq_ignore_ascii_case("--remove-shortcuts")) {
        let _ = shortcut::set_start_menu_shortcut(false);
        let _ = shortcut::set_desktop_shortcut(false);
        let _ = config::set_autostart_enabled(false);
        return;
    }

    // Enable crisp Per-Monitor V2 DPI scaling on Windows 10/11
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // Single-instance guard: avoid conflicting duplicate Bluetooth A2DP sink handles
    let mutex_name = to_wide("Local\\BlueAudioLink_SingleInstance_Mutex_v1");
    let _mutex_handle = unsafe {
        let h = CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())).ok();
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let cls = to_wide(ui::MAIN_WINDOW_CLASS);
            if let Ok(existing) = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()) {
                let _ = ShowWindow(existing, SW_SHOW);
                let _ = ShowWindow(existing, SW_RESTORE);
                let _ = SetForegroundWindow(existing);
            }
            return;
        }
        h
    };

    // Keep shortcuts & autostart synced if the user moved the portable exe/folder
    shortcut::sync_existing_shortcuts_if_moved();
    if config::is_autostart_enabled() {
        let _ = config::set_autostart_enabled(true);
    }

    let cfg = AppConfig::load();
    let cli_minimized = std::env::args().any(|a| a.eq_ignore_ascii_case("--minimized"));
    let start_minimized = cli_minimized || cfg.start_minimized;

    let controller = BtController::start(cfg);
    let _ = ui::run_app(controller, start_minimized);
}
