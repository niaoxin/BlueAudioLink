use crate::audio_monitor::query_output_peak;
use crate::bt_manager::{
    BtCommand, BtController, ConnectionState, WM_APP_STATE_UPDATE,
};
use crate::config::{is_autostart_enabled, set_autostart_enabled};
use crate::diagnostics::{
    open_bluetooth_settings, open_classic_sound_panel, open_sound_settings,
    restart_btag_service_elevated, IssueSeverity,
};
use crate::icon::create_status_hicon;
use crate::shortcut::{
    has_desktop_shortcut, has_start_menu_shortcut, set_desktop_shortcut, set_start_menu_shortcut,
};
use crate::theme::{BackdropMode, ThemeId, ThemePalette};
use crate::tray::{
    TrayIcon, CMD_TRAY_CONNECT_TOGGLE, CMD_TRAY_DEVICE_BASE, CMD_TRAY_DIAGNOSTICS, CMD_TRAY_EXIT,
    CMD_TRAY_RESCUE, CMD_TRAY_SHOW, CMD_TRAY_THEME_BASE, CMD_TRAY_TOGGLE_AUTOREBIND,
    CMD_TRAY_TOGGLE_AUTORECONNECT, CMD_TRAY_TOGGLE_AUTOSTART, CMD_TRAY_TOGGLE_DESKTOP,
    CMD_TRAY_TOGGLE_STARTMENU, WM_APP_TRAY,
};
use std::cell::RefCell;
use std::mem::size_of;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_MAINWINDOW,
    DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EndPaint,
    InvalidateRect, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
    HDC, HGDIOBJ, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    GetSystemMetrics, GetWindowLongPtrW, IsWindowVisible, KillTimer, LoadCursorW, MessageBoxW,
    PostQuitMessage, RegisterClassW, SendMessageW, SetCursor, SetForegroundWindow, SetTimer,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage, CS_DBLCLKS, CS_HREDRAW,
    CS_VREDRAW, GWLP_USERDATA, ICON_BIG, ICON_SMALL, IDC_ARROW, IDC_HAND, IDYES,
    MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_YESNO, MSG, SM_CXSCREEN, SM_CYSCREEN, SWP_NOZORDER,
    SW_HIDE, SW_RESTORE, SW_SHOW, WINDOW_EX_STYLE, WM_CLOSE, WM_COMMAND, WM_DESTROY,
    WM_DPICHANGED, WM_ERASEBKGND, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP, WM_SETICON, WM_SIZE, WM_TIMER, WNDCLASSW,
    WS_CAPTION, WS_MINIMIZEBOX, WS_SYSMENU,
};

pub const MAIN_WINDOW_CLASS: &str = "BlueAudioLinkGlassWindowClass";

// Logical DIP canvas dimensions (client area — fits cleanly even on 1080p @ 150% DPI!)
const CLIENT_W: f32 = 540.0;
const CLIENT_H: f32 = 648.0;

const TIMER_VU_METER: usize = 1;
const TIMER_TRIM_MEM: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToggleKind {
    AutoReconnect,
    AutoRebind,
    AutoUnmute,
    AutoConnectStart,
    AutoStart,
    MinimizeToTray,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HitTarget {
    ThemeSwatch(ThemeId),
    BackdropToggle,
    DiagBanner,
    RefreshDevices,
    DeviceRow(usize),
    ConnectToggle,
    AudioRescue,
    Toggle(ToggleKind),
    ToolDiag,
    ToolSound,
    ToolBluetooth,
    ToolRestartSvc,
}

#[derive(Debug, Clone, Copy)]
struct HitRegion {
    rect: D2D_RECT_F,
    target: HitTarget,
}

/// Offscreen software Direct2D + 32-bit premultiplied DIB surface.
/// Released immediately when minimized to tray so idle RAM stays < 1 MB!
struct RenderResources {
    _d2d_factory: ID2D1Factory,
    _dwrite_factory: IDWriteFactory,
    rt: ID2D1DCRenderTarget,
    mem_dc: HDC,
    dib_bmp: HBITMAP,
    old_obj: HGDIOBJ,
    phys_w: i32,
    phys_h: i32,
    dpi: u32,
    fmt_brand: IDWriteTextFormat,
    fmt_title: IDWriteTextFormat,
    fmt_section: IDWriteTextFormat,
    fmt_body: IDWriteTextFormat,
    fmt_body_bold: IDWriteTextFormat,
    fmt_small: IDWriteTextFormat,
    fmt_small_right: IDWriteTextFormat,
    fmt_btn: IDWriteTextFormat,
    fmt_btn_small: IDWriteTextFormat,
    fmt_log: IDWriteTextFormat,
}

impl RenderResources {
    fn create(phys_w: i32, phys_h: i32, dpi: u32) -> windows::core::Result<Self> {
        let w = phys_w.max(1);
        let h = phys_h.max(1);
        let dpi_f = dpi.max(96) as f32;

        unsafe {
            let d2d_factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite_factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;

            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: dpi_f,
                dpiY: dpi_f,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                ..Default::default()
            };
            let rt = d2d_factory.CreateDCRenderTarget(&props)?;
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            // Grayscale AA is required by DWM for crisp text over transparent Acrylic/Mica glass
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);

            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mem_dc = CreateCompatibleDC(None);
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let dib_bmp = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let old_obj = SelectObject(mem_dc, dib_bmp);

            let fmt_brand = make_text_format(&dwrite_factory, 15.5, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, true)?;
            let fmt_title = make_text_format(&dwrite_factory, 15.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, true)?;
            let fmt_section = make_text_format(&dwrite_factory, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, true)?;
            let fmt_body = make_text_format(&dwrite_factory, 13.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, true)?;
            let fmt_body_bold = make_text_format(&dwrite_factory, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, true)?;
            let fmt_small = make_text_format(&dwrite_factory, 11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, true)?;
            let fmt_small_right = make_text_format(&dwrite_factory, 11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING, true)?;
            let fmt_btn = make_text_format(&dwrite_factory, 13.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, true)?;
            let fmt_btn_small = make_text_format(&dwrite_factory, 12.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, true)?;
            let fmt_log = make_text_format(&dwrite_factory, 11.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, false)?;

            Ok(Self {
                _d2d_factory: d2d_factory,
                _dwrite_factory: dwrite_factory,
                rt,
                mem_dc,
                dib_bmp,
                old_obj,
                phys_w: w,
                phys_h: h,
                dpi: dpi.max(96),
                fmt_brand,
                fmt_title,
                fmt_section,
                fmt_body,
                fmt_body_bold,
                fmt_small,
                fmt_small_right,
                fmt_btn,
                fmt_btn_small,
                fmt_log,
            })
        }
    }
}

impl Drop for RenderResources {
    fn drop(&mut self) {
        unsafe {
            let _ = SelectObject(self.mem_dc, self.old_obj);
            let _ = DeleteObject(self.dib_bmp);
            let _ = DeleteDC(self.mem_dc);
        }
    }
}

unsafe fn make_text_format(
    factory: &IDWriteFactory,
    size_dip: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
    vcenter: bool,
) -> windows::core::Result<IDWriteTextFormat> {
    let font_name = to_wide("Microsoft YaHei UI");
    let locale = to_wide("zh-CN");
    let fmt = factory.CreateTextFormat(
        PCWSTR(font_name.as_ptr()),
        None,
        weight,
        DWRITE_FONT_STYLE_NORMAL,
        DWRITE_FONT_STRETCH_NORMAL,
        size_dip,
        PCWSTR(locale.as_ptr()),
    )?;
    fmt.SetTextAlignment(align)?;
    fmt.SetParagraphAlignment(if vcenter {
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER
    } else {
        DWRITE_PARAGRAPH_ALIGNMENT_NEAR
    })?;
    fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
    let trimming = DWRITE_TRIMMING {
        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
        delimiter: 0,
        delimiterCount: 0,
    };
    if let Ok(ellipsis) = factory.CreateEllipsisTrimmingSign(&fmt) {
        let _ = fmt.SetTrimming(&trimming, &ellipsis);
    }
    Ok(fmt)
}

pub struct AppWindow {
    hwnd: HWND,
    controller: BtController,
    tray: RefCell<Option<TrayIcon>>,
    dpi: RefCell<u32>,
    render: RefCell<Option<RenderResources>>,
    hit_regions: RefCell<Vec<HitRegion>>,
    device_card_rect: RefCell<D2D_RECT_F>,
    log_card_rect: RefCell<D2D_RECT_F>,
    hovered: RefCell<Option<HitTarget>>,
    pressed: RefCell<Option<HitTarget>>,
    tracking_mouse: RefCell<bool>,
    device_scroll: RefCell<usize>,
    log_scroll: RefCell<usize>,
    vu_peak: RefCell<f32>,
    quitting: RefCell<bool>,
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn rect_f(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

fn rrect_f(r: D2D_RECT_F, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: r,
        radiusX: radius,
        radiusY: radius,
    }
}

fn pt_in_rect(x: f32, y: f32, r: D2D_RECT_F) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn trim_working_set() {
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

fn apply_window_backdrop(hwnd: HWND, theme: ThemeId, backdrop: BackdropMode) {
    unsafe {
        // Extend glass frame into entire client area so Acrylic/Mica blurs behind transparent alpha!
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

        let dark: i32 = if theme.palette().is_dark { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const i32 as *const _,
            size_of::<i32>() as u32,
        );

        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const _,
            size_of::<i32>() as u32,
        );

        let sb = match backdrop {
            BackdropMode::Acrylic => DWMSBT_TRANSIENTWINDOW,
            BackdropMode::Mica => DWMSBT_MAINWINDOW,
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &sb as *const _ as *const _,
            size_of::<i32>() as u32,
        );
    }
}

fn compute_window_outer_size(dpi: u32) -> (i32, i32) {
    let scale = dpi.max(96) as f32 / 96.0;
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: (CLIENT_W * scale).round() as i32,
        bottom: (CLIENT_H * scale).round() as i32,
    };
    unsafe {
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let _ = AdjustWindowRectExForDpi(&mut rc, style, false, WINDOW_EX_STYLE(0), dpi.max(96));
    }
    (rc.right - rc.left, rc.bottom - rc.top)
}

pub fn run_app(controller: BtController, start_minimized: bool) -> windows::core::Result<()> {
    unsafe {
        let hinstance = GetModuleHandleW(None)?;
        let class_name = to_wide(MAIN_WINDOW_CLASS);

        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        RegisterClassW(&wc);

        let title = to_wide("BlueAudioLink");
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            style,
            0,
            0,
            560,
            740,
            None,
            None,
            hinstance,
            None,
        )?;

        let dpi = {
            let d = GetDpiForWindow(hwnd);
            if d == 0 { 96 } else { d }
        };

        // Size exact DPI-adjusted outer frame and center on screen
        let (win_w, win_h) = compute_window_outer_size(dpi);
        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let screen_h = GetSystemMetrics(SM_CYSCREEN);
        let pos_x = ((screen_w - win_w) / 2).max(20);
        let pos_y = ((screen_h - win_h) / 2).max(20);
        let _ = SetWindowPos(hwnd, None, pos_x, pos_y, win_w, win_h, SWP_NOZORDER);

        // Apply Windows 11 frosted glass backdrop & theme
        let snap_init = controller.snapshot();
        apply_window_backdrop(hwnd, snap_init.config.theme, snap_init.config.backdrop);

        // Window icons (HD 48px big + 24px small)
        let app_icon_big = create_status_hicon(ConnectionState::Disconnected, 48);
        let app_icon_sm = create_status_hicon(ConnectionState::Disconnected, 24);
        SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(app_icon_big.0 as isize));
        SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(app_icon_sm.0 as isize));

        controller.set_notify_hwnd(hwnd);

        let app = Box::new(AppWindow {
            hwnd,
            controller,
            tray: RefCell::new(Some(TrayIcon::new(hwnd))),
            dpi: RefCell::new(dpi),
            render: RefCell::new(None),
            hit_regions: RefCell::new(Vec::with_capacity(32)),
            device_card_rect: RefCell::new(rect_f(0.0, 0.0, 0.0, 0.0)),
            log_card_rect: RefCell::new(rect_f(0.0, 0.0, 0.0, 0.0)),
            hovered: RefCell::new(None),
            pressed: RefCell::new(None),
            tracking_mouse: RefCell::new(false),
            device_scroll: RefCell::new(0),
            log_scroll: RefCell::new(0),
            vu_peak: RefCell::new(0.0),
            quitting: RefCell::new(false),
        });

        let app_ptr = Box::into_raw(app);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, app_ptr as isize);

        (&*app_ptr).sync_tray_and_repaint();

        if start_minimized {
            let _ = ShowWindow(hwnd, SW_HIDE);
            trim_working_set();
            SetTimer(hwnd, TIMER_TRIM_MEM, 3500, None);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
            SetTimer(hwnd, TIMER_VU_METER, 90, None);
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let app = Box::from_raw(app_ptr);
        app.controller.send(BtCommand::Shutdown);
        Ok(())
    }
}

impl AppWindow {
    fn sync_tray_and_repaint(&self) {
        let snap = self.controller.snapshot();
        let tip = match snap.state {
            ConnectionState::Connected => format!(
                "BlueAudioLink - 已连接：{}",
                snap.active_device_name.as_deref().unwrap_or("手机")
            ),
            ConnectionState::Connecting => "BlueAudioLink - 正在连接...".into(),
            ConnectionState::Reconnecting => "BlueAudioLink - 自动重连中...".into(),
            ConnectionState::Error => "BlueAudioLink - 连接失败".into(),
            ConnectionState::Disconnected => "BlueAudioLink - 待机中".into(),
        };
        if let Some(tray) = self.tray.borrow_mut().as_mut() {
            tray.update(snap.state, &tip);
        }
        self.request_repaint();
    }

    fn request_repaint(&self) {
        unsafe {
            if IsWindowVisible(self.hwnd).as_bool() {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    fn show_window(&self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_TRIM_MEM);
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = ShowWindow(self.hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(self.hwnd);
            SetTimer(self.hwnd, TIMER_VU_METER, 90, None);
        }
        self.request_repaint();
    }

    fn hide_to_tray(&self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_VU_METER);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            SetTimer(self.hwnd, TIMER_TRIM_MEM, 1800, None);
        }
        // Release Direct2D + DIB offscreen surface immediately when tucked in tray -> < 1 MB RAM!
        *self.render.borrow_mut() = None;
        trim_working_set();
    }

    fn set_theme(&self, theme: ThemeId) {
        let mut cfg = self.controller.snapshot().config;
        cfg.theme = theme;
        let _ = cfg.save();
        let backdrop = cfg.backdrop;
        self.controller.send(BtCommand::UpdateConfig(cfg));
        apply_window_backdrop(self.hwnd, theme, backdrop);
        self.request_repaint();
    }

    fn toggle_backdrop(&self) {
        let mut cfg = self.controller.snapshot().config;
        cfg.backdrop = cfg.backdrop.toggle();
        let _ = cfg.save();
        let theme = cfg.theme;
        let backdrop = cfg.backdrop;
        self.controller.send(BtCommand::UpdateConfig(cfg));
        apply_window_backdrop(self.hwnd, theme, backdrop);
        self.request_repaint();
    }

    fn connect_or_disconnect(&self) {
        let snap = self.controller.snapshot();
        match snap.state {
            ConnectionState::Connected
            | ConnectionState::Connecting
            | ConnectionState::Reconnecting => {
                self.controller.send(BtCommand::Disconnect);
            }
            _ => {
                let chosen = snap
                    .selected_device_id
                    .as_ref()
                    .and_then(|id| snap.devices.iter().find(|d| &d.id == id))
                    .or_else(|| snap.devices.first());
                if let Some(dev) = chosen {
                    self.controller.send(BtCommand::Connect {
                        device_id: dev.id.clone(),
                        device_name: dev.name.clone(),
                    });
                } else {
                    self.show_info(
                        "未找到已配对手机",
                        "请先在 Windows 蓝牙设置中完成手机与电脑的配对，然后点击“刷新”。",
                    );
                }
            }
        }
    }

    fn handle_toggle(&self, kind: ToggleKind) {
        if kind == ToggleKind::AutoStart {
            let want = !is_autostart_enabled();
            if let Err(err) = set_autostart_enabled(want) {
                self.show_info("设置开机自启失败", &err);
            }
            self.request_repaint();
            return;
        }
        let mut cfg = self.controller.snapshot().config;
        match kind {
            ToggleKind::AutoReconnect => cfg.auto_reconnect = !cfg.auto_reconnect,
            ToggleKind::AutoRebind => {
                cfg.auto_rebind_on_audio_change = !cfg.auto_rebind_on_audio_change
            }
            ToggleKind::AutoUnmute => cfg.auto_unmute = !cfg.auto_unmute,
            ToggleKind::AutoConnectStart => cfg.auto_connect_on_start = !cfg.auto_connect_on_start,
            ToggleKind::MinimizeToTray => {
                cfg.minimize_to_tray_on_close = !cfg.minimize_to_tray_on_close
            }
            ToggleKind::AutoStart => {}
        }
        let _ = cfg.save();
        self.controller.send(BtCommand::UpdateConfig(cfg));
        self.request_repaint();
    }

    fn handle_click(&self, target: HitTarget, is_double_click: bool) {
        match target {
            HitTarget::ThemeSwatch(theme) => self.set_theme(theme),
            HitTarget::BackdropToggle => self.toggle_backdrop(),
            HitTarget::DiagBanner | HitTarget::ToolDiag => self.show_diagnostics_dialog(),
            HitTarget::RefreshDevices => self.controller.send(BtCommand::RefreshDevices),
            HitTarget::DeviceRow(idx) => {
                let snap = self.controller.snapshot();
                if let Some(dev) = snap.devices.get(idx) {
                    {
                        let mut guard = self.controller.shared.lock().unwrap();
                        guard.selected_device_id = Some(dev.id.clone());
                    }
                    if is_double_click {
                        self.controller.send(BtCommand::Connect {
                            device_id: dev.id.clone(),
                            device_name: dev.name.clone(),
                        });
                    } else {
                        self.request_repaint();
                    }
                }
            }
            HitTarget::ConnectToggle => self.connect_or_disconnect(),
            HitTarget::AudioRescue => self.controller.send(BtCommand::ForceRescue),
            HitTarget::Toggle(kind) => self.handle_toggle(kind),
            HitTarget::ToolSound => {
                open_sound_settings();
                open_classic_sound_panel();
            }
            HitTarget::ToolBluetooth => open_bluetooth_settings(),
            HitTarget::ToolRestartSvc => unsafe {
                let msg = to_wide("将请求管理员权限重启 Windows 蓝牙音频网关服务 (BTAGService)，用于解决蓝牙音频卡死无声的问题。\n\n是否继续？");
                let title = to_wide("重启蓝牙音频服务");
                if MessageBoxW(
                    self.hwnd,
                    PCWSTR(msg.as_ptr()),
                    PCWSTR(title.as_ptr()),
                    MB_YESNO | MB_ICONWARNING,
                ) == IDYES
                {
                    restart_btag_service_elevated();
                }
            },
        }
    }

    fn show_diagnostics_dialog(&self) {
        self.controller.send(BtCommand::RunDiagnostics);
        let snap = self.controller.snapshot();
        let report = &snap.diagnostics;

        let mut text = String::new();
        text.push_str(&format!(
            "蓝牙支持服务 (bthserv)：{}\n",
            if report.bthserv_running { "运行中 ✓" } else { "未运行 ✗" }
        ));
        text.push_str(&format!(
            "蓝牙音频网关 (BTAGService)：{}\n",
            if report.btag_running { "运行中 ✓" } else { "待机/未运行" }
        ));
        if let Some(out) = &report.default_output {
            text.push_str(&format!(
                "默认输出设备：{}（音量 {}%{}）\n",
                out.friendly_name,
                out.volume_percent,
                if out.is_muted { " · 已静音!" } else { "" }
            ));
        }
        text.push_str("\n--- 体检结果 ---\n");
        if report.issues.is_empty() {
            text.push_str("未发现明显音频冲突，配置良好！\n\n小提示：若手机端仍无声音，请确认手机蓝牙详情中仅开启“媒体音频”并关闭“通话音频”，且手机媒体音量不为 0。");
        } else {
            for (i, issue) in report.issues.iter().enumerate() {
                let tag = match issue.severity {
                    IssueSeverity::Critical => "[严重]",
                    IssueSeverity::Warning => "[提醒]",
                    IssueSeverity::Ok => "[正常]",
                };
                text.push_str(&format!("{}. {} {}\n\n", i + 1, tag, issue.message));
            }
        }
        self.show_info("BlueAudioLink 蓝牙音频冲突体检", &text);
    }

    fn show_info(&self, title: &str, body: &str) {
        unsafe {
            let t = to_wide(title);
            let b = to_wide(body);
            MessageBoxW(
                self.hwnd,
                PCWSTR(b.as_ptr()),
                PCWSTR(t.as_ptr()),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }

    fn hit_test(&self, dip_x: f32, dip_y: f32) -> Option<HitTarget> {
        let regions = self.hit_regions.borrow();
        // Reverse order so top-most elements win
        for r in regions.iter().rev() {
            if pt_in_rect(dip_x, dip_y, r.rect) {
                return Some(r.target);
            }
        }
        None
    }

    fn paint(&self, paint_hdc: HDC) {
        let mut client_rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut client_rc);
        }
        let phys_w = (client_rc.right - client_rc.left).max(1);
        let phys_h = (client_rc.bottom - client_rc.top).max(1);
        let dpi = *self.dpi.borrow();

        // Ensure offscreen D2D surface matches current physical client size & DPI
        {
            let mut render_slot = self.render.borrow_mut();
            let needs_recreate = match render_slot.as_ref() {
                Some(r) => r.phys_w != phys_w || r.phys_h != phys_h || r.dpi != dpi,
                None => true,
            };
            if needs_recreate {
                *render_slot = RenderResources::create(phys_w, phys_h, dpi).ok();
            }
        }

        let render_ref = self.render.borrow();
        let Some(res) = render_ref.as_ref() else {
            return;
        };

        let snap = self.controller.snapshot();
        let palette = snap.config.theme.palette();
        let hovered = *self.hovered.borrow();
        let pressed = *self.pressed.borrow();
        let peak = *self.vu_peak.borrow();
        let dev_scroll = *self.device_scroll.borrow();
        let log_scroll = *self.log_scroll.borrow();

        let mut regions = self.hit_regions.borrow_mut();
        regions.clear();

        unsafe {
            let bind_rc = RECT {
                left: 0,
                top: 0,
                right: phys_w,
                bottom: phys_h,
            };
            if res.rt.BindDC(res.mem_dc, &bind_rc).is_err() {
                return;
            }
            res.rt.BeginDraw();
            res.rt.Clear(Some(&palette.window_tint));

            // Actual logical DIP canvas size
            let scale = dpi.max(96) as f32 / 96.0;
            let cw = phys_w as f32 / scale;
            let pad = 16.0_f32;
            let card_w = (cw - pad * 2.0).max(360.0);

            // =====================================================================
            // 1. TOP BAR: Brand + Theme Color Swatches + Backdrop Glass Toggle
            // =====================================================================
            let top_y = 12.0;
            draw_text(
                &res.rt,
                "BlueAudioLink",
                &res.fmt_brand,
                rect_f(pad, top_y, 130.0, 28.0),
                palette.text_primary,
            );

            // Subtle theme name pill next to brand
            let badge_rc = rect_f(pad + 126.0, top_y + 4.0, 68.0, 20.0);
            fill_rounded(&res.rt, badge_rc, 10.0, palette.card_bg);
            stroke_rounded(&res.rt, badge_rc, 10.0, palette.card_border, 1.0);
            draw_text(
                &res.rt,
                snap.config.theme.display_name(),
                &res.fmt_btn_small,
                badge_rc,
                palette.text_secondary,
            );

            // Backdrop toggle pill (毛玻璃 / 云母) on far right
            let bd_w = 56.0;
            let bd_rc = rect_f(pad + card_w - bd_w, top_y + 2.0, bd_w, 24.0);
            let bd_hover = hovered == Some(HitTarget::BackdropToggle);
            fill_rounded(
                &res.rt,
                bd_rc,
                12.0,
                if bd_hover {
                    palette.secondary_btn_hover
                } else {
                    palette.secondary_btn_bg
                },
            );
            stroke_rounded(&res.rt, bd_rc, 12.0, palette.card_border, 1.0);
            draw_text(
                &res.rt,
                snap.config.backdrop.label_zh(),
                &res.fmt_btn_small,
                bd_rc,
                palette.text_primary,
            );
            regions.push(HitRegion {
                rect: bd_rc,
                target: HitTarget::BackdropToggle,
            });

            // 5 Theme Swatch dots to the left of backdrop pill
            let swatch_d = 18.0;
            let swatch_gap = 8.0;
            let total_sw_w = (ThemeId::ALL.len() as f32) * swatch_d
                + ((ThemeId::ALL.len() - 1) as f32) * swatch_gap;
            let sw_start_x = bd_rc.left - 12.0 - total_sw_w;
            for (i, theme) in ThemeId::ALL.iter().enumerate() {
                let sx = sw_start_x + (i as f32) * (swatch_d + swatch_gap);
                let sy = top_y + 5.0;
                let sw_rc = rect_f(sx - 2.0, sy - 2.0, swatch_d + 4.0, swatch_d + 4.0);
                let center = D2D_POINT_2F {
                    x: sx + swatch_d * 0.5,
                    y: sy + swatch_d * 0.5,
                };
                let is_active = snap.config.theme == *theme;
                let is_hov = hovered == Some(HitTarget::ThemeSwatch(*theme));

                let sw_color = theme.palette().swatch;
                fill_circle(&res.rt, center, swatch_d * 0.44, sw_color);
                if is_active {
                    stroke_circle(&res.rt, center, swatch_d * 0.54, palette.text_primary, 1.8);
                } else if is_hov {
                    stroke_circle(&res.rt, center, swatch_d * 0.52, palette.text_secondary, 1.3);
                } else {
                    stroke_circle(&res.rt, center, swatch_d * 0.46, palette.card_border, 1.0);
                }
                regions.push(HitRegion {
                    rect: sw_rc,
                    target: HitTarget::ThemeSwatch(*theme),
                });
            }

            // =====================================================================
            // 2. HERO STATUS & LIVE VU METER CARD
            // =====================================================================
            let hero_y = 48.0;
            let hero_h = 114.0;
            let hero_rc = rect_f(pad, hero_y, card_w, hero_h);
            draw_glass_card(&res.rt, hero_rc, 14.0, &palette);

            let status_clr = match snap.state {
                ConnectionState::Connected => palette.ok,
                ConnectionState::Connecting | ConnectionState::Reconnecting => palette.warn,
                ConnectionState::Error => palette.danger,
                ConnectionState::Disconnected => palette.accent,
            };

            // Glowing status dot
            let dot_center = D2D_POINT_2F {
                x: pad + 20.0,
                y: hero_y + 24.0,
            };
            let glow_clr = D2D1_COLOR_F {
                a: 0.28,
                ..status_clr
            };
            fill_circle(&res.rt, dot_center, 8.5, glow_clr);
            fill_circle(&res.rt, dot_center, 4.8, status_clr);

            // Status Title
            draw_text(
                &res.rt,
                snap.state.label_zh(),
                &res.fmt_title,
                rect_f(pad + 34.0, hero_y + 11.0, card_w - 118.0, 26.0),
                palette.text_primary,
            );

            // Right pill badge showing active mode
            let mode_text = if snap.state == ConnectionState::Connected {
                "A2DP 立体声"
            } else {
                "超轻量常驻"
            };
            let pill_rc = rect_f(pad + card_w - 88.0, hero_y + 13.0, 74.0, 22.0);
            fill_rounded(&res.rt, pill_rc, 11.0, palette.track_bg);
            draw_text(&res.rt, mode_text, &res.fmt_btn_small, pill_rc, status_clr);

            // Status Detail Subtitle (full card width, zero clipping)
            draw_text(
                &res.rt,
                &snap.status_detail,
                &res.fmt_small,
                rect_f(pad + 14.0, hero_y + 40.0, card_w - 28.0, 20.0),
                palette.text_secondary,
            );

            // Live Audio Level VU Meter Bar
            let vu_x = pad + 14.0;
            let vu_y = hero_y + 66.0;
            let vu_w = card_w - 86.0;
            let vu_h = 10.0;
            let vu_track = rect_f(vu_x, vu_y, vu_w, vu_h);
            fill_rounded(&res.rt, vu_track, 5.0, palette.track_bg);

            let clamped_peak = peak.clamp(0.0, 1.0);
            if clamped_peak > 0.01 {
                let fill_w = (vu_w * clamped_peak).max(8.0).min(vu_w);
                let fill_rc = rect_f(vu_x, vu_y, fill_w, vu_h);
                let bar_clr = if snap.state == ConnectionState::Connected {
                    palette.ok
                } else {
                    palette.accent
                };
                fill_rounded(&res.rt, fill_rc, 5.0, bar_clr);
            }
            draw_text(
                &res.rt,
                "实时电平",
                &res.fmt_small_right,
                rect_f(vu_x + vu_w + 4.0, vu_y - 4.0, 54.0, 18.0),
                palette.text_secondary,
            );

            // Diagnostic summary clickable row
            let diag_rc = rect_f(pad + 10.0, hero_y + 84.0, card_w - 20.0, 26.0);
            if hovered == Some(HitTarget::DiagBanner) {
                fill_rounded(&res.rt, diag_rc, 8.0, palette.card_bg_hover);
            }
            let diag_clr = match snap.diagnostics.worst_severity() {
                IssueSeverity::Critical => palette.danger,
                IssueSeverity::Warning => palette.warn,
                IssueSeverity::Ok => palette.ok,
            };
            fill_circle(
                &res.rt,
                D2D_POINT_2F {
                    x: diag_rc.left + 10.0,
                    y: diag_rc.top + 13.0,
                },
                3.5,
                diag_clr,
            );
            draw_text(
                &res.rt,
                &snap.diagnostics.summary_line(),
                &res.fmt_small,
                rect_f(diag_rc.left + 20.0, diag_rc.top, diag_rc.right - diag_rc.left - 82.0, 26.0),
                if snap.diagnostics.worst_severity() == IssueSeverity::Ok {
                    palette.text_secondary
                } else {
                    diag_clr
                },
            );
            draw_text(
                &res.rt,
                "查看体检 ›",
                &res.fmt_small_right,
                rect_f(diag_rc.right - 66.0, diag_rc.top, 60.0, 26.0),
                palette.accent,
            );
            regions.push(HitRegion {
                rect: diag_rc,
                target: HitTarget::DiagBanner,
            });

            // =====================================================================
            // 3. PAIRED BLUETOOTH DEVICES CARD
            // =====================================================================
            let dev_y = hero_y + hero_h + 10.0;
            let dev_h = 116.0;
            let dev_rc = rect_f(pad, dev_y, card_w, dev_h);
            *self.device_card_rect.borrow_mut() = dev_rc;
            draw_glass_card(&res.rt, dev_rc, 14.0, &palette);

            draw_text(
                &res.rt,
                "已配对手机 / 蓝牙音源",
                &res.fmt_section,
                rect_f(pad + 14.0, dev_y + 10.0, 220.0, 24.0),
                palette.text_primary,
            );
            draw_text(
                &res.rt,
                "单击选中 · 双击直连",
                &res.fmt_small_right,
                rect_f(pad + card_w - 200.0, dev_y + 12.0, 126.0, 20.0),
                palette.text_secondary,
            );

            // Compact Refresh Pill in card header
            let ref_rc = rect_f(pad + card_w - 66.0, dev_y + 10.0, 52.0, 24.0);
            draw_pill_button(
                &res.rt,
                ref_rc,
                "刷新",
                &res.fmt_btn_small,
                false,
                hovered == Some(HitTarget::RefreshDevices),
                pressed == Some(HitTarget::RefreshDevices),
                &palette,
            );
            regions.push(HitRegion {
                rect: ref_rc,
                target: HitTarget::RefreshDevices,
            });

            // Device list rows (2 visible slots with mouse-wheel scroll if > 2)
            let list_top = dev_y + 40.0;
            if snap.devices.is_empty() {
                draw_text(
                    &res.rt,
                    "未发现已配对手机 · 请先在 Windows 蓝牙设置中完成配对",
                    &res.fmt_btn_small,
                    rect_f(pad + 16.0, list_top + 14.0, card_w - 32.0, 36.0),
                    palette.text_secondary,
                );
            } else {
                let max_visible = 2usize;
                let max_scroll = snap.devices.len().saturating_sub(max_visible);
                let start = dev_scroll.min(max_scroll);
                for slot in 0..max_visible {
                    let idx = start + slot;
                    let Some(dev) = snap.devices.get(idx) else {
                        break;
                    };
                    let row_y = list_top + (slot as f32) * 34.0;
                    let row_rc = rect_f(pad + 12.0, row_y, card_w - 24.0, 30.0);

                    let is_active = snap.active_device_id.as_deref() == Some(dev.id.as_str());
                    let is_sel = snap.selected_device_id.as_deref() == Some(dev.id.as_str());
                    let is_def = snap.config.default_device_id.as_deref() == Some(dev.id.as_str());
                    let is_hov = hovered == Some(HitTarget::DeviceRow(idx));

                    if is_sel || is_active {
                        fill_rounded(&res.rt, row_rc, 8.0, palette.item_selected_bg);
                        stroke_rounded(&res.rt, row_rc, 8.0, palette.item_selected_border, 1.1);
                    } else if is_hov {
                        fill_rounded(&res.rt, row_rc, 8.0, palette.card_bg_hover);
                    }

                    // Indicator dot
                    let row_dot = D2D_POINT_2F {
                        x: row_rc.left + 14.0,
                        y: row_rc.top + 15.0,
                    };
                    fill_circle(
                        &res.rt,
                        row_dot,
                        4.0,
                        if is_active {
                            palette.ok
                        } else if is_sel {
                            palette.accent
                        } else {
                            palette.text_secondary
                        },
                    );

                    draw_text(
                        &res.rt,
                        &dev.name,
                        if is_sel || is_active {
                            &res.fmt_body_bold
                        } else {
                            &res.fmt_body
                        },
                        rect_f(row_rc.left + 26.0, row_rc.top, row_rc.right - row_rc.left - 108.0, 30.0),
                        palette.text_primary,
                    );

                    let tag = if is_active {
                        "已连接"
                    } else if is_def {
                        "默认设备"
                    } else if is_sel {
                        "已选中"
                    } else {
                        ""
                    };
                    if !tag.is_empty() {
                        draw_text(
                            &res.rt,
                            tag,
                            &res.fmt_small_right,
                            rect_f(row_rc.right - 78.0, row_rc.top, 68.0, 30.0),
                            if is_active {
                                palette.ok
                            } else {
                                palette.accent
                            },
                        );
                    }

                    regions.push(HitRegion {
                        rect: row_rc,
                        target: HitTarget::DeviceRow(idx),
                    });
                }
            }

            // =====================================================================
            // 4. PRIMARY ACTION BUTTONS ROW
            // =====================================================================
            let act_y = dev_y + dev_h + 10.0;
            let act_h = 38.0;
            let act_gap = 12.0;
            let btn_w = (card_w - act_gap) * 0.5;

            let is_busy_or_conn = matches!(
                snap.state,
                ConnectionState::Connected
                    | ConnectionState::Connecting
                    | ConnectionState::Reconnecting
            );
            let connect_label = if is_busy_or_conn {
                "断开当前连接"
            } else {
                "连接选中手机"
            };
            let btn_conn_rc = rect_f(pad, act_y, btn_w, act_h);
            draw_pill_button(
                &res.rt,
                btn_conn_rc,
                connect_label,
                &res.fmt_btn,
                true,
                hovered == Some(HitTarget::ConnectToggle),
                pressed == Some(HitTarget::ConnectToggle),
                &palette,
            );
            regions.push(HitRegion {
                rect: btn_conn_rc,
                target: HitTarget::ConnectToggle,
            });

            let btn_rescue_rc = rect_f(pad + btn_w + act_gap, act_y, btn_w, act_h);
            draw_pill_button(
                &res.rt,
                btn_rescue_rc,
                "声音急救（无声修复）",
                &res.fmt_btn,
                false,
                hovered == Some(HitTarget::AudioRescue),
                pressed == Some(HitTarget::AudioRescue),
                &palette,
            );
            regions.push(HitRegion {
                rect: btn_rescue_rc,
                target: HitTarget::AudioRescue,
            });

            // =====================================================================
            // 5. STABILITY GUARDIAN TOGGLES CARD (2 cols x 3 rows, modern switches!)
            // =====================================================================
            let opt_y = act_y + act_h + 10.0;
            let opt_h = 128.0;
            let opt_rc = rect_f(pad, opt_y, card_w, opt_h);
            draw_glass_card(&res.rt, opt_rc, 14.0, &palette);

            draw_text(
                &res.rt,
                "稳定性优化守护",
                &res.fmt_section,
                rect_f(pad + 14.0, opt_y + 10.0, 220.0, 22.0),
                palette.text_primary,
            );

            let toggles: [(ToggleKind, &str, bool); 6] = [
                (ToggleKind::AutoReconnect, "掉线/失败智能重连", snap.config.auto_reconnect),
                (
                    ToggleKind::AutoRebind,
                    "切耳机自动热修复无声",
                    snap.config.auto_rebind_on_audio_change,
                ),
                (ToggleKind::AutoUnmute, "自动解除意外静音", snap.config.auto_unmute),
                (
                    ToggleKind::AutoConnectStart,
                    "启动自动连默认手机",
                    snap.config.auto_connect_on_start,
                ),
                (ToggleKind::AutoStart, "开机静默托盘自启", is_autostart_enabled()),
                (
                    ToggleKind::MinimizeToTray,
                    "点关闭最小化到托盘",
                    snap.config.minimize_to_tray_on_close,
                ),
            ];

            let col_gap = 12.0;
            let col_w = (card_w - 24.0 - col_gap) * 0.5;
            let row_h = 28.0;
            for (i, (kind, label, checked)) in toggles.iter().enumerate() {
                let col = i % 2;
                let row = i / 2;
                let tx = pad + 12.0 + (col as f32) * (col_w + col_gap);
                let ty = opt_y + 38.0 + (row as f32) * (row_h + 2.0);
                let item_rc = rect_f(tx, ty, col_w, row_h);

                if hovered == Some(HitTarget::Toggle(*kind)) {
                    fill_rounded(&res.rt, item_rc, 7.0, palette.card_bg_hover);
                }

                // Modern rounded pill switch (32x18)
                let sw_x = tx + 6.0;
                let sw_y = ty + (row_h - 18.0) * 0.5;
                let sw_rc = rect_f(sw_x, sw_y, 32.0, 18.0);
                fill_rounded(
                    &res.rt,
                    sw_rc,
                    9.0,
                    if *checked {
                        palette.accent
                    } else {
                        palette.switch_off_bg
                    },
                );
                let knob_cx = if *checked { sw_x + 23.0 } else { sw_x + 9.0 };
                fill_circle(
                    &res.rt,
                    D2D_POINT_2F {
                        x: knob_cx,
                        y: sw_y + 9.0,
                    },
                    6.8,
                    palette.switch_knob,
                );

                draw_text(
                    &res.rt,
                    label,
                    &res.fmt_body,
                    rect_f(sw_x + 40.0, ty, col_w - 48.0, row_h),
                    palette.text_primary,
                );

                regions.push(HitRegion {
                    rect: item_rc,
                    target: HitTarget::Toggle(*kind),
                });
            }

            // =====================================================================
            // 6. QUICK DIAGNOSTICS & SYSTEM TOOLS ROW (4 clean pills)
            // =====================================================================
            let tool_y = opt_y + opt_h + 10.0;
            let tool_h = 32.0;
            let tool_gap = 10.0;
            let tool_w = (card_w - tool_gap * 3.0) / 4.0;
            let tools = [
                (HitTarget::ToolDiag, "蓝牙冲突体检"),
                (HitTarget::ToolSound, "系统声音设置"),
                (HitTarget::ToolBluetooth, "系统蓝牙设置"),
                (HitTarget::ToolRestartSvc, "重启蓝牙服务"),
            ];
            for (i, (target, label)) in tools.iter().enumerate() {
                let bx = pad + (i as f32) * (tool_w + tool_gap);
                let brc = rect_f(bx, tool_y, tool_w, tool_h);
                draw_pill_button(
                    &res.rt,
                    brc,
                    label,
                    &res.fmt_btn_small,
                    false,
                    hovered == Some(*target),
                    pressed == Some(*target),
                    &palette,
                );
                regions.push(HitRegion {
                    rect: brc,
                    target: *target,
                });
            }

            // =====================================================================
            // 7. LIVE DIAGNOSTIC LOG CARD (Scrollable DirectWrite text)
            // =====================================================================
            let log_y = tool_y + tool_h + 10.0;
            let log_h = (CLIENT_H - log_y - 12.0).max(96.0);
            let log_rc = rect_f(pad, log_y, card_w, log_h);
            *self.log_card_rect.borrow_mut() = log_rc;
            draw_glass_card(&res.rt, log_rc, 14.0, &palette);

            draw_text(
                &res.rt,
                "实时运行日志",
                &res.fmt_section,
                rect_f(pad + 14.0, log_y + 8.0, 140.0, 22.0),
                palette.text_primary,
            );
            let log_hint = format!("共 {} 条 · 滚轮翻阅", snap.logs.len());
            draw_text(
                &res.rt,
                &log_hint,
                &res.fmt_small_right,
                rect_f(pad + card_w - 154.0, log_y + 9.0, 140.0, 20.0),
                palette.text_secondary,
            );

            // Render newest-first log lines cleanly without ever overflowing card bounds
            let line_h = 18.0;
            let text_top = log_y + 34.0;
            let visible_lines = (((log_h - 42.0) / line_h).floor() as usize).max(1);
            let total_logs = snap.logs.len();
            let max_log_scroll = total_logs.saturating_sub(visible_lines);
            let start_rev = log_scroll.min(max_log_scroll);

            for (row_idx, line) in snap
                .logs
                .iter()
                .rev()
                .skip(start_rev)
                .take(visible_lines)
                .enumerate()
            {
                let ly = text_top + (row_idx as f32) * line_h;
                let line_clr = if line.contains("失败") || line.contains("严重") || line.contains("超时") {
                    palette.danger
                } else if line.contains("成功") || line.contains("已连接") || line.contains("已自动") {
                    palette.ok
                } else if line.contains("重试") || line.contains("热重建") || line.contains("急救") {
                    palette.warn
                } else {
                    palette.text_secondary
                };
                draw_text(
                    &res.rt,
                    line,
                    &res.fmt_log,
                    rect_f(pad + 14.0, ly, card_w - 28.0, line_h),
                    line_clr,
                );
            }

            let _ = res.rt.EndDraw(None, None);

            // Blit the premultiplied 32-bit ARGB offscreen buffer straight to DWM Acrylic surface!
            let _ = BitBlt(
                paint_hdc,
                0,
                0,
                phys_w,
                phys_h,
                res.mem_dc,
                0,
                0,
                SRCCOPY,
            );
        }
    }
}

unsafe fn draw_glass_card(
    rt: &ID2D1DCRenderTarget,
    rc: D2D_RECT_F,
    radius: f32,
    palette: &ThemePalette,
) {
    fill_rounded(rt, rc, radius, palette.card_bg);
    stroke_rounded(rt, rc, radius, palette.card_border, 1.0);
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_pill_button(
    rt: &ID2D1DCRenderTarget,
    rc: D2D_RECT_F,
    label: &str,
    fmt: &IDWriteTextFormat,
    primary: bool,
    hovered: bool,
    pressed: bool,
    palette: &ThemePalette,
) {
    let bg = if primary {
        if pressed {
            D2D1_COLOR_F {
                a: 0.85,
                ..palette.accent
            }
        } else if hovered {
            palette.accent_hover
        } else {
            palette.accent
        }
    } else if pressed {
        palette.card_bg
    } else if hovered {
        palette.secondary_btn_hover
    } else {
        palette.secondary_btn_bg
    };

    let radius = ((rc.bottom - rc.top) * 0.28).min(11.0);
    fill_rounded(rt, rc, radius, bg);
    if !primary {
        stroke_rounded(rt, rc, radius, palette.card_border, 1.0);
    }

    let text_clr = if primary {
        palette.text_on_accent
    } else {
        palette.text_primary
    };
    let text_rc = D2D_RECT_F {
        left: rc.left + 6.0,
        top: rc.top,
        right: rc.right - 6.0,
        bottom: rc.bottom,
    };
    draw_text(rt, label, fmt, text_rc, text_clr);
}

unsafe fn fill_rounded(
    rt: &ID2D1DCRenderTarget,
    rc: D2D_RECT_F,
    radius: f32,
    color: D2D1_COLOR_F,
) {
    if let Ok(brush) = rt.CreateSolidColorBrush(&color, None) {
        rt.FillRoundedRectangle(&rrect_f(rc, radius), &brush);
    }
}

unsafe fn stroke_rounded(
    rt: &ID2D1DCRenderTarget,
    rc: D2D_RECT_F,
    radius: f32,
    color: D2D1_COLOR_F,
    width: f32,
) {
    if let Ok(brush) = rt.CreateSolidColorBrush(&color, None) {
        rt.DrawRoundedRectangle(&rrect_f(rc, radius), &brush, width, None);
    }
}

unsafe fn fill_circle(
    rt: &ID2D1DCRenderTarget,
    center: D2D_POINT_2F,
    radius: f32,
    color: D2D1_COLOR_F,
) {
    if let Ok(brush) = rt.CreateSolidColorBrush(&color, None) {
        let ell = D2D1_ELLIPSE {
            point: center,
            radiusX: radius,
            radiusY: radius,
        };
        rt.FillEllipse(&ell, &brush);
    }
}

unsafe fn stroke_circle(
    rt: &ID2D1DCRenderTarget,
    center: D2D_POINT_2F,
    radius: f32,
    color: D2D1_COLOR_F,
    width: f32,
) {
    if let Ok(brush) = rt.CreateSolidColorBrush(&color, None) {
        let ell = D2D1_ELLIPSE {
            point: center,
            radiusX: radius,
            radiusY: radius,
        };
        rt.DrawEllipse(&ell, &brush, width, None);
    }
}

unsafe fn draw_text(
    rt: &ID2D1DCRenderTarget,
    text: &str,
    fmt: &IDWriteTextFormat,
    rc: D2D_RECT_F,
    color: D2D1_COLOR_F,
) {
    if let Ok(brush) = rt.CreateSolidColorBrush(&color, None) {
        let wide: Vec<u16> = text.encode_utf16().collect();
        rt.DrawText(&wide, fmt, &rc, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL);
    }
}

fn lparam_to_dip(lparam: LPARAM, dpi: u32) -> (f32, f32) {
    let px = (lparam.0 & 0xFFFF) as i16 as f32;
    let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    let scale = dpi.max(96) as f32 / 96.0;
    (px / scale, py / scale)
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const AppWindow;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let app = &*ptr;

    match msg {
        WM_ERASEBKGND => LRESULT(1),

        WM_APP_STATE_UPDATE => {
            app.sync_tray_and_repaint();
            LRESULT(0)
        }

        WM_DPICHANGED => {
            let new_dpi = (wparam.0 & 0xFFFF) as u32;
            if new_dpi >= 96 {
                *app.dpi.borrow_mut() = new_dpi;
                let suggested = *(lparam.0 as *const RECT);
                let (w, h) = compute_window_outer_size(new_dpi);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    suggested.left,
                    suggested.top,
                    w,
                    h,
                    SWP_NOZORDER,
                );
                app.request_repaint();
            }
            LRESULT(0)
        }

        WM_TIMER => {
            if wparam.0 == TIMER_TRIM_MEM {
                let _ = KillTimer(hwnd, TIMER_TRIM_MEM);
                if !IsWindowVisible(hwnd).as_bool() {
                    trim_working_set();
                }
            } else if wparam.0 == TIMER_VU_METER && IsWindowVisible(hwnd).as_bool() {
                let raw_peak = query_output_peak();
                let mut cur = app.vu_peak.borrow_mut();
                let next = if raw_peak > *cur {
                    raw_peak
                } else {
                    (*cur * 0.72).max(raw_peak)
                };
                let changed = (next - *cur).abs() > 0.005 || (next == 0.0 && *cur > 0.0);
                *cur = if next < 0.004 { 0.0 } else { next };
                drop(cur);
                if changed {
                    app.request_repaint();
                }
            }
            LRESULT(0)
        }

        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            app.paint(hdc);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }

        WM_MOUSEMOVE => {
            if !*app.tracking_mouse.borrow() {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
                *app.tracking_mouse.borrow_mut() = true;
            }
            let (dx, dy) = lparam_to_dip(lparam, *app.dpi.borrow());
            let hit = app.hit_test(dx, dy);
            let prev = *app.hovered.borrow();
            if hit != prev {
                *app.hovered.borrow_mut() = hit;
                let cursor_id = if hit.is_some() { IDC_HAND } else { IDC_ARROW };
                if let Ok(cur) = LoadCursorW(None, cursor_id) {
                    SetCursor(cur);
                }
                app.request_repaint();
            } else if hit.is_some() {
                if let Ok(cur) = LoadCursorW(None, IDC_HAND) {
                    SetCursor(cur);
                }
            }
            LRESULT(0)
        }

        WM_MOUSELEAVE => {
            *app.tracking_mouse.borrow_mut() = false;
            *app.hovered.borrow_mut() = None;
            *app.pressed.borrow_mut() = None;
            app.request_repaint();
            LRESULT(0)
        }

        WM_LBUTTONDOWN => {
            let (dx, dy) = lparam_to_dip(lparam, *app.dpi.borrow());
            *app.pressed.borrow_mut() = app.hit_test(dx, dy);
            app.request_repaint();
            LRESULT(0)
        }

        WM_LBUTTONUP => {
            let (dx, dy) = lparam_to_dip(lparam, *app.dpi.borrow());
            let up_hit = app.hit_test(dx, dy);
            let down_hit = app.pressed.borrow_mut().take();
            if up_hit.is_some() && up_hit == down_hit {
                app.handle_click(up_hit.unwrap(), false);
            } else {
                app.request_repaint();
            }
            LRESULT(0)
        }

        WM_LBUTTONDBLCLK => {
            let (dx, dy) = lparam_to_dip(lparam, *app.dpi.borrow());
            if let Some(hit) = app.hit_test(dx, dy) {
                app.handle_click(hit, true);
            }
            LRESULT(0)
        }

        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let mut pt = windows::Win32::Foundation::POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
            let scale = (*app.dpi.borrow()).max(96) as f32 / 96.0;
            let dx = pt.x as f32 / scale;
            let dy = pt.y as f32 / scale;

            let snap = app.controller.snapshot();
            if pt_in_rect(dx, dy, *app.device_card_rect.borrow()) {
                let max_sc = snap.devices.len().saturating_sub(2);
                let mut sc = app.device_scroll.borrow_mut();
                if delta < 0 {
                    *sc = (*sc + 1).min(max_sc);
                } else {
                    *sc = sc.saturating_sub(1);
                }
                drop(sc);
                app.request_repaint();
            } else if pt_in_rect(dx, dy, *app.log_card_rect.borrow()) {
                let max_sc = snap.logs.len().saturating_sub(4);
                let mut sc = app.log_scroll.borrow_mut();
                if delta < 0 {
                    *sc = (*sc + 2).min(max_sc);
                } else {
                    *sc = sc.saturating_sub(2);
                }
                drop(sc);
                app.request_repaint();
            }
            LRESULT(0)
        }

        WM_APP_TRAY => {
            let event = (lparam.0 & 0xFFFF) as u32;
            match event {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                    if IsWindowVisible(hwnd).as_bool() {
                        app.hide_to_tray();
                    } else {
                        app.show_window();
                    }
                }
                WM_RBUTTONUP => {
                    let snap = app.controller.snapshot();
                    if let Some(tray) = app.tray.borrow().as_ref() {
                        tray.show_context_menu(&snap);
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }

        WM_SIZE => {
            if wparam.0 == 1 {
                app.hide_to_tray();
            }
            LRESULT(0)
        }

        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            match id {
                CMD_TRAY_SHOW => app.show_window(),
                CMD_TRAY_CONNECT_TOGGLE => app.connect_or_disconnect(),
                CMD_TRAY_RESCUE => app.controller.send(BtCommand::ForceRescue),
                CMD_TRAY_DIAGNOSTICS => app.show_diagnostics_dialog(),
                CMD_TRAY_TOGGLE_AUTORECONNECT => app.handle_toggle(ToggleKind::AutoReconnect),
                CMD_TRAY_TOGGLE_AUTOREBIND => app.handle_toggle(ToggleKind::AutoRebind),
                CMD_TRAY_TOGGLE_AUTOSTART => app.handle_toggle(ToggleKind::AutoStart),
                CMD_TRAY_TOGGLE_STARTMENU => {
                    let enable = !has_start_menu_shortcut();
                    match set_start_menu_shortcut(enable) {
                        Ok(()) => {
                            let msg = if enable {
                                "已成功添加到 Windows 开始菜单！现在可以直接按 Win 键搜索 BlueAudioLink 或固定到开始屏幕/任务栏。\n（如果以后移动了程序位置，再次运行会自动更新快捷方式）"
                            } else {
                                "已从 Windows 开始菜单移除 BlueAudioLink 快捷方式。"
                            };
                            app.show_info("开始菜单快捷方式", msg);
                        }
                        Err(err) => app.show_info("操作失败", &err),
                    }
                }
                CMD_TRAY_TOGGLE_DESKTOP => {
                    let enable = !has_desktop_shortcut();
                    match set_desktop_shortcut(enable) {
                        Ok(()) => {
                            let msg = if enable {
                                "已在桌面创建 BlueAudioLink 快捷方式！"
                            } else {
                                "已移除桌面上的 BlueAudioLink 快捷方式。"
                            };
                            app.show_info("桌面快捷方式", msg);
                        }
                        Err(err) => app.show_info("操作失败", &err),
                    }
                }
                CMD_TRAY_EXIT => {
                    *app.quitting.borrow_mut() = true;
                    let _ = DestroyWindow(hwnd);
                }
                other if other >= CMD_TRAY_DEVICE_BASE && other < CMD_TRAY_DEVICE_BASE + 32 => {
                    let idx = other - CMD_TRAY_DEVICE_BASE;
                    let snap = app.controller.snapshot();
                    if let Some(dev) = snap.devices.get(idx) {
                        app.controller.send(BtCommand::Connect {
                            device_id: dev.id.clone(),
                            device_name: dev.name.clone(),
                        });
                    }
                }
                other
                    if other >= CMD_TRAY_THEME_BASE
                        && other < CMD_TRAY_THEME_BASE + ThemeId::ALL.len() =>
                {
                    let idx = other - CMD_TRAY_THEME_BASE;
                    app.set_theme(ThemeId::ALL[idx]);
                }
                _ => {}
            }
            LRESULT(0)
        }

        WM_CLOSE => {
            let minimize_to_tray = app.controller.snapshot().config.minimize_to_tray_on_close;
            if minimize_to_tray && !*app.quitting.borrow() {
                app.hide_to_tray();
                LRESULT(0)
            } else {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
        }

        WM_DESTROY => {
            let _ = KillTimer(hwnd, TIMER_VU_METER);
            let _ = KillTimer(hwnd, TIMER_TRIM_MEM);
            *app.render.borrow_mut() = None;
            *app.tray.borrow_mut() = None;
            PostQuitMessage(0);
            LRESULT(0)
        }

        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
