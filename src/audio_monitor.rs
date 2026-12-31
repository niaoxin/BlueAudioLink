use std::sync::Arc;
use windows::core::{implement, Interface, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::{
    PKEY_Device_DeviceDesc, PKEY_Device_FriendlyName,
};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    eConsole, eMultimedia, eRender, EDataFlow, ERole, IAudioSessionControl2,
    IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, IMMNotificationClient,
    IMMNotificationClient_Impl, ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE,
    DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ,
};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

#[derive(Debug, Clone, Default)]
pub struct DefaultOutputInfo {
    pub friendly_name: String,
    pub is_muted: bool,
    pub volume_percent: u32,
    pub is_hands_free: bool,
    pub is_bluetooth_output: bool,
}

#[implement(IMMNotificationClient)]
struct EndpointNotificationClient {
    on_default_render_changed: Arc<dyn Fn() + Send + Sync>,
}

impl IMMNotificationClient_Impl for EndpointNotificationClient_Impl {
    fn OnDeviceStateChanged(&self, _pwstrdeviceid: &PCWSTR, _dwnewstate: DEVICE_STATE) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDeviceAdded(&self, _pwstrdeviceid: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDeviceRemoved(&self, _pwstrdeviceid: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _pwstrdefaultdeviceid: &PCWSTR,
    ) -> windows::core::Result<()> {
        if flow == eRender && (role == eMultimedia || role == eConsole) {
            (self.on_default_render_changed)();
        }
        Ok(())
    }

    fn OnPropertyValueChanged(
        &self,
        _pwstrdeviceid: &PCWSTR,
        _key: &PROPERTYKEY,
    ) -> windows::core::Result<()> {
        Ok(())
    }
}

pub struct AudioEndpointWatcher {
    enumerator: IMMDeviceEnumerator,
    client: IMMNotificationClient,
}

// IMMDeviceEnumerator & IMMNotificationClient live on MTA or free-threaded COM.
unsafe impl Send for AudioEndpointWatcher {}
unsafe impl Sync for AudioEndpointWatcher {}

impl AudioEndpointWatcher {
    pub fn start(on_default_render_changed: Arc<dyn Fn() + Send + Sync>) -> windows::core::Result<Self> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let client: IMMNotificationClient = EndpointNotificationClient {
                on_default_render_changed,
            }
            .into();
            enumerator.RegisterEndpointNotificationCallback(&client)?;
            Ok(Self { enumerator, client })
        }
    }
}

impl Drop for AudioEndpointWatcher {
    fn drop(&mut self) {
        unsafe {
            let _ = self
                .enumerator
                .UnregisterEndpointNotificationCallback(&self.client);
        }
    }
}

fn read_device_friendly_name(device: &IMMDevice) -> String {
    unsafe {
        if let Ok(store) = device.OpenPropertyStore(STGM_READ) {
            if let Ok(val) = store.GetValue(&PKEY_Device_FriendlyName) {
                let s = val.to_string();
                if !s.is_empty() {
                    return s;
                }
            }
            if let Ok(val) = store.GetValue(&PKEY_Device_DeviceDesc) {
                let s = val.to_string();
                if !s.is_empty() {
                    return s;
                }
            }
        }
        "未知音频输出设备".to_string()
    }
}

fn read_device_id(device: &IMMDevice) -> String {
    unsafe {
        device
            .GetId()
            .ok()
            .and_then(|pwstr| {
                let s = pwstr.to_string().ok();
                windows::Win32::System::Com::CoTaskMemFree(Some(pwstr.0 as *const _));
                s
            })
            .unwrap_or_default()
    }
}

pub fn looks_like_hands_free(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("hands-free")
        || lower.contains("ag audio")
        || lower.contains("headset") && lower.contains("free")
        || name.contains("免提")
}

pub fn looks_like_bluetooth_output(name: &str, device_id: &str) -> bool {
    let lower_name = name.to_ascii_lowercase();
    let lower_id = device_id.to_ascii_lowercase();
    lower_id.contains("bthenum")
        || lower_id.contains("bthhfenum")
        || lower_id.contains("{0000110b")
        || lower_name.contains("bluetooth")
        || lower_name.contains("airpods")
        || lower_name.contains("freebuds")
        || lower_name.contains("galaxy buds")
        || lower_name.contains("wf-1000")
        || lower_name.contains("wh-1000")
        || name.contains("蓝牙")
}

/// Queries default multimedia render device info and current audio peak level.
pub fn query_default_output_info() -> Option<DefaultOutputInfo> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .or_else(|_| enumerator.GetDefaultAudioEndpoint(eRender, eConsole))
            .ok()?;

        let friendly_name = read_device_friendly_name(&device);
        let device_id = read_device_id(&device);

        let (is_muted, volume_percent) = match device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
            Ok(vol) => {
                let muted = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                let scalar = vol.GetMasterVolumeLevelScalar().unwrap_or(1.0);
                (muted, (scalar.clamp(0.0, 1.0) * 100.0).round() as u32)
            }
            Err(_) => (false, 100),
        };

        let is_hands_free = looks_like_hands_free(&friendly_name);
        let is_bluetooth_output = looks_like_bluetooth_output(&friendly_name, &device_id);

        Some(DefaultOutputInfo {
            friendly_name,
            is_muted,
            volume_percent,
            is_hands_free,
            is_bluetooth_output,
        })
    }
}

/// Lightweight poll of only the current audio output peak meter (0.0..=1.0).
pub fn query_output_peak() -> f32 {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(enumerator) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else {
            return 0.0;
        };
        let Ok(device) = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .or_else(|_| enumerator.GetDefaultAudioEndpoint(eRender, eConsole))
        else {
            return 0.0;
        };
        device
            .Activate::<IAudioMeterInformation>(CLSCTX_ALL, None)
            .and_then(|m| m.GetPeakValue())
            .unwrap_or(0.0)
            .clamp(0.0, 1.0)
    }
}

/// Ensures the default render endpoint and our own / Bluetooth audio sessions are NOT muted
/// and have audible volume. Returns a list of actions taken.
pub fn ensure_unmuted_and_audible() -> Vec<String> {
    let mut actions = Vec::new();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(enumerator) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else {
            return actions;
        };
        let Ok(device) = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .or_else(|_| enumerator.GetDefaultAudioEndpoint(eRender, eConsole))
        else {
            return actions;
        };

        // 1. Check master endpoint volume & mute
        if let Ok(ep_vol) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
            if ep_vol.GetMute().map(|b| b.as_bool()).unwrap_or(false) {
                if ep_vol.SetMute(false, std::ptr::null()).is_ok() {
                    actions.push("已自动解除系统主输出静音".to_string());
                }
            }
            if let Ok(level) = ep_vol.GetMasterVolumeLevelScalar() {
                if level < 0.03 {
                    if ep_vol.SetMasterVolumeLevelScalar(0.35, std::ptr::null()).is_ok() {
                        actions.push("检测到系统主音量为 0%，已自动恢复至 35%".to_string());
                    }
                }
            }
        }

        // 2. Check audio sessions for our process or Bluetooth Audio Gateway sessions
        let my_pid = std::process::id();
        if let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) {
            if let Ok(list) = mgr.GetSessionEnumerator() {
                let count = list.GetCount().unwrap_or(0);
                for idx in 0..count {
                    let Ok(ctrl) = list.GetSession(idx) else {
                        continue;
                    };
                    let is_relevant = if let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() {
                        let pid = ctrl2.GetProcessId().unwrap_or(0);
                        let id_str = ctrl2
                            .GetSessionIdentifier()
                            .ok()
                            .and_then(|p| {
                                let s = p.to_string().ok();
                                windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
                                s
                            })
                            .unwrap_or_default()
                            .to_ascii_lowercase();
                        pid == my_pid
                            || id_str.contains("blueaudiolink")
                            || id_str.contains("btagservice")
                            || id_str.contains("bluetooth")
                            || id_str.contains("a2dp")
                    } else {
                        false
                    };

                    if is_relevant {
                        if let Ok(simple_vol) = ctrl.cast::<ISimpleAudioVolume>() {
                            if simple_vol.GetMute().map(|b| b.as_bool()).unwrap_or(false) {
                                if simple_vol.SetMute(false, std::ptr::null()).is_ok() {
                                    actions.push("已自动解除蓝牙音频会话静音".to_string());
                                }
                            }
                            if let Ok(v) = simple_vol.GetMasterVolume() {
                                if v < 0.05 {
                                    if simple_vol.SetMasterVolume(1.0, std::ptr::null()).is_ok() {
                                        actions.push("已将蓝牙音频会话音量恢复至 100%".to_string());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    actions
}

/// Lists all active render/capture endpoint friendly names for HFP conflict detection.
pub fn list_active_audio_endpoint_names() -> Vec<String> {
    let mut names = Vec::new();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(enumerator) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else {
            return names;
        };
        if let Ok(coll) = enumerator.EnumAudioEndpoints(windows::Win32::Media::Audio::eAll, DEVICE_STATE_ACTIVE) {
            let count = coll.GetCount().unwrap_or(0);
            for i in 0..count {
                if let Ok(dev) = coll.Item(i) {
                    names.push(read_device_friendly_name(&dev));
                }
            }
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_hands_free_and_bluetooth_endpoints() {
        assert!(looks_like_hands_free("AirPods Pro Hands-Free AG Audio"));
        assert!(looks_like_hands_free("WH-1000XM5 免提"));
        assert!(!looks_like_hands_free("Speakers (Realtek High Definition Audio)"));

        assert!(looks_like_bluetooth_output(
            "Headphones (WH-1000XM5 Stereo)",
            r"{0.0.0.00000000}.{bthenum}"
        ));
        assert!(!looks_like_bluetooth_output(
            "耳机 (HyperX Cloud II Wireless)",
            r"{0.0.0.00000000}.{usb}"
        ));
    }
}
