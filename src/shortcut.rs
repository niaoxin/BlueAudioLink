use std::path::PathBuf;
use windows::core::{Interface, PCWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

const LINK_FILENAME: &str = "BlueAudioLink.lnk";

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn start_menu_shortcut_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join(LINK_FILENAME),
    )
}

pub fn desktop_shortcut_path() -> Option<PathBuf> {
    let profile = std::env::var_os("USERPROFILE")?;
    Some(PathBuf::from(profile).join("Desktop").join(LINK_FILENAME))
}

pub fn has_start_menu_shortcut() -> bool {
    start_menu_shortcut_path()
        .map(|p| p.exists())
        .unwrap_or(false)
}

pub fn has_desktop_shortcut() -> bool {
    desktop_shortcut_path()
        .map(|p| p.exists())
        .unwrap_or(false)
}

fn create_shortcut_at(lnk_path: &PathBuf) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法获取当前程序路径: {e}"))?;
    let work_dir = exe
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));

    if let Some(parent) = lnk_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建快捷方式目录失败: {e}"))?;
    }

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("创建 ShellLink 失败: {e}"))?;

        let exe_w = to_wide(&exe.to_string_lossy());
        let dir_w = to_wide(&work_dir.to_string_lossy());
        let desc_w = to_wide("BlueAudioLink 蓝牙音频接收器（防断流/防无声优化版）");

        link.SetPath(PCWSTR(exe_w.as_ptr()))
            .map_err(|e| format!("设置快捷方式路径失败: {e}"))?;
        link.SetWorkingDirectory(PCWSTR(dir_w.as_ptr()))
            .map_err(|e| format!("设置工作目录失败: {e}"))?;
        link.SetDescription(PCWSTR(desc_w.as_ptr()))
            .map_err(|e| format!("设置描述失败: {e}"))?;
        link.SetIconLocation(PCWSTR(exe_w.as_ptr()), 0)
            .map_err(|e| format!("设置图标失败: {e}"))?;

        let persist: IPersistFile = link
            .cast()
            .map_err(|e| format!("获取 IPersistFile 失败: {e}"))?;
        let lnk_w = to_wide(&lnk_path.to_string_lossy());
        persist
            .Save(PCWSTR(lnk_w.as_ptr()), true)
            .map_err(|e| format!("保存快捷方式失败: {e}"))?;
    }
    Ok(())
}

pub fn set_start_menu_shortcut(enable: bool) -> Result<(), String> {
    let path = start_menu_shortcut_path().ok_or_else(|| "无法定位开始菜单目录".to_string())?;
    if enable {
        create_shortcut_at(&path)
    } else {
        if path.exists() {
            std::fs::remove_file(&path).map_err(|e| format!("删除开始菜单快捷方式失败: {e}"))?;
        }
        Ok(())
    }
}

pub fn set_desktop_shortcut(enable: bool) -> Result<(), String> {
    let path = desktop_shortcut_path().ok_or_else(|| "无法定位桌面目录".to_string())?;
    if enable {
        create_shortcut_at(&path)
    } else {
        if path.exists() {
            std::fs::remove_file(&path).map_err(|e| format!("删除桌面快捷方式失败: {e}"))?;
        }
        Ok(())
    }
}

/// Keeps existing Start Menu / Desktop shortcuts synced if the user moved the portable folder!
pub fn sync_existing_shortcuts_if_moved() {
    if let Some(p) = start_menu_shortcut_path() {
        if p.exists() {
            let _ = create_shortcut_at(&p);
        }
    }
    if let Some(p) = desktop_shortcut_path() {
        if p.exists() {
            let _ = create_shortcut_at(&p);
        }
    }
}
