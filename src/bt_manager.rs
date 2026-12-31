use crate::audio_monitor::{ensure_unmuted_and_audible, AudioEndpointWatcher};
use crate::config::AppConfig;
use crate::diagnostics::{run_diagnostics, DiagnosticReport};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{HSTRING, Interface};
use windows::Devices::Enumeration::{
    DeviceInformation, DeviceInformationUpdate, DeviceWatcher,
};
use windows::Foundation::{
    AsyncActionCompletedHandler, AsyncOperationCompletedHandler, AsyncStatus,
    EventRegistrationToken, IAsyncAction, IAsyncOperation, IClosable, TypedEventHandler,
};
use windows::Media::Audio::{
    AudioPlaybackConnection, AudioPlaybackConnectionOpenResult,
    AudioPlaybackConnectionOpenResultStatus, AudioPlaybackConnectionState,
};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_STATE_UPDATE: u32 = WM_APP + 101;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BluetoothDeviceItem {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionState {
    Disconnected,
    Connecting,
    Connected,
    Reconnecting,
    Error,
}

impl ConnectionState {
    pub fn label_zh(&self) -> &'static str {
        match self {
            ConnectionState::Disconnected => "未连接",
            ConnectionState::Connecting => "正在连接...",
            ConnectionState::Connected => "已连接（接收音频中）",
            ConnectionState::Reconnecting => "自动重连中...",
            ConnectionState::Error => "连接失败",
        }
    }
}

#[derive(Debug, Clone)]
pub struct SharedState {
    pub devices: Vec<BluetoothDeviceItem>,
    pub selected_device_id: Option<String>,
    pub active_device_id: Option<String>,
    pub active_device_name: Option<String>,
    pub state: ConnectionState,
    pub status_detail: String,
    pub diagnostics: DiagnosticReport,
    pub logs: VecDeque<String>,
    pub config: AppConfig,
}

pub enum BtCommand {
    RefreshDevices,
    Connect { device_id: String, device_name: String },
    Disconnect,
    ForceRescue,
    RunDiagnostics,
    UpdateConfig(AppConfig),
    InternalAudioOutputChanged,
    InternalConnectionDropped { generation: u64 },
    InternalDeviceCatalogChanged,
    Shutdown,
}

pub struct BtController {
    tx: mpsc::Sender<BtCommand>,
    pub shared: Arc<Mutex<SharedState>>,
    notify_hwnd: Arc<AtomicIsize>,
    cancel_flag: Arc<AtomicBool>,
}

impl BtController {
    pub fn start(initial_config: AppConfig) -> Self {
        let (tx, rx) = mpsc::channel::<BtCommand>();
        let notify_hwnd = Arc::new(AtomicIsize::new(0));
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let diag = run_diagnostics(initial_config.default_device_name.as_deref());

        let shared = Arc::new(Mutex::new(SharedState {
            devices: Vec::new(),
            selected_device_id: initial_config.default_device_id.clone(),
            active_device_id: None,
            active_device_name: initial_config.default_device_name.clone(),
            state: ConnectionState::Disconnected,
            status_detail: "待机中，请选择手机点击连接".to_string(),
            diagnostics: diag,
            logs: VecDeque::with_capacity(80),
            config: initial_config,
        }));

        let worker_tx = tx.clone();
        let worker_shared = Arc::clone(&shared);
        let worker_hwnd = Arc::clone(&notify_hwnd);
        let worker_cancel = Arc::clone(&cancel_flag);

        thread::Builder::new()
            .name("bt-a2dp-worker".into())
            .spawn(move || {
                run_worker_loop(rx, worker_tx, worker_shared, worker_hwnd, worker_cancel);
            })
            .expect("failed to spawn bluetooth worker thread");

        Self {
            tx,
            shared,
            notify_hwnd,
            cancel_flag,
        }
    }

    pub fn set_notify_hwnd(&self, hwnd: HWND) {
        self.notify_hwnd.store(hwnd.0 as isize, Ordering::Release);
    }

    pub fn send(&self, cmd: BtCommand) {
        match &cmd {
            BtCommand::Disconnect | BtCommand::Connect { .. } | BtCommand::Shutdown => {
                self.cancel_flag.store(true, Ordering::SeqCst);
            }
            _ => {}
        }
        let _ = self.tx.send(cmd);
    }

    pub fn snapshot(&self) -> SharedState {
        self.shared.lock().unwrap().clone()
    }
}

struct ActiveConnection {
    device_id: String,
    device_name: String,
    generation: u64,
    conn: AudioPlaybackConnection,
    state_token: EventRegistrationToken,
}

impl ActiveConnection {
    fn close_cleanly(self) {
        let _ = self.conn.RemoveStateChanged(self.state_token);
        if let Ok(closable) = self.conn.cast::<IClosable>() {
            let _ = closable.Close();
        }
        drop(self.conn);
    }
}

fn post_ui_update(notify_hwnd: &AtomicIsize) {
    let raw = notify_hwnd.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(raw as *mut core::ffi::c_void),
                WM_APP_STATE_UPDATE,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

fn push_log(shared: &Arc<Mutex<SharedState>>, notify_hwnd: &AtomicIsize, msg: impl Into<String>) {
    let now = local_hms();
    let line = format!("[{now}] {}", msg.into());
    {
        let mut guard = shared.lock().unwrap();
        if guard.logs.len() >= 120 {
            guard.logs.pop_front();
        }
        guard.logs.push_back(line);
    }
    post_ui_update(notify_hwnd);
}

fn local_hms() -> String {
    unsafe {
        let st = windows::Win32::System::SystemInformation::GetLocalTime();
        format!("{:02}:{:02}:{:02}", st.wHour, st.wMinute, st.wSecond)
    }
}

fn await_action(action: &IAsyncAction, timeout: Duration) -> Result<(), String> {
    let (tx, rx) = mpsc::channel::<AsyncStatus>();
    let handler = AsyncActionCompletedHandler::new(move |_info, status| {
        let _ = tx.send(status);
        Ok(())
    });
    action
        .SetCompleted(&handler)
        .map_err(|e| format!("注册异步回调失败: {e}"))?;

    match rx.recv_timeout(timeout) {
        Ok(AsyncStatus::Completed) => action
            .GetResults()
            .map_err(|e| format!("操作失败: {e}")),
        Ok(AsyncStatus::Canceled) => Err("操作被取消".into()),
        Ok(AsyncStatus::Error) => {
            let err = action.ErrorCode().map(|c| format!("0x{:08X}", c.0 as u32)).unwrap_or_default();
            Err(format!("系统返回错误 ({err})"))
        }
        Ok(_) => Err("未知异步状态".into()),
        Err(_) => {
            let _ = action.Cancel();
            Err("操作超时（Windows 蓝牙音频服务无响应）".into())
        }
    }
}

fn await_open_result(
    op: &IAsyncOperation<AudioPlaybackConnectionOpenResult>,
    timeout: Duration,
) -> Result<AudioPlaybackConnectionOpenResult, String> {
    let (tx, rx) = mpsc::channel::<AsyncStatus>();
    let handler = AsyncOperationCompletedHandler::new(move |_info, status| {
        let _ = tx.send(status);
        Ok(())
    });
    op.SetCompleted(&handler)
        .map_err(|e| format!("注册打开回调失败: {e}"))?;

    match rx.recv_timeout(timeout) {
        Ok(AsyncStatus::Completed) => op.GetResults().map_err(|e| format!("获取连接结果失败: {e}")),
        Ok(AsyncStatus::Canceled) => Err("连接已取消".into()),
        Ok(AsyncStatus::Error) => {
            let err = op.ErrorCode().map(|c| format!("0x{:08X}", c.0 as u32)).unwrap_or_default();
            Err(format!("打开通道异常 ({err})"))
        }
        Ok(_) => Err("未知打开状态".into()),
        Err(_) => {
            let _ = op.Cancel();
            Err("连接握手超时（超过 10 秒）".into())
        }
    }
}

fn enumerate_a2dp_devices() -> Result<Vec<BluetoothDeviceItem>, String> {
    let selector = AudioPlaybackConnection::GetDeviceSelector()
        .map_err(|e| format!("获取蓝牙音频选择器失败: {e}"))?;
    let op = DeviceInformation::FindAllAsyncAqsFilter(&selector)
        .map_err(|e| format!("枚举蓝牙设备失败: {e}"))?;

    let (tx, rx) = mpsc::channel::<AsyncStatus>();
    let handler = AsyncOperationCompletedHandler::new(move |_info, status| {
        let _ = tx.send(status);
        Ok(())
    });
    op.SetCompleted(&handler)
        .map_err(|e| format!("枚举回调注册失败: {e}"))?;

    match rx.recv_timeout(Duration::from_secs(8)) {
        Ok(AsyncStatus::Completed) => {
            let collection = op.GetResults().map_err(|e| format!("读取设备列表失败: {e}"))?;
            let count = collection.Size().unwrap_or(0);
            let mut items = Vec::with_capacity(count as usize);
            for i in 0..count {
                if let Ok(info) = collection.GetAt(i) {
                    let id = info.Id().map(|s| s.to_string()).unwrap_or_default();
                    let name = info.Name().map(|s| s.to_string()).unwrap_or_else(|_| "未知设备".into());
                    if !id.is_empty() {
                        items.push(BluetoothDeviceItem { id, name });
                    }
                }
            }
            items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
            Ok(items)
        }
        _ => {
            let _ = op.Cancel();
            Err("扫描蓝牙设备超时".into())
        }
    }
}

fn start_device_watcher(worker_tx: mpsc::Sender<BtCommand>) -> Option<DeviceWatcher> {
    let selector = AudioPlaybackConnection::GetDeviceSelector().ok()?;
    let watcher = DeviceInformation::CreateWatcherAqsFilter(&selector).ok()?;

    let tx_add = worker_tx.clone();
    let _ = watcher.Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(
        move |_, _| {
            let _ = tx_add.send(BtCommand::InternalDeviceCatalogChanged);
            Ok(())
        },
    ));

    let tx_rem = worker_tx.clone();
    let _ = watcher.Removed(&TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(
        move |_, _| {
            let _ = tx_rem.send(BtCommand::InternalDeviceCatalogChanged);
            Ok(())
        },
    ));

    let tx_upd = worker_tx;
    let _ = watcher.Updated(&TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(
        move |_, _| {
            let _ = tx_upd.send(BtCommand::InternalDeviceCatalogChanged);
            Ok(())
        },
    ));

    let _ = watcher.Start();
    Some(watcher)
}

fn run_worker_loop(
    rx: mpsc::Receiver<BtCommand>,
    worker_tx: mpsc::Sender<BtCommand>,
    shared: Arc<Mutex<SharedState>>,
    notify_hwnd: Arc<AtomicIsize>,
    cancel_flag: Arc<AtomicBool>,
) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    let generation_counter = Arc::new(AtomicU64::new(1));
    let mut active_conn: Option<ActiveConnection> = None;

    // Auto-reconnect watchdog state
    let mut reconnect_target: Option<(String, String)> = None;
    let mut reconnect_attempt: u32 = 0;
    let mut next_reconnect_at: Option<Instant> = None;

    // Debounce timers
    let mut pending_audio_rebind_at: Option<Instant> = None;
    let mut pending_catalog_refresh_at: Option<Instant> = None;

    // Start Core Audio default output watcher (solves "switched headphones -> no sound"!)
    let tx_audio = worker_tx.clone();
    let _audio_watcher = AudioEndpointWatcher::start(Arc::new(move || {
        let _ = tx_audio.send(BtCommand::InternalAudioOutputChanged);
    }))
    .ok();

    // Start WinRT Bluetooth A2DP DeviceWatcher
    let _dev_watcher = start_device_watcher(worker_tx.clone());

    push_log(&shared, &notify_hwnd, "BlueAudioLink 引擎已就绪（原生 Win32 常驻模式）");

    // Initial device enumeration
    let initial_devices = refresh_devices_into_state(&shared, &notify_hwnd);

    // Optional auto-connect on startup
    let startup_target = {
        let guard = shared.lock().unwrap();
        if guard.config.auto_connect_on_start {
            guard.config.default_device_id.as_ref().and_then(|saved_id| {
                initial_devices
                    .iter()
                    .find(|d| &d.id == saved_id)
                    .map(|d| (d.id.clone(), d.name.clone()))
            })
        } else {
            None
        }
    };
    if let Some((id, name)) = startup_target {
        push_log(&shared, &notify_hwnd, format!("启动自动连接默认设备：{name}"));
        let _ = worker_tx.send(BtCommand::Connect {
            device_id: id,
            device_name: name,
        });
    }

    loop {
        // Compute earliest scheduled deadline so we sleep with 0% CPU until needed!
        let next_deadline = [
            pending_audio_rebind_at,
            pending_catalog_refresh_at,
            next_reconnect_at,
        ]
        .into_iter()
        .flatten()
        .min();

        let cmd = match next_deadline {
            Some(deadline) => {
                let now = Instant::now();
                if deadline <= now {
                    rx.try_recv().ok()
                } else {
                    match rx.recv_timeout(deadline - now) {
                        Ok(c) => Some(c),
                        Err(mpsc::RecvTimeoutError::Timeout) => None,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            }
            None => match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => break,
            },
        };

        // Handle received command
        if let Some(cmd) = cmd {
            match cmd {
                BtCommand::Shutdown => {
                    if let Some(conn) = active_conn.take() {
                        conn.close_cleanly();
                    }
                    break;
                }

                BtCommand::RefreshDevices => {
                    refresh_devices_into_state(&shared, &notify_hwnd);
                }

                BtCommand::UpdateConfig(new_cfg) => {
                    let auto_reconnect_now = new_cfg.auto_reconnect;
                    {
                        let mut guard = shared.lock().unwrap();
                        guard.config = new_cfg;
                    }
                    if !auto_reconnect_now {
                        reconnect_target = None;
                        next_reconnect_at = None;
                    }
                    post_ui_update(&notify_hwnd);
                }

                BtCommand::RunDiagnostics => {
                    let phone_name = shared.lock().unwrap().active_device_name.clone();
                    let report = run_diagnostics(phone_name.as_deref());
                    let summary = report.summary_line();
                    {
                        let mut guard = shared.lock().unwrap();
                        guard.diagnostics = report;
                    }
                    push_log(&shared, &notify_hwnd, format!("蓝牙体检完成：{summary}"));
                }

                BtCommand::Disconnect => {
                    cancel_flag.store(false, Ordering::SeqCst);
                    reconnect_target = None;
                    next_reconnect_at = None;
                    pending_audio_rebind_at = None;

                    if let Some(conn) = active_conn.take() {
                        let name = conn.device_name.clone();
                        conn.close_cleanly();
                        set_state(
                            &shared,
                            &notify_hwnd,
                            ConnectionState::Disconnected,
                            None,
                            format!("已手动断开：{name}"),
                        );
                        push_log(&shared, &notify_hwnd, format!("已断开连接：{name}"));
                    } else {
                        set_state(
                            &shared,
                            &notify_hwnd,
                            ConnectionState::Disconnected,
                            None,
                            "已断开连接".to_string(),
                        );
                    }
                }

                BtCommand::Connect {
                    device_id,
                    device_name,
                } => {
                    cancel_flag.store(false, Ordering::SeqCst);
                    reconnect_target = None;
                    next_reconnect_at = None;
                    pending_audio_rebind_at = None;

                    if let Some(old) = active_conn.take() {
                        old.close_cleanly();
                        thread::sleep(Duration::from_millis(220));
                    }

                    // Persist as selected & default device
                    {
                        let mut guard = shared.lock().unwrap();
                        guard.selected_device_id = Some(device_id.clone());
                        guard.active_device_name = Some(device_name.clone());
                        guard.config.default_device_id = Some(device_id.clone());
                        guard.config.default_device_name = Some(device_name.clone());
                        let _ = guard.config.save();
                    }

                    match connect_with_smart_retry(
                        &device_id,
                        &device_name,
                        3,
                        &generation_counter,
                        &worker_tx,
                        &shared,
                        &notify_hwnd,
                        &cancel_flag,
                    ) {
                        Ok(conn) => {
                            active_conn = Some(conn);
                            reconnect_attempt = 0;
                            // Refresh diagnostics for newly connected phone
                            let report = run_diagnostics(Some(&device_name));
                            {
                                let mut guard = shared.lock().unwrap();
                                guard.diagnostics = report;
                            }
                            post_ui_update(&notify_hwnd);
                        }
                        Err(err) => {
                            let auto_reconnect = shared.lock().unwrap().config.auto_reconnect;
                            if auto_reconnect && !cancel_flag.load(Ordering::SeqCst) {
                                reconnect_target = Some((device_id, device_name.clone()));
                                reconnect_attempt = 1;
                                next_reconnect_at = Some(Instant::now() + Duration::from_secs(6));
                                set_state(
                                    &shared,
                                    &notify_hwnd,
                                    ConnectionState::Reconnecting,
                                    None,
                                    format!("暂未连上 {device_name}（{err}），6 秒后后台继续重试"),
                                );
                            } else {
                                set_state(
                                    &shared,
                                    &notify_hwnd,
                                    ConnectionState::Error,
                                    None,
                                    format!("连接失败：{err}"),
                                );
                            }
                        }
                    }
                }

                BtCommand::ForceRescue => {
                    cancel_flag.store(false, Ordering::SeqCst);
                    pending_audio_rebind_at = None;
                    push_log(&shared, &notify_hwnd, "启动【声音急救】：解除静音并彻底重建蓝牙音频句柄...");

                    for fix in ensure_unmuted_and_audible() {
                        push_log(&shared, &notify_hwnd, format!("声音急救：{fix}"));
                    }

                    let target = if let Some(old) = active_conn.take() {
                        let t = (old.device_id.clone(), old.device_name.clone());
                        old.close_cleanly();
                        Some(t)
                    } else if let Some(t) = reconnect_target.clone() {
                        Some(t)
                    } else {
                        let guard = shared.lock().unwrap();
                        guard.selected_device_id.as_ref().and_then(|id| {
                            guard
                                .devices
                                .iter()
                                .find(|d| &d.id == id)
                                .map(|d| (d.id.clone(), d.name.clone()))
                        })
                    };

                    // Longer settle pause to let Windows BTAGService flush dead audio pipeline
                    thread::sleep(Duration::from_millis(650));

                    if let Some((device_id, device_name)) = target {
                        match connect_with_smart_retry(
                            &device_id,
                            &device_name,
                            3,
                            &generation_counter,
                            &worker_tx,
                            &shared,
                            &notify_hwnd,
                            &cancel_flag,
                        ) {
                            Ok(conn) => {
                                active_conn = Some(conn);
                                reconnect_target = None;
                                next_reconnect_at = None;
                                reconnect_attempt = 0;
                                push_log(
                                    &shared,
                                    &notify_hwnd,
                                    format!("【声音急救】成功重建通道：{device_name}"),
                                );
                            }
                            Err(err) => {
                                push_log(
                                    &shared,
                                    &notify_hwnd,
                                    format!("【声音急救】重连未成功：{err}（可尝试点击“重启蓝牙服务”）"),
                                );
                                set_state(
                                    &shared,
                                    &notify_hwnd,
                                    ConnectionState::Error,
                                    None,
                                    format!("急救重连失败：{err}"),
                                );
                            }
                        }
                    } else {
                        push_log(&shared, &notify_hwnd, "未选择目标手机，请先在列表中选中手机");
                    }
                }

                BtCommand::InternalAudioOutputChanged => {
                    // Always update diagnostics & debounce hot-rebind if currently connected
                    let should_rebind = {
                        let guard = shared.lock().unwrap();
                        active_conn.is_some() && guard.config.auto_rebind_on_audio_change
                    };
                    if should_rebind {
                        pending_audio_rebind_at = Some(Instant::now() + Duration::from_millis(900));
                    } else {
                        let phone_name = shared.lock().unwrap().active_device_name.clone();
                        let report = run_diagnostics(phone_name.as_deref());
                        shared.lock().unwrap().diagnostics = report;
                        post_ui_update(&notify_hwnd);
                    }
                }

                BtCommand::InternalConnectionDropped { generation } => {
                    let matches_active = active_conn
                        .as_ref()
                        .map(|c| c.generation == generation)
                        .unwrap_or(false);

                    if matches_active {
                        if let Some(old) = active_conn.take() {
                            let id = old.device_id.clone();
                            let name = old.device_name.clone();
                            old.close_cleanly();

                            let auto_reconnect = shared.lock().unwrap().config.auto_reconnect;
                            if auto_reconnect {
                                push_log(
                                    &shared,
                                    &notify_hwnd,
                                    format!("检测到 {name} 意外断开，将在 3 秒后自动重连..."),
                                );
                                reconnect_target = Some((id, name.clone()));
                                reconnect_attempt = 1;
                                next_reconnect_at = Some(Instant::now() + Duration::from_secs(3));
                                set_state(
                                    &shared,
                                    &notify_hwnd,
                                    ConnectionState::Reconnecting,
                                    None,
                                    format!("{name} 已断开，等待自动重连..."),
                                );
                            } else {
                                push_log(&shared, &notify_hwnd, format!("{name} 已断开连接"));
                                set_state(
                                    &shared,
                                    &notify_hwnd,
                                    ConnectionState::Disconnected,
                                    None,
                                    format!("{name} 已断开"),
                                );
                            }
                        }
                    }
                }

                BtCommand::InternalDeviceCatalogChanged => {
                    pending_catalog_refresh_at = Some(Instant::now() + Duration::from_millis(600));
                }
            }
        }

        let now = Instant::now();

        // 1. Debounced device catalog refresh
        if let Some(t) = pending_catalog_refresh_at {
            if now >= t {
                pending_catalog_refresh_at = None;
                let devices = refresh_devices_into_state(&shared, &notify_hwnd);
                // If we're waiting to reconnect and the target phone just updated/reappeared, nudge retry sooner!
                if let Some((ref target_id, _)) = reconnect_target {
                    if devices.iter().any(|d| &d.id == target_id) {
                        next_reconnect_at = Some(Instant::now() + Duration::from_millis(900));
                    }
                }
            }
        }

        // 2. Debounced hot-rebind when Windows default audio output device switches
        if let Some(t) = pending_audio_rebind_at {
            if now >= t {
                pending_audio_rebind_at = None;
                if let Some(old) = active_conn.take() {
                    let device_id = old.device_id.clone();
                    let device_name = old.device_name.clone();
                    push_log(
                        &shared,
                        &notify_hwnd,
                        "检测到默认音频输出设备变化，自动热重建蓝牙通道以防无声...",
                    );
                    old.close_cleanly();
                    thread::sleep(Duration::from_millis(400));

                    cancel_flag.store(false, Ordering::SeqCst);
                    match connect_with_smart_retry(
                        &device_id,
                        &device_name,
                        2,
                        &generation_counter,
                        &worker_tx,
                        &shared,
                        &notify_hwnd,
                        &cancel_flag,
                    ) {
                        Ok(conn) => {
                            active_conn = Some(conn);
                            let report = run_diagnostics(Some(&device_name));
                            shared.lock().unwrap().diagnostics = report;
                            push_log(&shared, &notify_hwnd, "输出切换热重建完成，声音通道已刷新");
                        }
                        Err(err) => {
                            push_log(&shared, &notify_hwnd, format!("热重建失败：{err}，转入后台自动重连"));
                            reconnect_target = Some((device_id, device_name));
                            reconnect_attempt = 1;
                            next_reconnect_at = Some(Instant::now() + Duration::from_secs(3));
                        }
                    }
                }
            }
        }

        // 3. Scheduled gentle background auto-reconnect
        if let Some(t) = next_reconnect_at {
            if now >= t {
                next_reconnect_at = None;
                if active_conn.is_none() {
                    if let Some((device_id, device_name)) = reconnect_target.clone() {
                        let auto_reconnect = shared.lock().unwrap().config.auto_reconnect;
                        if auto_reconnect {
                            cancel_flag.store(false, Ordering::SeqCst);
                            push_log(
                                &shared,
                                &notify_hwnd,
                                format!("自动重连第 {reconnect_attempt} 次尝试：{device_name}..."),
                            );
                            match connect_once(
                                &device_id,
                                &device_name,
                                &generation_counter,
                                &worker_tx,
                                &shared,
                                &notify_hwnd,
                            ) {
                                Ok(conn) => {
                                    active_conn = Some(conn);
                                    reconnect_target = None;
                                    reconnect_attempt = 0;
                                    let report = run_diagnostics(Some(&device_name));
                                    shared.lock().unwrap().diagnostics = report;
                                    push_log(&shared, &notify_hwnd, format!("自动重连成功：{device_name}"));
                                }
                                Err(err) => {
                                    reconnect_attempt = reconnect_attempt.saturating_add(1);
                                    let wait_secs = match reconnect_attempt {
                                        1..=2 => 4,
                                        3..=4 => 8,
                                        _ => 15,
                                    };
                                    set_state(
                                        &shared,
                                        &notify_hwnd,
                                        ConnectionState::Reconnecting,
                                        None,
                                        format!(
                                            "等待 {device_name} 响应（{wait_secs}s 后重试 · {err}）"
                                        ),
                                    );
                                    next_reconnect_at =
                                        Some(Instant::now() + Duration::from_secs(wait_secs));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn refresh_devices_into_state(
    shared: &Arc<Mutex<SharedState>>,
    notify_hwnd: &AtomicIsize,
) -> Vec<BluetoothDeviceItem> {
    match enumerate_a2dp_devices() {
        Ok(items) => {
            let mut guard = shared.lock().unwrap();
            guard.devices = items.clone();
            // Auto-select default or first device if nothing valid is selected
            let sel_valid = guard
                .selected_device_id
                .as_ref()
                .map(|id| items.iter().any(|d| &d.id == id))
                .unwrap_or(false);
            if !sel_valid {
                if let Some(def_id) = guard.config.default_device_id.clone() {
                    if items.iter().any(|d| d.id == def_id) {
                        guard.selected_device_id = Some(def_id);
                    } else if let Some(first) = items.first() {
                        guard.selected_device_id = Some(first.id.clone());
                    }
                } else if let Some(first) = items.first() {
                    guard.selected_device_id = Some(first.id.clone());
                }
            }
            drop(guard);
            post_ui_update(notify_hwnd);
            items
        }
        Err(err) => {
            push_log(shared, notify_hwnd, format!("扫描蓝牙设备失败：{err}"));
            Vec::new()
        }
    }
}

fn set_state(
    shared: &Arc<Mutex<SharedState>>,
    notify_hwnd: &AtomicIsize,
    state: ConnectionState,
    active_device_id: Option<String>,
    detail: String,
) {
    {
        let mut guard = shared.lock().unwrap();
        guard.state = state;
        guard.active_device_id = active_device_id;
        guard.status_detail = detail;
    }
    post_ui_update(notify_hwnd);
}

#[allow(clippy::too_many_arguments)]
fn connect_with_smart_retry(
    device_id: &str,
    device_name: &str,
    max_attempts: u32,
    generation_counter: &Arc<AtomicU64>,
    worker_tx: &mpsc::Sender<BtCommand>,
    shared: &Arc<Mutex<SharedState>>,
    notify_hwnd: &AtomicIsize,
    cancel_flag: &AtomicBool,
) -> Result<ActiveConnection, String> {
    let auto_unmute = shared.lock().unwrap().config.auto_unmute;
    if auto_unmute {
        for action in ensure_unmuted_and_audible() {
            push_log(shared, notify_hwnd, action);
        }
    }

    let mut last_err = String::from("未知错误");
    for attempt in 1..=max_attempts {
        if cancel_flag.load(Ordering::SeqCst) {
            return Err("已取消连接".into());
        }

        let detail = if attempt == 1 {
            format!("正在连接 {device_name}...")
        } else {
            format!("正在连接 {device_name}（智能重试 {attempt}/{max_attempts}）...")
        };
        set_state(shared, notify_hwnd, ConnectionState::Connecting, None, detail);

        match connect_once(
            device_id,
            device_name,
            generation_counter,
            worker_tx,
            shared,
            notify_hwnd,
        ) {
            Ok(conn) => {
                push_log(
                    shared,
                    notify_hwnd,
                    format!("已连接 {device_name}（第 {attempt} 次握手成功）"),
                );
                return Ok(conn);
            }
            Err(err) => {
                last_err = err.clone();
                push_log(
                    shared,
                    notify_hwnd,
                    format!("连接 {device_name} 第 {attempt}/{max_attempts} 次失败：{err}"),
                );
                if attempt < max_attempts && !cancel_flag.load(Ordering::SeqCst) {
                    let backoff_ms = if attempt == 1 { 1200 } else { 2400 };
                    thread::sleep(Duration::from_millis(backoff_ms));
                }
            }
        }
    }

    Err(last_err)
}

fn connect_once(
    device_id: &str,
    device_name: &str,
    generation_counter: &Arc<AtomicU64>,
    worker_tx: &mpsc::Sender<BtCommand>,
    shared: &Arc<Mutex<SharedState>>,
    notify_hwnd: &AtomicIsize,
) -> Result<ActiveConnection, String> {
    let hstr = HSTRING::from(device_id);
    let conn = AudioPlaybackConnection::TryCreateFromId(&hstr)
        .map_err(|e| format!("创建蓝牙音频连接句柄失败（设备可能未配对或被占用）：{e}"))?;

    let generation = generation_counter.fetch_add(1, Ordering::SeqCst);
    let tx_drop = worker_tx.clone();
    let state_token = conn
        .StateChanged(&TypedEventHandler::<AudioPlaybackConnection, windows::core::IInspectable>::new(
            move |sender, _| {
                if let Some(c) = sender {
                    if let Ok(AudioPlaybackConnectionState::Closed) = c.State() {
                        let _ = tx_drop.send(BtCommand::InternalConnectionDropped { generation });
                    }
                }
                Ok(())
            },
        ))
        .map_err(|e| format!("订阅连接状态事件失败：{e}"))?;

    // Step 1: StartAsync registers this PC as an active A2DP sink endpoint for the device
    let start_action = match conn.StartAsync() {
        Ok(a) => a,
        Err(e) => {
            let _ = conn.RemoveStateChanged(state_token);
            return Err(format!("启动 A2DP 接收端失败：{e}"));
        }
    };
    if let Err(e) = await_action(&start_action, Duration::from_secs(6)) {
        let _ = conn.RemoveStateChanged(state_token);
        if let Ok(closable) = conn.cast::<IClosable>() {
            let _ = closable.Close();
        }
        return Err(format!("启动接收通道失败：{e}"));
    }

    // Small settle delay avoids Windows race condition between StartAsync and OpenAsync
    thread::sleep(Duration::from_millis(180));

    // Step 2: OpenAsync initiates active A2DP streaming handshake
    let open_op = match conn.OpenAsync() {
        Ok(op) => op,
        Err(e) => {
            let _ = conn.RemoveStateChanged(state_token);
            if let Ok(closable) = conn.cast::<IClosable>() {
                let _ = closable.Close();
            }
            return Err(format!("发起 A2DP 握手失败：{e}"));
        }
    };

    let result = match await_open_result(&open_op, Duration::from_secs(10)) {
        Ok(r) => r,
        Err(e) => {
            let _ = conn.RemoveStateChanged(state_token);
            if let Ok(closable) = conn.cast::<IClosable>() {
                let _ = closable.Close();
            }
            return Err(e);
        }
    };

    let status = result
        .Status()
        .unwrap_or(AudioPlaybackConnectionOpenResultStatus::UnknownFailure);

    if status == AudioPlaybackConnectionOpenResultStatus::Success {
        // Post-connect audio guard: ensure endpoint/session didn't get muted during handshake
        if shared.lock().unwrap().config.auto_unmute {
            for action in ensure_unmuted_and_audible() {
                push_log(shared, notify_hwnd, action);
            }
        }
        set_state(
            shared,
            notify_hwnd,
            ConnectionState::Connected,
            Some(device_id.to_string()),
            format!("已连接 {device_name} · 正在接收立体声音频"),
        );
        Ok(ActiveConnection {
            device_id: device_id.to_string(),
            device_name: device_name.to_string(),
            generation,
            conn,
            state_token,
        })
    } else {
        let ext = result
            .ExtendedError()
            .map(|hr| format!("0x{:08X}", hr.0 as u32))
            .unwrap_or_else(|_| "N/A".into());
        let reason = match status {
            AudioPlaybackConnectionOpenResultStatus::RequestTimedOut => {
                format!("手机未响应连接请求（超时 {ext}）")
            }
            AudioPlaybackConnectionOpenResultStatus::DeniedBySystem => {
                format!("被系统或手机拒绝（可能正被通话/其他设备占用，{ext}）")
            }
            _ => format!("蓝牙通道打开失败（错误码 {ext}）"),
        };
        let _ = conn.RemoveStateChanged(state_token);
        if let Ok(closable) = conn.cast::<IClosable>() {
            let _ = closable.Close();
        }
        Err(reason)
    }
}
