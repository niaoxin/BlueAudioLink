use crate::theme::{BackdropMode, ThemeId};
use std::fs;
use std::path::PathBuf;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
};

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const APP_VALUE_NAME: &str = "BlueAudioLink";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppConfig {
    pub default_device_id: Option<String>,
    pub default_device_name: Option<String>,
    pub auto_connect_on_start: bool,
    pub auto_reconnect: bool,
    pub auto_rebind_on_audio_change: bool,
    pub auto_unmute: bool,
    pub minimize_to_tray_on_close: bool,
    pub start_minimized: bool,
    pub theme: ThemeId,
    pub backdrop: BackdropMode,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            default_device_id: None,
            default_device_name: None,
            auto_connect_on_start: true,
            auto_reconnect: true,
            auto_rebind_on_audio_change: true,
            auto_unmute: true,
            minimize_to_tray_on_close: true,
            start_minimized: false,
            theme: ThemeId::AuroraDark,
            backdrop: BackdropMode::Acrylic,
        }
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        // Portable mode: if a config.ini sits right next to the exe (or portable.flag exists), store alongside exe!
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let local_cfg = dir.join("config.ini");
                if local_cfg.exists() || dir.join("portable.flag").exists() {
                    return local_cfg;
                }
            }
        }
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("BlueAudioLink").join("config.ini")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        match fs::read_to_string(&path) {
            Ok(content) => Self::parse(&content),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {e}"))?;
        }
        fs::write(&path, self.serialize()).map_err(|e| format!("写入配置失败: {e}"))
    }

    pub fn serialize(&self) -> String {
        let mut out = String::with_capacity(256);
        out.push_str("# BlueAudioLink Configuration\n");
        if let Some(id) = &self.default_device_id {
            out.push_str(&format!("default_device_id={}\n", escape_val(id)));
        }
        if let Some(name) = &self.default_device_name {
            out.push_str(&format!("default_device_name={}\n", escape_val(name)));
        }
        out.push_str(&format!("auto_connect_on_start={}\n", self.auto_connect_on_start));
        out.push_str(&format!("auto_reconnect={}\n", self.auto_reconnect));
        out.push_str(&format!(
            "auto_rebind_on_audio_change={}\n",
            self.auto_rebind_on_audio_change
        ));
        out.push_str(&format!("auto_unmute={}\n", self.auto_unmute));
        out.push_str(&format!(
            "minimize_to_tray_on_close={}\n",
            self.minimize_to_tray_on_close
        ));
        out.push_str(&format!("start_minimized={}\n", self.start_minimized));
        out.push_str(&format!("theme={}\n", self.theme.key()));
        out.push_str(&format!("backdrop={}\n", self.backdrop.key()));
        out
    }

    pub fn parse(content: &str) -> Self {
        let mut cfg = Self::default();
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some((key, raw_val)) = trimmed.split_once('=') {
                let key = key.trim();
                let val = unescape_val(raw_val.trim());
                match key {
                    "default_device_id" => {
                        if !val.is_empty() {
                            cfg.default_device_id = Some(val);
                        }
                    }
                    "default_device_name" => {
                        if !val.is_empty() {
                            cfg.default_device_name = Some(val);
                        }
                    }
                    "auto_connect_on_start" => cfg.auto_connect_on_start = parse_bool(&val, true),
                    "auto_reconnect" => cfg.auto_reconnect = parse_bool(&val, true),
                    "auto_rebind_on_audio_change" => {
                        cfg.auto_rebind_on_audio_change = parse_bool(&val, true)
                    }
                    "auto_unmute" => cfg.auto_unmute = parse_bool(&val, true),
                    "minimize_to_tray_on_close" => {
                        cfg.minimize_to_tray_on_close = parse_bool(&val, true)
                    }
                    "start_minimized" => cfg.start_minimized = parse_bool(&val, false),
                    "theme" => cfg.theme = ThemeId::from_key(&val),
                    "backdrop" => cfg.backdrop = BackdropMode::from_key(&val),
                    _ => {}
                }
            }
        }
        cfg
    }
}

fn parse_bool(s: &str, default: bool) -> bool {
    match s.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => true,
        "false" | "0" | "no" | "off" => false,
        _ => default,
    }
}

fn escape_val(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "")
}

fn unescape_val(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn is_autostart_enabled() -> bool {
    unsafe {
        let subkey = to_wide(RUN_KEY);
        let value_name = to_wide(APP_VALUE_NAME);
        let mut hkey = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_READ,
            None,
            &mut hkey,
            None,
        )
        .is_err()
        {
            return false;
        }
        let mut size: u32 = 0;
        let exists = RegQueryValueExW(
            hkey,
            PCWSTR(value_name.as_ptr()),
            None,
            None,
            None,
            Some(&mut size),
        )
        .is_ok()
            && size > 2;
        let _ = RegCloseKey(hkey);
        exists
    }
}

pub fn set_autostart_enabled(enable: bool) -> Result<(), String> {
    unsafe {
        let subkey = to_wide(RUN_KEY);
        let value_name = to_wide(APP_VALUE_NAME);
        let mut hkey = HKEY::default();
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .ok()
        .map_err(|e| format!("打开注册表失败: {e}"))?;

        let result = if enable {
            let exe = std::env::current_exe()
                .map_err(|e| format!("获取程序路径失败: {e}"))?;
            let cmd = format!("\"{}\" --minimized", exe.display());
            let wide = to_wide(&cmd);
            let bytes = std::slice::from_raw_parts(
                wide.as_ptr() as *const u8,
                wide.len() * std::mem::size_of::<u16>(),
            );
            RegSetValueExW(
                hkey,
                PCWSTR(value_name.as_ptr()),
                0,
                REG_SZ,
                Some(bytes),
            )
            .ok()
            .map_err(|e| format!("写入开机自启失败: {e}"))
        } else {
            // Ignore ERROR_FILE_NOT_FOUND when deleting
            let _ = RegDeleteValueW(hkey, PCWSTR(value_name.as_ptr()));
            Ok(())
        };

        let _ = RegCloseKey(hkey);
        let _ = PWSTR::null();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_preserves_device_id_and_flags() {
        let orig = AppConfig {
            default_device_id: Some(r"\\?\BTHENUM#{0000110a-0000-1000-8000-00805f9b34fb}\test".into()),
            default_device_name: Some("iPhone 15 Pro".into()),
            auto_connect_on_start: false,
            auto_reconnect: true,
            auto_rebind_on_audio_change: false,
            auto_unmute: true,
            minimize_to_tray_on_close: true,
            start_minimized: true,
            theme: ThemeId::SakuraMist,
            backdrop: BackdropMode::Mica,
        };
        let text = orig.serialize();
        let parsed = AppConfig::parse(&text);
        assert_eq!(orig, parsed);
    }
}
