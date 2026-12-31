use crate::bt_manager::{ConnectionState, SharedState};
use crate::config::is_autostart_enabled;
use crate::icon::create_status_hicon;
use crate::shortcut::{has_desktop_shortcut, has_start_menu_shortcut};
use crate::theme::ThemeId;
use std::mem::size_of;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, SetForegroundWindow,
    TrackPopupMenu, HICON, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON, WM_APP,
};

pub const WM_APP_TRAY: u32 = WM_APP + 201;
const TRAY_UID: u32 = 1;

// Tray menu command IDs
pub const CMD_TRAY_SHOW: usize = 3001;
pub const CMD_TRAY_CONNECT_TOGGLE: usize = 3002;
pub const CMD_TRAY_RESCUE: usize = 3003;
pub const CMD_TRAY_DIAGNOSTICS: usize = 3004;
pub const CMD_TRAY_TOGGLE_AUTORECONNECT: usize = 3005;
pub const CMD_TRAY_TOGGLE_AUTOREBIND: usize = 3006;
pub const CMD_TRAY_TOGGLE_AUTOSTART: usize = 3007;
pub const CMD_TRAY_TOGGLE_STARTMENU: usize = 3008;
pub const CMD_TRAY_TOGGLE_DESKTOP: usize = 3010;
pub const CMD_TRAY_EXIT: usize = 3009;
pub const CMD_TRAY_DEVICE_BASE: usize = 3100;
pub const CMD_TRAY_THEME_BASE: usize = 3200;

pub struct TrayIcon {
    hwnd: HWND,
    current_icon: HICON,
    current_state: ConnectionState,
    added: bool,
}

impl TrayIcon {
    pub fn new(hwnd: HWND) -> Self {
        let icon = create_status_icon(ConnectionState::Disconnected);
        let mut tray = Self {
            hwnd,
            current_icon: icon,
            current_state: ConnectionState::Disconnected,
            added: false,
        };
        tray.add("BlueAudioLink - 待机中");
        tray
    }

    fn add(&mut self, tooltip: &str) {
        unsafe {
            let mut nid = self.build_nid(tooltip);
            nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            if Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
                self.added = true;
            }
        }
    }

    pub fn update(&mut self, state: ConnectionState, tooltip: &str) {
        if !self.added {
            return;
        }
        unsafe {
            if state != self.current_state {
                let new_icon = create_status_icon(state);
                if !self.current_icon.is_invalid() {
                    let _ = DestroyIcon(self.current_icon);
                }
                self.current_icon = new_icon;
                self.current_state = state;
            }
            let mut nid = self.build_nid(tooltip);
            nid.uFlags = NIF_ICON | NIF_TIP;
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    fn build_nid(&self, tooltip: &str) -> NOTIFYICONDATAW {
        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_UID,
            uCallbackMessage: WM_APP_TRAY,
            hIcon: self.current_icon,
            ..Default::default()
        };
        let wide: Vec<u16> = tooltip.encode_utf16().collect();
        let copy_len = wide.len().min(nid.szTip.len() - 1);
        nid.szTip[..copy_len].copy_from_slice(&wide[..copy_len]);
        nid.szTip[copy_len] = 0;
        nid
    }

    pub fn show_context_menu(&self, snap: &SharedState) {
        unsafe {
            let Ok(hmenu) = CreatePopupMenu() else {
                return;
            };

            let status_line = match snap.state {
                ConnectionState::Connected => format!(
                    "● 已连接：{}",
                    snap.active_device_name.as_deref().unwrap_or("手机")
                ),
                ConnectionState::Connecting => "◐ 正在连接蓝牙音频...".into(),
                ConnectionState::Reconnecting => "◐ 后台自动重连中...".into(),
                ConnectionState::Error => "○ 连接失败".into(),
                ConnectionState::Disconnected => "○ 未连接".into(),
            };
            append_str(hmenu, MF_STRING | MF_GRAYED, 0, &status_line);
            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());

            let toggle_text = match snap.state {
                ConnectionState::Connected
                | ConnectionState::Connecting
                | ConnectionState::Reconnecting => "断开蓝牙音频连接",
                _ => "连接选中的手机",
            };
            append_str(hmenu, MF_STRING, CMD_TRAY_CONNECT_TOGGLE, toggle_text);
            append_str(hmenu, MF_STRING, CMD_TRAY_RESCUE, "声音急救（无声修复 / 强制重连）");

            // Device switcher submenu
            if let Ok(sub) = CreatePopupMenu() {
                if snap.devices.is_empty() {
                    append_str(sub, MF_STRING | MF_GRAYED, 0, "（未发现已配对手机）");
                } else {
                    for (idx, dev) in snap.devices.iter().enumerate().take(16) {
                        let is_active = snap.active_device_id.as_deref() == Some(dev.id.as_str());
                        let flags = MF_STRING | if is_active { MF_CHECKED } else { MF_UNCHECKED };
                        append_str(sub, flags, CMD_TRAY_DEVICE_BASE + idx, &dev.name);
                    }
                }
                let title = to_wide("切换接收设备");
                let _ = AppendMenuW(
                    hmenu,
                    MF_POPUP,
                    sub.0 as usize,
                    PCWSTR(title.as_ptr()),
                );
            }

            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());

            let f_reconn = MF_STRING
                | if snap.config.auto_reconnect {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                };
            append_str(hmenu, f_reconn, CMD_TRAY_TOGGLE_AUTORECONNECT, "掉线自动重连");

            let f_rebind = MF_STRING
                | if snap.config.auto_rebind_on_audio_change {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                };
            append_str(
                hmenu,
                f_rebind,
                CMD_TRAY_TOGGLE_AUTOREBIND,
                "切换耳机自动修复无声",
            );

            let f_autostart = MF_STRING
                | if is_autostart_enabled() {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                };
            append_str(hmenu, f_autostart, CMD_TRAY_TOGGLE_AUTOSTART, "开机自动启动");

            let f_startmenu = MF_STRING
                | if has_start_menu_shortcut() {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                };
            append_str(hmenu, f_startmenu, CMD_TRAY_TOGGLE_STARTMENU, "添加到开始菜单");

            let f_desktop = MF_STRING
                | if has_desktop_shortcut() {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                };
            append_str(hmenu, f_desktop, CMD_TRAY_TOGGLE_DESKTOP, "创建桌面快捷方式");

            // Theme switcher submenu
            if let Ok(sub_theme) = CreatePopupMenu() {
                for (idx, theme) in ThemeId::ALL.iter().enumerate() {
                    let flags = MF_STRING
                        | if snap.config.theme == *theme {
                            MF_CHECKED
                        } else {
                            MF_UNCHECKED
                        };
                    append_str(
                        sub_theme,
                        flags,
                        CMD_TRAY_THEME_BASE + idx,
                        theme.display_name(),
                    );
                }
                let title = to_wide("外观配色主题");
                let _ = AppendMenuW(
                    hmenu,
                    MF_POPUP,
                    sub_theme.0 as usize,
                    PCWSTR(title.as_ptr()),
                );
            }

            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
            append_str(hmenu, MF_STRING, CMD_TRAY_DIAGNOSTICS, "运行蓝牙冲突体检");
            append_str(hmenu, MF_STRING, CMD_TRAY_SHOW, "打开主窗口");
            append_str(hmenu, MF_STRING, CMD_TRAY_EXIT, "退出 BlueAudioLink");

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = TrackPopupMenu(
                hmenu,
                TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_LEFTALIGN,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(hmenu);
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            if self.added {
                let nid = self.build_nid("");
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            if !self.current_icon.is_invalid() {
                let _ = DestroyIcon(self.current_icon);
            }
        }
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn append_str(
    hmenu: windows::Win32::UI::WindowsAndMessaging::HMENU,
    flags: windows::Win32::UI::WindowsAndMessaging::MENU_ITEM_FLAGS,
    id: usize,
    text: &str,
) {
    let w = to_wide(text);
    let _ = AppendMenuW(hmenu, flags, id, PCWSTR(w.as_ptr()));
}

/// Generates a crisp, 4x supersampled Fluent gradient icon for the system tray & window.
pub fn create_status_icon(state: ConnectionState) -> HICON {
    create_status_hicon(state, 32)
}
