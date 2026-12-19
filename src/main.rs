#![windows_subsystem = "windows"]

use eawrc_trigger_haptics::config::{
    FullTakeoverProfile, HapticsConfig, OutputMode, TriggerOverlayProfile,
};
use eawrc_trigger_haptics::runtime::{resolve_log_path, RuntimeController, RuntimeSnapshot};
use eawrc_trigger_haptics::telemetry::ea_wrc_setup::install_wrc_telemetry;
use eawrc_trigger_haptics::telemetry::SurfaceType;
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    COLOR_WINDOW, CreateFontW, DeleteObject, GetSysColorBrush, HBRUSH, HDC, HFONT, HGDIOBJ,
    InvalidateRect, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, SetProcessWorkingSetSize,
};
use windows_sys::Win32::UI::Controls::{
    BST_CHECKED, BST_UNCHECKED, ICC_BAR_CLASSES, ICC_STANDARD_CLASSES, ICC_TAB_CLASSES,
    INITCOMMONCONTROLSEX, InitCommonControlsEx, NMHDR, TBM_SETPOS, TBM_SETRANGEMAX,
    TBM_SETRANGEMIN, TBM_SETTICFREQ, TBS_AUTOTICKS, TBS_HORZ, TCIF_TEXT, TCITEMW, TCM_ADJUSTRECT,
    TCM_GETCURSEL, TCM_INSERTITEMW, TCN_SELCHANGE, TRACKBAR_CLASSW, WC_TABCONTROLW,
};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, AppendMenuW, BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX,
    BS_AUTORADIOBUTTON, BS_GROUPBOX, CS_HREDRAW,
    CS_VREDRAW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, FindWindowW, GA_ROOT, GWLP_USERDATA, GetAncestor,
    GetClientRect, GetCursorPos, GetDlgCtrlID, GetMessageW, GetSystemMetrics, GetWindowLongPtrW,
    HICON, HMENU, IDC_ARROW, IDI_APPLICATION, IMAGE_ICON, KillTimer, LR_DEFAULTCOLOR, LR_SHARED,
    LoadCursorW, LoadIconW, LoadImageW, MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MF_CHECKED,
    MF_SEPARATOR, MF_STRING, MSG, MessageBoxW, PostMessageW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SC_MINIMIZE, SM_CXICON,
    SM_CXSCREEN, SM_CXSMICON, SM_CYICON, SM_CYSCREEN, SM_CYSMICON, SW_HIDE, SW_RESTORE, SW_SHOW,
    SWP_HIDEWINDOW, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SendMessageW, SetForegroundWindow,
    SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, TPM_BOTTOMALIGN,
    TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE, WM_COMMAND,
    WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_ENDSESSION, WM_HSCROLL,
    WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NOTIFY, WM_NULL, WM_QUERYENDSESSION, WM_RBUTTONUP,
    WM_SETFONT, WM_SETICON, WM_SYSCOMMAND, WM_TIMER, WM_USER, WNDCLASSEXW, WS_CAPTION, WS_CHILD,
    WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_GROUP, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
    WS_TABSTOP, WS_VISIBLE,
};

const HWND_TOP: HWND = null_mut();
const HWND_BOTTOM: HWND = 1isize as HWND;

const TBM_GETPOS: u32 = WM_USER;
const ICON_BIG: usize = 1;
const ICON_SMALL: usize = 0;
const SS_LEFT: u32 = 0;
const SS_CENTER: u32 = 1;
const SS_RIGHT: u32 = 2;
const SS_PATHELLIPSIS: u32 = 0x0000_8000;
const BS_PUSHBUTTON: u32 = 0;

const APP_TITLE: &str = "EA WRC Trigger Haptics";
const MAIN_CLASS_NAME: &str = "SimTriggerHapticsGuiMainClass";
const PANEL_CLASS_NAME: &str = "SimTriggerHapticsGuiPanelClass";
const MUTEX_NAME: &str = "Local\\sim-trigger-haptics-gui-v1";
const WAKEUP_MSG_NAME: &str = "SimTriggerHapticsGuiWakeup";
const TASKBAR_CREATED_MSG_NAME: &str = "TaskbarCreated";

const WM_APP_TRAY: u32 = WM_APP + 10;
const TRAY_ICON_ID: u32 = 1;
const UI_TIMER_ID: usize = 1;
const UI_TIMER_MS: u32 = 100;
const FOOTER_TIMER_ID: usize = 2;

// Control IDs
const IDC_TAB: i32 = 100;
const IDC_MODE_DISABLED: i32 = 101;
const IDC_MODE_OVERLAY: i32 = 102;
const IDC_MODE_TAKEOVER: i32 = 103;
const IDC_BTN_SAVE: i32 = 110;
const IDC_BTN_RESET: i32 = 111;
const IDC_BTN_TRAY: i32 = 112;
const IDC_CHK_LOG: i32 = 113;
const IDC_BTN_SETUP_WRC: i32 = 114;

// Overlay profile sliders (200..=206)
const IDC_OV_MASTER: i32 = 200;
const IDC_OV_LT: i32 = 201;
const IDC_OV_RT: i32 = 202;
const IDC_OV_REV: i32 = 203;
const IDC_OV_REDLINE: i32 = 204;
const IDC_OV_SHIFT: i32 = 205;
const IDC_OV_IMPACT: i32 = 206;

// Full takeover profile sliders (300..=309)
const IDC_FT_MASTER: i32 = 300;
const IDC_FT_LT: i32 = 301;
const IDC_FT_RT: i32 = 302;
const IDC_FT_LOW: i32 = 303;
const IDC_FT_HIGH: i32 = 304;
const IDC_FT_ROAD: i32 = 305;
const IDC_FT_REV: i32 = 306;
const IDC_FT_IMPACT: i32 = 307;
const IDC_FT_OBSTACLE: i32 = 308;
const IDC_FT_SCRAPE: i32 = 309;

// Tray menu commands
const IDM_TRAY_SHOW: u32 = 500;
const IDM_TRAY_DISABLED: u32 = 501;
const IDM_TRAY_OVERLAY: u32 = 502;
const IDM_TRAY_TAKEOVER: u32 = 503;
const IDM_TRAY_EXIT: u32 = 504;

const ABOUT_TEXT: &str = "\
本项目遵循 GNU AGPL-3.0 开源许可证发布。\r\n\
\r\n\
本工具完全基于遥测数据，不读取、不修改、不注入任何游戏进程内存。\r\n\
\r\n\
本项目代码完全由 Google Antigravity 构建，本人一行代码也没写，如果给你 OS 干炸了或者游戏封号了请详询 Google。\r\n\
\r\n\
本人职业不是开发，不会经常维护 github 项目，所以如果您有 PR 的需求，请自行 fork 之后发布，感谢您对本项目感兴趣。\r\n\
\r\n\
根据 GNU AGPL-3.0 协议，任何对本项目的修改、二次分发或通过网络提供的衍生版本，均须以相同许可证完整公开源代码；本软件按“现状”提供，不附带任何明示或暗示的担保。";

#[derive(Clone, Copy)]
struct SliderRow {
    slider: HWND,
    value_label: HWND,
}

#[derive(Clone, Copy)]
struct SliderSpec {
    id: i32,
    label: &'static str,
    min: i32,
    max: i32,
    tic_freq: i32,
}

const OVERLAY_SLIDERS: [SliderSpec; 7] = [
    SliderSpec { id: IDC_OV_MASTER, label: "总扳机强度", min: 0, max: 200, tic_freq: 25 },
    SliderSpec { id: IDC_OV_LT, label: "左扳机刹车/ABS 增益", min: 0, max: 200, tic_freq: 25 },
    SliderSpec { id: IDC_OV_RT, label: "右扳机油门/打滑 增益", min: 0, max: 200, tic_freq: 25 },
    SliderSpec { id: IDC_OV_REV, label: "红线区脉冲强度", min: 0, max: 150, tic_freq: 25 },
    SliderSpec { id: IDC_OV_REDLINE, label: "红线起震转速比例", min: 70, max: 98, tic_freq: 5 },
    SliderSpec { id: IDC_OV_SHIFT, label: "升挡顿挫脉冲倍率", min: 0, max: 200, tic_freq: 25 },
    SliderSpec { id: IDC_OV_IMPACT, label: "落地/重撞扳机反馈", min: 0, max: 200, tic_freq: 25 },
];

const TAKEOVER_SLIDERS: [SliderSpec; 10] = [
    SliderSpec { id: IDC_FT_MASTER, label: "总振动强度", min: 0, max: 200, tic_freq: 25 },
    SliderSpec { id: IDC_FT_LT, label: "左扳机刹车/ABS 倍率", min: 0, max: 200, tic_freq: 25 },
    SliderSpec { id: IDC_FT_RT, label: "右扳机油门/打滑 倍率", min: 0, max: 200, tic_freq: 25 },
    SliderSpec { id: IDC_FT_LOW, label: "左握把低频/颠簸增益", min: 0, max: 200, tic_freq: 25 },
    SliderSpec { id: IDC_FT_HIGH, label: "右握把高频/路感增益", min: 0, max: 200, tic_freq: 25 },
    SliderSpec { id: IDC_FT_ROAD, label: "三路面纹理颗粒倍率", min: 0, max: 200, tic_freq: 25 },
    SliderSpec { id: IDC_FT_REV, label: "红线区伴震强度", min: 0, max: 150, tic_freq: 25 },
    SliderSpec { id: IDC_FT_IMPACT, label: "碰撞/飞坡落地冲击", min: 0, max: 200, tic_freq: 25 },
    SliderSpec { id: IDC_FT_OBSTACLE, label: "路边障碍物碾压增益", min: 0, max: 200, tic_freq: 25 },
    SliderSpec { id: IDC_FT_SCRAPE, label: "蹭墙刮擦反馈增益", min: 0, max: 200, tic_freq: 25 },
];

struct UiFonts {
    normal: HFONT,
    bold: HFONT,
    title: HFONT,
    hint: HFONT,
}

impl UiFonts {
    unsafe fn create(dpi: u32) -> Self {
        let pt = |p: i32| -((p * dpi as i32) / 72);
        let face = to_wide("Microsoft YaHei UI");
        let make = |height: i32, weight: u32| -> HFONT {
            CreateFontW(
                height,
                0,
                0,
                0,
                weight as i32,
                0,
                0,
                0,
                1, // DEFAULT_CHARSET
                0, // OUT_DEFAULT_PRECIS
                0, // CLIP_DEFAULT_PRECIS
                5, // CLEARTYPE_QUALITY
                0, // DEFAULT_PITCH | FF_DONTCARE
                face.as_ptr(),
            )
        };
        Self {
            normal: make(pt(9), 400),
            bold: make(pt(9), 600),
            title: make(pt(13), 700),
            hint: make(pt(8), 400),
        }
    }

    unsafe fn destroy(&mut self) {
        for f in [self.normal, self.bold, self.title, self.hint] {
            if !f.is_null() {
                DeleteObject(f as HGDIOBJ);
            }
        }
        self.normal = null_mut();
        self.bold = null_mut();
        self.title = null_mut();
        self.hint = null_mut();
    }
}

struct AppState {
    config_path: PathBuf,
    config: HapticsConfig,
    config_dirty: bool,
    runtime: RuntimeController,
    syncing_ui: bool,
    really_exiting: bool,
    tray_added: bool,
    msg_wakeup: u32,
    msg_taskbar_created: u32,
    icon: HICON,
    fonts: UiFonts,
    bg_brush: HBRUSH,
    dpi: u32,

    hwnd: HWND,
    tab: HWND,
    tab0_panel: HWND,
    tab1_panel: HWND,

    radio_disabled: HWND,
    radio_overlay: HWND,
    radio_takeover: HWND,
    mode_hint: HWND,

    lbl_device: HWND,
    lbl_telemetry: HWND,
    last_device_text: String,
    last_telemetry_text: String,

    panel_disabled: HWND,
    panel_overlay: HWND,
    panel_takeover: HWND,

    overlay_rows: [SliderRow; 7],
    takeover_rows: [SliderRow; 10],

    chk_log: HWND,
    footer_label: HWND,
}

impl AppState {
    fn mode(&self) -> OutputMode {
        self.config.output.mode
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn resolve_config_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("config.toml")))
        .unwrap_or_else(|| PathBuf::from("config.toml"))
}

fn default_footer_text(state: &AppState) -> String {
    format!("配置文件：{}", state.config_path.display())
}

fn mode_display_name(mode: OutputMode) -> &'static str {
    match mode {
        OutputMode::Disabled => "不介入模式",
        OutputMode::TriggerOverlay => "仅限扳机反馈 + 游戏原生振动",
        OutputMode::FullTakeover => "全面接管振动模式",
    }
}

fn mode_hint_text(mode: OutputMode) -> &'static str {
    match mode {
        OutputMode::Disabled => "已释放手柄振动控制，后台引擎完全休眠（0% 资源占用）。",
        OutputMode::TriggerOverlay => "提示：请保持 EA WRC 游戏内原生振动开启，本模式仅叠加 LT/RT 脉冲扳机。",
        OutputMode::FullTakeover => "警告：全面接管模式必须在 EA WRC 游戏设置中关闭原生振动（Vibration and Feedback = Off）！",
    }
}

fn surface_zh(surface: SurfaceType) -> &'static str {
    match surface {
        SurfaceType::Asphalt => "柏油",
        SurfaceType::Gravel => "砂石",
        SurfaceType::Snow => "雪地",
        SurfaceType::Unknown => "未知",
    }
}

fn gear_text(gear: i8) -> String {
    match gear {
        -1 => "R".to_string(),
        0 => "N".to_string(),
        g => g.to_string(),
    }
}

fn pct_str(pos: i32) -> String {
    format!("{pos}%")
}

fn gain_str(pos: i32) -> String {
    format!("{:.2}", pos as f32 / 100.0)
}

fn fmt_slider_val(id: i32, pos: i32) -> String {
    match id {
        IDC_OV_REV | IDC_OV_IMPACT | IDC_FT_LOW | IDC_FT_HIGH | IDC_FT_REV | IDC_FT_IMPACT
        | IDC_FT_OBSTACLE | IDC_FT_SCRAPE => gain_str(pos),
        _ => pct_str(pos),
    }
}

unsafe fn set_text(hwnd: HWND, text: &str) {
    let w = to_wide(text);
    SetWindowTextW(hwnd, w.as_ptr());
}

unsafe fn set_font(hwnd: HWND, font: HFONT) {
    SendMessageW(hwnd, WM_SETFONT, font as WPARAM, 1);
}

unsafe fn make_control(
    class_name: &str,
    text: &str,
    style: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    parent: HWND,
    id: i32,
    hinstance: HINSTANCE,
    font: HFONT,
) -> HWND {
    let cls = to_wide(class_name);
    let txt = to_wide(text);
    let hwnd = CreateWindowExW(
        0,
        cls.as_ptr(),
        txt.as_ptr(),
        WS_CHILD | WS_VISIBLE | style,
        x,
        y,
        w,
        h,
        parent,
        id as isize as HMENU,
        hinstance,
        null(),
    );
    if !hwnd.is_null() && !font.is_null() {
        set_font(hwnd, font);
    }
    hwnd
}

unsafe fn make_static_wide(
    class_ptr: *const u16,
    style: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    parent: HWND,
    id: i32,
    hinstance: HINSTANCE,
) -> HWND {
    CreateWindowExW(
        0,
        class_ptr,
        null(),
        WS_CHILD | WS_VISIBLE | style,
        x,
        y,
        w,
        h,
        parent,
        id as isize as HMENU,
        hinstance,
        null(),
    )
}

unsafe fn load_app_icons(hinstance: HINSTANCE) -> (HICON, HICON) {
    let flags = LR_DEFAULTCOLOR | LR_SHARED;
    let res_id = 1usize as *const u16;
    let big = LoadImageW(
        hinstance,
        res_id,
        IMAGE_ICON,
        GetSystemMetrics(SM_CXICON),
        GetSystemMetrics(SM_CYICON),
        flags,
    ) as HICON;
    let small = LoadImageW(
        hinstance,
        res_id,
        IMAGE_ICON,
        GetSystemMetrics(SM_CXSMICON),
        GetSystemMetrics(SM_CYSMICON),
        flags,
    ) as HICON;
    let fallback = LoadIconW(null_mut(), IDI_APPLICATION);
    (
        if big.is_null() { fallback } else { big },
        if small.is_null() { fallback } else { small },
    )
}

unsafe fn build_notify_icon_data(state: &AppState) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = state.hwnd;
    nid.uID = TRAY_ICON_ID;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_APP_TRAY;
    nid.hIcon = state.icon;
    let tip = format!("EA WRC Trigger Haptics | {}", mode_display_name(state.mode()));
    let tip_w: Vec<u16> = tip.encode_utf16().collect();
    let max_len = nid.szTip.len() - 1;
    let copy_len = tip_w.len().min(max_len);
    nid.szTip[..copy_len].copy_from_slice(&tip_w[..copy_len]);
    nid.szTip[copy_len] = 0;
    nid
}

unsafe fn add_tray_icon(state: &mut AppState) {
    let nid = build_notify_icon_data(state);
    if Shell_NotifyIconW(NIM_ADD, &nid) != 0 {
        state.tray_added = true;
    }
}

unsafe fn update_tray_tooltip(state: &AppState) {
    if !state.tray_added {
        return;
    }
    let nid = build_notify_icon_data(state);
    Shell_NotifyIconW(NIM_MODIFY, &nid);
}

unsafe fn remove_tray_icon(state: &mut AppState) {
    if state.tray_added {
        let mut nid: NOTIFYICONDATAW = zeroed();
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = state.hwnd;
        nid.uID = TRAY_ICON_ID;
        Shell_NotifyIconW(NIM_DELETE, &nid);
        state.tray_added = false;
    }
}

unsafe fn hide_to_tray(state: &mut AppState) {
    KillTimer(state.hwnd, UI_TIMER_ID);
    state.runtime.set_gui_visible(false);
    ShowWindow(state.hwnd, SW_HIDE);
    let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
}

unsafe fn show_from_tray(state: &mut AppState) {
    ShowWindow(state.hwnd, SW_SHOW);
    ShowWindow(state.hwnd, SW_RESTORE);
    SetForegroundWindow(state.hwnd);
    state.runtime.set_gui_visible(true);
    SetTimer(state.hwnd, UI_TIMER_ID, UI_TIMER_MS, None);
    let snap = state.runtime.snapshot();
    refresh_status_ui(state, &snap);
}

unsafe fn show_footer_notice(state: &AppState, text: &str) {
    set_text(state.footer_label, text);
    KillTimer(state.hwnd, FOOTER_TIMER_ID);
    SetTimer(state.hwnd, FOOTER_TIMER_ID, 2500, None);
}

unsafe fn show_tray_menu(state: &AppState) {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    let mode = state.mode();
    let add_item = |id: u32, text: &str, checked: bool| {
        let w = to_wide(text);
        let flags = MF_STRING | if checked { MF_CHECKED } else { 0 };
        AppendMenuW(menu, flags, id as usize, w.as_ptr());
    };
    add_item(IDM_TRAY_SHOW, "显示主界面", false);
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    add_item(IDM_TRAY_DISABLED, "不介入模式", mode == OutputMode::Disabled);
    add_item(
        IDM_TRAY_OVERLAY,
        "仅限扳机反馈 + 游戏原生振动",
        mode == OutputMode::TriggerOverlay,
    );
    add_item(
        IDM_TRAY_TAKEOVER,
        "全面接管振动模式",
        mode == OutputMode::FullTakeover,
    );
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    add_item(IDM_TRAY_EXIT, "退出", false);

    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    SetForegroundWindow(state.hwnd);
    TrackPopupMenu(
        menu,
        TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
        pt.x,
        pt.y,
        0,
        state.hwnd,
        null(),
    );
    PostMessageW(state.hwnd, WM_NULL, 0, 0);
    DestroyMenu(menu);
}

unsafe fn sync_mode_ui(state: &mut AppState) {
    let mode = state.mode();
    state.syncing_ui = true;
    SendMessageW(
        state.radio_disabled,
        BM_SETCHECK,
        if mode == OutputMode::Disabled { BST_CHECKED } else { BST_UNCHECKED } as WPARAM,
        0,
    );
    SendMessageW(
        state.radio_overlay,
        BM_SETCHECK,
        if mode == OutputMode::TriggerOverlay { BST_CHECKED } else { BST_UNCHECKED } as WPARAM,
        0,
    );
    SendMessageW(
        state.radio_takeover,
        BM_SETCHECK,
        if mode == OutputMode::FullTakeover { BST_CHECKED } else { BST_UNCHECKED } as WPARAM,
        0,
    );
    state.syncing_ui = false;

    set_font(
        state.mode_hint,
        if matches!(mode, OutputMode::TriggerOverlay | OutputMode::FullTakeover) {
            state.fonts.bold
        } else {
            state.fonts.hint
        },
    );
    set_text(state.mode_hint, mode_hint_text(mode));
    InvalidateRect(state.mode_hint, null(), 1);
    for (m, panel) in [
        (OutputMode::Disabled, state.panel_disabled),
        (OutputMode::TriggerOverlay, state.panel_overlay),
        (OutputMode::FullTakeover, state.panel_takeover),
    ] {
        if m == mode {
            SetWindowPos(
                panel,
                HWND_TOP,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
        } else {
            ShowWindow(panel, SW_HIDE);
        }
    }
}

unsafe fn set_slider(row: SliderRow, id: i32, value: f32, scale: f32, min: i32, max: i32) {
    let pos = (value * scale).round().clamp(min as f32, max as f32) as i32;
    SendMessageW(row.slider, TBM_SETPOS, 1, pos as LPARAM);
    set_text(row.value_label, &fmt_slider_val(id, pos));
}

unsafe fn sync_sliders_from_config(state: &mut AppState) {
    state.syncing_ui = true;
    let ov = &state.config.profiles.trigger_overlay;
    set_slider(state.overlay_rows[0], IDC_OV_MASTER, ov.master_gain, 100.0, 0, 200);
    set_slider(state.overlay_rows[1], IDC_OV_LT, ov.lt_scale, 100.0, 0, 200);
    set_slider(state.overlay_rows[2], IDC_OV_RT, ov.rt_scale, 100.0, 0, 200);
    set_slider(state.overlay_rows[3], IDC_OV_REV, ov.engine_rev_gain, 100.0, 0, 150);
    set_slider(state.overlay_rows[4], IDC_OV_REDLINE, ov.redline_rpm_ratio, 100.0, 70, 98);
    set_slider(state.overlay_rows[5], IDC_OV_SHIFT, ov.shift_pulse_scale, 100.0, 0, 200);
    set_slider(state.overlay_rows[6], IDC_OV_IMPACT, ov.trigger_impact_gain, 100.0, 0, 200);

    let ft = &state.config.profiles.full_takeover;
    set_slider(state.takeover_rows[0], IDC_FT_MASTER, ft.master_gain, 100.0, 0, 200);
    set_slider(state.takeover_rows[1], IDC_FT_LT, ft.lt_scale, 100.0, 0, 200);
    set_slider(state.takeover_rows[2], IDC_FT_RT, ft.rt_scale, 100.0, 0, 200);
    set_slider(state.takeover_rows[3], IDC_FT_LOW, ft.grip_low_gain, 100.0, 0, 200);
    set_slider(state.takeover_rows[4], IDC_FT_HIGH, ft.grip_high_gain, 100.0, 0, 200);
    set_slider(state.takeover_rows[5], IDC_FT_ROAD, ft.road_texture_scale, 100.0, 0, 200);
    set_slider(state.takeover_rows[6], IDC_FT_REV, ft.engine_rev_gain, 100.0, 0, 150);
    set_slider(state.takeover_rows[7], IDC_FT_IMPACT, ft.impact_gain, 100.0, 0, 200);
    set_slider(state.takeover_rows[8], IDC_FT_OBSTACLE, ft.roadside_obstacle_gain, 100.0, 0, 200);
    set_slider(state.takeover_rows[9], IDC_FT_SCRAPE, ft.wall_scrape_gain, 100.0, 0, 200);
    state.syncing_ui = false;
}

unsafe fn set_mode(state: &mut AppState, new_mode: OutputMode) {
    if state.config.output.mode == new_mode {
        sync_mode_ui(state);
        return;
    }
    state.config.output.mode = new_mode;
    state.runtime.update_config(state.config.clone());
    sync_mode_ui(state);
    update_tray_tooltip(state);
    let save_res = state.config.save_to_file(&state.config_path);
    match save_res {
        Ok(()) => state.config_dirty = false,
        Err(err) => {
            show_footer_notice(state, &format!("模式已切换，但保存失败：{err}"));
        }
    }
    let snap = state.runtime.snapshot();
    refresh_status_ui(state, &snap);
}

unsafe fn handle_slider_scroll(state: &mut AppState, slider_hwnd: HWND) {
    if state.syncing_ui || slider_hwnd.is_null() {
        return;
    }
    let id = GetDlgCtrlID(slider_hwnd);
    let pos = SendMessageW(slider_hwnd, TBM_GETPOS, 0, 0) as i32;
    let val = pos as f32 / 100.0;

    let label_hwnd: HWND;
    match id {
        IDC_OV_MASTER => {
            state.config.profiles.trigger_overlay.master_gain = val;
            label_hwnd = state.overlay_rows[0].value_label;
        }
        IDC_OV_LT => {
            state.config.profiles.trigger_overlay.lt_scale = val;
            label_hwnd = state.overlay_rows[1].value_label;
        }
        IDC_OV_RT => {
            state.config.profiles.trigger_overlay.rt_scale = val;
            label_hwnd = state.overlay_rows[2].value_label;
        }
        IDC_OV_REV => {
            state.config.profiles.trigger_overlay.engine_rev_gain = val;
            label_hwnd = state.overlay_rows[3].value_label;
        }
        IDC_OV_REDLINE => {
            state.config.profiles.trigger_overlay.redline_rpm_ratio = val;
            label_hwnd = state.overlay_rows[4].value_label;
        }
        IDC_OV_SHIFT => {
            state.config.profiles.trigger_overlay.shift_pulse_scale = val;
            label_hwnd = state.overlay_rows[5].value_label;
        }
        IDC_OV_IMPACT => {
            state.config.profiles.trigger_overlay.trigger_impact_gain = val;
            label_hwnd = state.overlay_rows[6].value_label;
        }
        IDC_FT_MASTER => {
            state.config.profiles.full_takeover.master_gain = val;
            label_hwnd = state.takeover_rows[0].value_label;
        }
        IDC_FT_LT => {
            state.config.profiles.full_takeover.lt_scale = val;
            label_hwnd = state.takeover_rows[1].value_label;
        }
        IDC_FT_RT => {
            state.config.profiles.full_takeover.rt_scale = val;
            label_hwnd = state.takeover_rows[2].value_label;
        }
        IDC_FT_LOW => {
            state.config.profiles.full_takeover.grip_low_gain = val;
            label_hwnd = state.takeover_rows[3].value_label;
        }
        IDC_FT_HIGH => {
            state.config.profiles.full_takeover.grip_high_gain = val;
            label_hwnd = state.takeover_rows[4].value_label;
        }
        IDC_FT_ROAD => {
            state.config.profiles.full_takeover.road_texture_scale = val;
            label_hwnd = state.takeover_rows[5].value_label;
        }
        IDC_FT_REV => {
            state.config.profiles.full_takeover.engine_rev_gain = val;
            label_hwnd = state.takeover_rows[6].value_label;
        }
        IDC_FT_IMPACT => {
            state.config.profiles.full_takeover.impact_gain = val;
            label_hwnd = state.takeover_rows[7].value_label;
        }
        IDC_FT_OBSTACLE => {
            state.config.profiles.full_takeover.roadside_obstacle_gain = val;
            label_hwnd = state.takeover_rows[8].value_label;
        }
        IDC_FT_SCRAPE => {
            state.config.profiles.full_takeover.wall_scrape_gain = val;
            label_hwnd = state.takeover_rows[9].value_label;
        }
        _ => return,
    }

    if !label_hwnd.is_null() {
        set_text(label_hwnd, &fmt_slider_val(id, pos));
    }
    state.config_dirty = true;
    state.runtime.update_config(state.config.clone());
}

unsafe fn refresh_status_ui(state: &mut AppState, snap: &RuntimeSnapshot) {
    let device_text = if snap.mode == OutputMode::Disabled {
        "手柄：不介入（已释放振动控制）".to_string()
    } else if let Some(err) = snap.last_error.as_deref() {
        format!("手柄：异常（{err}）")
    } else if snap.device_connected {
        let trig = if snap.device_impulse_triggers {
            "支持脉冲扳机"
        } else {
            "未报告脉冲扳机"
        };
        format!("手柄：已连接 {} · {}", snap.device_label, trig)
    } else {
        "手柄：未连接（等待热插拔自动重连）".to_string()
    };
    if state.last_device_text != device_text {
        set_text(state.lbl_device, &device_text);
        state.last_device_text = device_text;
    }

    let telemetry_text = if snap.mode == OutputMode::Disabled {
        "遥测：已暂停监听（后台线程休眠中）".to_string()
    } else if snap.watchdog_active {
        format!("遥测：等待游戏数据（UDP {}）", snap.bind_addr)
    } else {
        let rpm_pct = if snap.max_rpm > 1.0 {
            ((snap.rpm / snap.max_rpm) * 100.0).round().clamp(0.0, 100.0) as i32
        } else {
            0
        };
        format!(
            "遥测：{} | {:.0} km/h | {} 挡 | RPM {}%",
            surface_zh(snap.surface),
            snap.speed_kmh,
            gear_text(snap.gear),
            rpm_pct
        )
    };
    if state.last_telemetry_text != telemetry_text {
        set_text(state.lbl_telemetry, &telemetry_text);
        state.last_telemetry_text = telemetry_text;
    }
}

unsafe fn perform_exit(state: &mut AppState) {
    if state.really_exiting {
        return;
    }
    state.really_exiting = true;
    KillTimer(state.hwnd, UI_TIMER_ID);
    KillTimer(state.hwnd, FOOTER_TIMER_ID);
    if state.config_dirty {
        let _ = state.config.save_to_file(&state.config_path);
        state.config_dirty = false;
    }
    remove_tray_icon(state);
    state.runtime.shutdown();
    DestroyWindow(state.hwnd);
}

unsafe fn build_slider_rows<const N: usize>(
    panel: HWND,
    group_title: &str,
    specs: &[SliderSpec; N],
    width: i32,
    height: i32,
    hinstance: HINSTANCE,
    font: HFONT,
    s: &dyn Fn(i32) -> i32,
) -> [SliderRow; N] {
    let gb = make_control(
        "BUTTON",
        group_title,
        BS_GROUPBOX as u32,
        0,
        0,
        width,
        height,
        panel,
        0,
        hinstance,
        font,
    );
    SetWindowPos(gb, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);

    let mut rows = [SliderRow {
        slider: null_mut(),
        value_label: null_mut(),
    }; N];

    let row_step = s(28);
    let top_y = s(24);
    let label_x = s(14);
    let label_w = s(160);
    let slider_x = s(178);
    let slider_w = width - s(248);
    let val_x = slider_x + slider_w + s(8);
    let val_w = s(48);

    for (i, spec) in specs.iter().enumerate() {
        let y = top_y + (i as i32) * row_step;
        make_control(
            "STATIC",
            spec.label,
            SS_LEFT,
            label_x,
            y + s(3),
            label_w,
            s(20),
            panel,
            0,
            hinstance,
            font,
        );
        let slider = make_static_wide(
            TRACKBAR_CLASSW,
            TBS_HORZ | TBS_AUTOTICKS | WS_TABSTOP,
            slider_x,
            y,
            slider_w,
            s(24),
            panel,
            spec.id,
            hinstance,
        );
        SendMessageW(slider, TBM_SETRANGEMIN, 0, spec.min as LPARAM);
        SendMessageW(slider, TBM_SETRANGEMAX, 1, spec.max as LPARAM);
        SendMessageW(slider, TBM_SETTICFREQ, spec.tic_freq as WPARAM, 0);

        let value_label = make_control(
            "STATIC",
            "",
            SS_RIGHT,
            val_x,
            y + s(3),
            val_w,
            s(20),
            panel,
            0,
            hinstance,
            font,
        );
        rows[i] = SliderRow {
            slider,
            value_label,
        };
    }

    rows
}

unsafe fn create_panel(
    parent: HWND,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    hinstance: HINSTANCE,
    visible: bool,
) -> HWND {
    let cls = to_wide(PANEL_CLASS_NAME);
    let style = WS_CHILD | WS_CLIPSIBLINGS | if visible { WS_VISIBLE } else { 0 };
    CreateWindowExW(
        0,
        cls.as_ptr(),
        null(),
        style,
        x,
        y,
        w,
        h,
        parent,
        null_mut(),
        hinstance,
        null(),
    )
}

unsafe fn init_ui(state: &mut AppState, hinstance: HINSTANCE) {
    let dpi = state.dpi;
    let s = |px: i32| (px * dpi as i32 + 48) / 96;

    let mut client = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    GetClientRect(state.hwnd, &mut client);
    let cw = client.right - client.left;
    let ch = client.bottom - client.top;

    // Main TabControl
    let tab_margin = s(10);
    state.tab = make_static_wide(
        WC_TABCONTROLW,
        WS_CLIPSIBLINGS,
        tab_margin,
        tab_margin,
        cw - tab_margin * 2,
        ch - tab_margin * 2,
        state.hwnd,
        IDC_TAB,
        hinstance,
    );
    set_font(state.tab, state.fonts.normal);

    let tab0_text = to_wide("主控与参数");
    let mut item0: TCITEMW = zeroed();
    item0.mask = TCIF_TEXT;
    item0.pszText = tab0_text.as_ptr() as *mut u16;
    SendMessageW(state.tab, TCM_INSERTITEMW, 0, &item0 as *const TCITEMW as LPARAM);

    let tab1_text = to_wide("关于");
    let mut item1: TCITEMW = zeroed();
    item1.mask = TCIF_TEXT;
    item1.pszText = tab1_text.as_ptr() as *mut u16;
    SendMessageW(state.tab, TCM_INSERTITEMW, 1, &item1 as *const TCITEMW as LPARAM);

    let mut content = RECT {
        left: tab_margin,
        top: tab_margin,
        right: cw - tab_margin,
        bottom: ch - tab_margin,
    };
    SendMessageW(state.tab, TCM_ADJUSTRECT, 0, &mut content as *mut RECT as LPARAM);
    let px = content.left + s(8);
    let py = content.top + s(8);
    let pw = content.right - content.left - s(16);
    let ph = content.bottom - content.top - s(16);

    state.tab0_panel = create_panel(state.hwnd, px, py, pw, ph, hinstance, true);
    state.tab1_panel = create_panel(state.hwnd, px, py, pw, ph, hinstance, false);
    SetWindowPos(state.tab, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
    SetWindowPos(
        state.tab0_panel,
        HWND_TOP,
        px,
        py,
        pw,
        ph,
        SWP_SHOWWINDOW,
    );
    SetWindowPos(
        state.tab1_panel,
        HWND_TOP,
        px,
        py,
        pw,
        ph,
        SWP_HIDEWINDOW,
    );

    // ===== Tab 0: 主控与参数 =====
    let mut cy = 0;

    // Group 1: 工作模式
    let mode_h = s(96);
    let gb_mode = make_control(
        "BUTTON",
        "工作模式",
        BS_GROUPBOX as u32,
        0,
        cy,
        pw,
        mode_h,
        state.tab0_panel,
        0,
        hinstance,
        state.fonts.bold,
    );
    SetWindowPos(gb_mode, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
    state.radio_disabled = make_control(
        "BUTTON",
        "不介入模式",
        BS_AUTORADIOBUTTON as u32 | WS_GROUP | WS_TABSTOP,
        s(14),
        cy + s(24),
        s(106),
        s(22),
        state.tab0_panel,
        IDC_MODE_DISABLED,
        hinstance,
        state.fonts.normal,
    );
    state.radio_overlay = make_control(
        "BUTTON",
        "仅限扳机反馈 + 游戏原生振动",
        BS_AUTORADIOBUTTON as u32 | WS_TABSTOP,
        s(124),
        cy + s(24),
        s(224),
        s(22),
        state.tab0_panel,
        IDC_MODE_OVERLAY,
        hinstance,
        state.fonts.normal,
    );
    state.radio_takeover = make_control(
        "BUTTON",
        "全面接管振动模式",
        BS_AUTORADIOBUTTON as u32 | WS_TABSTOP,
        s(354),
        cy + s(24),
        s(144),
        s(22),
        state.tab0_panel,
        IDC_MODE_TAKEOVER,
        hinstance,
        state.fonts.normal,
    );
    state.mode_hint = make_control(
        "STATIC",
        "",
        SS_LEFT,
        s(14),
        cy + s(50),
        pw - s(28),
        s(38),
        state.tab0_panel,
        0,
        hinstance,
        state.fonts.hint,
    );
    cy += mode_h + s(10);

    // Group 2: 实时状态
    let status_h = s(72);
    let gb_status = make_control(
        "BUTTON",
        "实时状态",
        BS_GROUPBOX as u32,
        0,
        cy,
        pw,
        status_h,
        state.tab0_panel,
        0,
        hinstance,
        state.fonts.bold,
    );
    SetWindowPos(gb_status, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
    state.lbl_device = make_control(
        "STATIC",
        "手柄：正在初始化...",
        SS_LEFT,
        s(14),
        cy + s(23),
        pw - s(28),
        s(18),
        state.tab0_panel,
        0,
        hinstance,
        state.fonts.normal,
    );
    state.lbl_telemetry = make_control(
        "STATIC",
        "遥测：等待数据...",
        SS_LEFT,
        s(14),
        cy + s(45),
        pw - s(28),
        s(18),
        state.tab0_panel,
        0,
        hinstance,
        state.fonts.normal,
    );

    cy += status_h + s(10);

    // Group 3: Mode-specific parameters area
    let param_h = s(314);
    state.panel_disabled = create_panel(state.tab0_panel, 0, cy, pw, param_h, hinstance, false);
    let gb_disabled = make_control(
        "BUTTON",
        "独立参数配置",
        BS_GROUPBOX as u32,
        0,
        0,
        pw,
        param_h,
        state.panel_disabled,
        0,
        hinstance,
        state.fonts.bold,
    );
    SetWindowPos(gb_disabled, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
    make_control(
        "STATIC",
        "当前处于「不介入」模式，不干扰游戏原生振动。\r\n后台引擎已完全休眠，系统资源占用已降至最低。",
        SS_CENTER,
        s(24),
        param_h / 2 - s(24),
        pw - s(48),
        s(56),
        state.panel_disabled,
        0,
        hinstance,
        state.fonts.normal,
    );

    state.panel_overlay = create_panel(state.tab0_panel, 0, cy, pw, param_h, hinstance, false);
    state.overlay_rows = build_slider_rows(
        state.panel_overlay,
        "独立参数配置",
        &OVERLAY_SLIDERS,
        pw,
        param_h,
        hinstance,
        state.fonts.normal,
        &s,
    );

    state.panel_takeover = create_panel(state.tab0_panel, 0, cy, pw, param_h, hinstance, false);
    state.takeover_rows = build_slider_rows(
        state.panel_takeover,
        "独立参数配置",
        &TAKEOVER_SLIDERS,
        pw,
        param_h,
        hinstance,
        state.fonts.normal,
        &s,
    );

    cy += param_h + s(12);

    // Bottom buttons row
    let btn_h = s(30);
    let btn_save_w = s(76);
    let btn_reset_w = s(76);
    let btn_wrc_w = s(106);
    let btn_tray_w = s(104);
    let btn_tray_x = pw - btn_tray_w;
    let btn_wrc_x = btn_tray_x - s(8) - btn_wrc_w;
    make_control(
        "BUTTON",
        "保存配置",
        BS_PUSHBUTTON | WS_TABSTOP,
        0,
        cy,
        btn_save_w,
        btn_h,
        state.tab0_panel,
        IDC_BTN_SAVE,
        hinstance,
        state.fonts.normal,
    );
    make_control(
        "BUTTON",
        "恢复默认",
        BS_PUSHBUTTON | WS_TABSTOP,
        s(84),
        cy,
        btn_reset_w,
        btn_h,
        state.tab0_panel,
        IDC_BTN_RESET,
        hinstance,
        state.fonts.normal,
    );
    state.chk_log = make_control(
        "BUTTON",
        "开启日志",
        BS_AUTOCHECKBOX as u32 | WS_TABSTOP,
        s(170),
        cy + s(4),
        s(84),
        s(22),
        state.tab0_panel,
        IDC_CHK_LOG,
        hinstance,
        state.fonts.normal,
    );
    SendMessageW(
        state.chk_log,
        BM_SETCHECK,
        if state.config.logging.enabled {
            BST_CHECKED
        } else {
            BST_UNCHECKED
        } as WPARAM,
        0,
    );
    make_control(
        "BUTTON",
        "配置游戏遥测",
        BS_PUSHBUTTON | WS_TABSTOP,
        btn_wrc_x,
        cy,
        btn_wrc_w,
        btn_h,
        state.tab0_panel,
        IDC_BTN_SETUP_WRC,
        hinstance,
        state.fonts.normal,
    );
    make_control(
        "BUTTON",
        "最小化到托盘",
        BS_PUSHBUTTON | WS_TABSTOP,
        btn_tray_x,
        cy,
        btn_tray_w,
        btn_h,
        state.tab0_panel,
        IDC_BTN_TRAY,
        hinstance,
        state.fonts.normal,
    );

    let footer_text = default_footer_text(state);
    state.footer_label = make_control(
        "STATIC",
        &footer_text,
        SS_LEFT | SS_PATHELLIPSIS,
        s(2),
        cy + btn_h + s(8),
        pw - s(4),
        s(20),
        state.tab0_panel,
        0,
        hinstance,
        state.fonts.hint,
    );

    // ===== Tab 1: 关于 =====
    let about_x = s(32);
    let about_w = pw - s(64);
    let title_h = s(28);
    let ver_h = s(20);
    let body_h = s(270);
    let block_h = title_h + s(6) + ver_h + s(22) + body_h;
    let top_y = ((ph - block_h) / 2).max(s(24));

    make_control(
        "STATIC",
        "EA WRC Trigger Haptics",
        SS_CENTER,
        about_x,
        top_y,
        about_w,
        title_h,
        state.tab1_panel,
        0,
        hinstance,
        state.fonts.title,
    );
    make_control(
        "STATIC",
        concat!("v", env!("CARGO_PKG_VERSION")),
        SS_CENTER,
        about_x,
        top_y + title_h + s(6),
        about_w,
        ver_h,
        state.tab1_panel,
        0,
        hinstance,
        state.fonts.hint,
    );
    make_control(
        "STATIC",
        ABOUT_TEXT,
        SS_CENTER,
        about_x,
        top_y + title_h + s(6) + ver_h + s(22),
        about_w,
        body_h,
        state.tab1_panel,
        0,
        hinstance,
        state.fonts.normal,
    );

    sync_sliders_from_config(state);
    sync_mode_ui(state);
    let snap = state.runtime.snapshot();
    refresh_status_ui(state, &snap);
}

unsafe extern "system" fn panel_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_COMMAND | WM_HSCROLL | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT => {
            let root = GetAncestor(hwnd, GA_ROOT);
            if !root.is_null() {
                return SendMessageW(root, msg, wparam, lparam);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;

    if !state_ptr.is_null() {
        let state = &mut *state_ptr;
        if msg == state.msg_wakeup && msg != 0 {
            show_from_tray(state);
            return 0;
        }
        if msg == state.msg_taskbar_created && msg != 0 {
            state.tray_added = false;
            add_tray_icon(state);
            return 0;
        }
    }

    match msg {
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT => {
            let hdc = wparam as HDC;
            SetBkMode(hdc, TRANSPARENT as i32);
            let is_mode_warning = msg == WM_CTLCOLORSTATIC
                && !state_ptr.is_null()
                && (lparam as HWND) == (&*state_ptr).mode_hint
                && matches!(
                    (&*state_ptr).mode(),
                    OutputMode::TriggerOverlay | OutputMode::FullTakeover
                );
            if is_mode_warning {
                SetTextColor(hdc, 0x001C_1CD2); // RGB(210, 28, 28)
            } else {
                SetTextColor(hdc, 0x0022_2222);
            }
            GetSysColorBrush(COLOR_WINDOW) as LRESULT
        }
        WM_NOTIFY => {
            if !state_ptr.is_null() {
                let state = &mut *state_ptr;
                let nmhdr = &*(lparam as *const NMHDR);
                if nmhdr.hwndFrom == state.tab && nmhdr.code == TCN_SELCHANGE {
                    let sel = SendMessageW(state.tab, TCM_GETCURSEL, 0, 0);
                    let (active, inactive) = if sel == 0 {
                        (state.tab0_panel, state.tab1_panel)
                    } else {
                        (state.tab1_panel, state.tab0_panel)
                    };
                    ShowWindow(inactive, SW_HIDE);
                    SetWindowPos(
                        active,
                        HWND_TOP,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                    );
                    return 0;
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_HSCROLL => {
            if !state_ptr.is_null() {
                let state = &mut *state_ptr;
                handle_slider_scroll(state, lparam as HWND);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_COMMAND => {
            if !state_ptr.is_null() {
                let state = &mut *state_ptr;
                let id = (wparam & 0xFFFF) as i32;
                let uid = id as u32;
                if !state.syncing_ui {
                    match id {
                        IDC_MODE_DISABLED => {
                            set_mode(state, OutputMode::Disabled);
                            return 0;
                        }
                        IDC_MODE_OVERLAY => {
                            set_mode(state, OutputMode::TriggerOverlay);
                            return 0;
                        }
                        IDC_MODE_TAKEOVER => {
                            set_mode(state, OutputMode::FullTakeover);
                            return 0;
                        }
                        IDC_BTN_SAVE => {
                            match state.config.save_to_file(&state.config_path) {
                                Ok(()) => {
                                    state.config_dirty = false;
                                    show_footer_notice(state, "已保存配置到 config.toml。");
                                }
                                Err(err) => {
                                    show_footer_notice(state, &format!("保存失败：{err}"));
                                }
                            }
                            return 0;
                        }
                        IDC_BTN_RESET => {
                            match state.mode() {
                                OutputMode::Disabled => {
                                    show_footer_notice(state, "不介入模式无参数需要重置。");
                                }
                                OutputMode::TriggerOverlay => {
                                    state.config.profiles.trigger_overlay =
                                        TriggerOverlayProfile::default();
                                    sync_sliders_from_config(state);
                                    state.config_dirty = true;
                                    state.runtime.update_config(state.config.clone());
                                    show_footer_notice(state, "已恢复「仅限扳机反馈」默认参数。");
                                }
                                OutputMode::FullTakeover => {
                                    state.config.profiles.full_takeover =
                                        FullTakeoverProfile::default();
                                    sync_sliders_from_config(state);
                                    state.config_dirty = true;
                                    state.runtime.update_config(state.config.clone());
                                    show_footer_notice(state, "已恢复「全面接管」默认参数。");
                                }
                            }
                            return 0;
                        }
                        IDC_CHK_LOG => {
                            let enabled =
                                SendMessageW(state.chk_log, BM_GETCHECK, 0, 0) == BST_CHECKED as isize;
                            state.config.logging.enabled = enabled;
                            state.runtime.update_config(state.config.clone());
                            match state.config.save_to_file(&state.config_path) {
                                Ok(()) => state.config_dirty = false,
                                Err(_) => state.config_dirty = true,
                            }
                            if enabled {
                                let base_dir = state
                                    .config_path
                                    .parent()
                                    .filter(|p| !p.as_os_str().is_empty())
                                    .unwrap_or_else(|| std::path::Path::new("."));
                                let log_str = resolve_log_path(base_dir, &state.config.logging)
                                    .map(|p| p.display().to_string())
                                    .unwrap_or_else(|| "haptics.log".to_string());
                                show_footer_notice(state, &format!("已开启日志：{log_str}"));
                            } else {
                                show_footer_notice(state, "已关闭日志输出。");
                            }
                            return 0;
                        }
                        IDC_BTN_SETUP_WRC => {
                            match install_wrc_telemetry(&state.config.ea_wrc.bind_addr) {
                                Ok(outcome) => {
                                    let mut msg = format!(
                                        "EA Sports WRC 遥测配置已写入：\r\n{}\r\n\r\n• 已更新 udp\\sim_trigger_haptics.json\r\n• 已写入监听地址 {}",
                                        outcome.telemetry_dir.display(),
                                        state.config.ea_wrc.bind_addr
                                    );
                                    if outcome.merged_existing {
                                        msg.push_str("\r\n• 已无损合并现有 config.json，保留其他第三方遥测配置");
                                    }
                                    if outcome.backup_created {
                                        msg.push_str("\r\n• 已创建原始备份 config.backup.json");
                                    }
                                    msg.push_str("\r\n\r\n提示：EA Sports WRC 仅在启动时读取配置，请重启游戏使遥测生效。");
                                    let msg_w = to_wide(&msg);
                                    let title_w = to_wide("配置游戏遥测");
                                    MessageBoxW(
                                        state.hwnd,
                                        msg_w.as_ptr(),
                                        title_w.as_ptr(),
                                        MB_OK | MB_ICONINFORMATION,
                                    );
                                    show_footer_notice(
                                        state,
                                        "已完成 EA WRC 遥测配置，请重启游戏生效。",
                                    );
                                }
                                Err(err) => {
                                    let msg_w = to_wide(&format!("自动配置游戏遥测失败：\r\n{err}"));
                                    let title_w = to_wide("配置游戏遥测失败");
                                    MessageBoxW(
                                        state.hwnd,
                                        msg_w.as_ptr(),
                                        title_w.as_ptr(),
                                        MB_OK | MB_ICONERROR,
                                    );
                                    show_footer_notice(state, "配置游戏遥测失败，请检查权限或路径。");
                                }
                            }
                            return 0;
                        }
                        IDC_BTN_TRAY => {
                            hide_to_tray(state);
                            return 0;
                        }
                        _ => {}
                    }
                    match uid {
                        IDM_TRAY_SHOW => {
                            show_from_tray(state);
                            return 0;
                        }
                        IDM_TRAY_DISABLED => {
                            set_mode(state, OutputMode::Disabled);
                            return 0;
                        }
                        IDM_TRAY_OVERLAY => {
                            set_mode(state, OutputMode::TriggerOverlay);
                            return 0;
                        }
                        IDM_TRAY_TAKEOVER => {
                            set_mode(state, OutputMode::FullTakeover);
                            return 0;
                        }
                        IDM_TRAY_EXIT => {
                            perform_exit(state);
                            return 0;
                        }
                        _ => {}
                    }
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_TIMER => {
            if !state_ptr.is_null() {
                let state = &mut *state_ptr;
                if wparam == UI_TIMER_ID {
                    let snap = state.runtime.snapshot();
                    refresh_status_ui(state, &snap);
                    return 0;
                }
                if wparam == FOOTER_TIMER_ID {
                    KillTimer(hwnd, FOOTER_TIMER_ID);
                    set_text(state.footer_label, &default_footer_text(state));
                    return 0;
                }
            }
            0
        }
        WM_APP_TRAY => {
            if !state_ptr.is_null() {
                let state = &mut *state_ptr;
                let ev = (lparam as u32) & 0xFFFF;
                if ev == WM_LBUTTONUP || ev == WM_LBUTTONDBLCLK {
                    show_from_tray(state);
                } else if ev == WM_RBUTTONUP {
                    show_tray_menu(state);
                }
            }
            0
        }
        WM_SYSCOMMAND => {
            if !state_ptr.is_null() && (wparam & 0xFFF0) == SC_MINIMIZE as usize {
                hide_to_tray(&mut *state_ptr);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            if !state_ptr.is_null() {
                let state = &mut *state_ptr;
                if !state.really_exiting {
                    hide_to_tray(state);
                    return 0;
                }
            }
            DestroyWindow(hwnd);
            0
        }
        WM_QUERYENDSESSION => 1,
        WM_ENDSESSION => {
            if wparam != 0 && !state_ptr.is_null() {
                let state = &mut *state_ptr;
                if state.config_dirty {
                    let _ = state.config.save_to_file(&state.config_path);
                    state.config_dirty = false;
                }
                remove_tray_icon(state);
                state.runtime.shutdown();
            }
            0
        }
        WM_DESTROY => {
            if !state_ptr.is_null() {
                let state = &mut *state_ptr;
                remove_tray_icon(state);
                state.runtime.shutdown();
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let mutex_name = to_wide(MUTEX_NAME);
        let _mutex = CreateMutexW(null(), 1, mutex_name.as_ptr());
        let wakeup_name = to_wide(WAKEUP_MSG_NAME);
        let msg_wakeup = RegisterWindowMessageW(wakeup_name.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let cls = to_wide(MAIN_CLASS_NAME);
            let existing = FindWindowW(cls.as_ptr(), null());
            if !existing.is_null() && msg_wakeup != 0 {
                PostMessageW(existing, msg_wakeup, 0, 0);
            }
            return;
        }

        let icc = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES | ICC_BAR_CLASSES | ICC_TAB_CLASSES,
        };
        InitCommonControlsEx(&icc);

        let hinstance = GetModuleHandleW(null());
        let dpi = GetDpiForSystem().max(96);
        let scale = |px: i32| (px * dpi as i32 + 48) / 96;
        let bg_brush = GetSysColorBrush(COLOR_WINDOW);
        let (big_icon, small_icon) = load_app_icons(hinstance);

        let panel_cls = to_wide(PANEL_CLASS_NAME);
        let panel_wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(panel_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: bg_brush,
            lpszMenuName: null(),
            lpszClassName: panel_cls.as_ptr(),
            hIconSm: null_mut(),
        };
        RegisterClassExW(&panel_wc);

        let main_cls = to_wide(MAIN_CLASS_NAME);
        let main_wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(main_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: big_icon,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: bg_brush,
            lpszMenuName: null(),
            lpszClassName: main_cls.as_ptr(),
            hIconSm: small_icon,
        };
        RegisterClassExW(&main_wc);

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: scale(564),
            bottom: scale(634),
        };
        AdjustWindowRectEx(&mut rect, style, 0, 0);
        let win_w = rect.right - rect.left;
        let win_h = rect.bottom - rect.top;
        let scr_w = GetSystemMetrics(SM_CXSCREEN);
        let scr_h = GetSystemMetrics(SM_CYSCREEN);
        let win_x = ((scr_w - win_w) / 2).max(0);
        let win_y = ((scr_h - win_h) / 2).max(0);

        let title = to_wide(APP_TITLE);
        let hwnd = CreateWindowExW(
            0,
            main_cls.as_ptr(),
            title.as_ptr(),
            style,
            win_x,
            win_y,
            win_w,
            win_h,
            null_mut(),
            null_mut(),
            hinstance,
            null(),
        );
        if hwnd.is_null() {
            return;
        }

        SendMessageW(hwnd, WM_SETICON, ICON_BIG, big_icon as LPARAM);
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL, small_icon as LPARAM);

        let config_path = resolve_config_path();
        if !config_path.exists() {
            let _ = std::fs::write(&config_path, HapticsConfig::default_toml_string());
        }
        let config = HapticsConfig::load_from_file(&config_path).unwrap_or_default();
        let base_dir = config_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        let runtime = RuntimeController::start(config.clone(), base_dir);
        let taskbar_created_name = to_wide(TASKBAR_CREATED_MSG_NAME);
        let msg_taskbar_created = RegisterWindowMessageW(taskbar_created_name.as_ptr());

        let mut state = Box::new(AppState {
            config_path,
            config,
            config_dirty: false,
            runtime,
            syncing_ui: false,
            really_exiting: false,
            tray_added: false,
            msg_wakeup,
            msg_taskbar_created,
            icon: small_icon,
            fonts: UiFonts::create(dpi),
            bg_brush,
            dpi,
            hwnd,
            tab: null_mut(),
            tab0_panel: null_mut(),
            tab1_panel: null_mut(),
            radio_disabled: null_mut(),
            radio_overlay: null_mut(),
            radio_takeover: null_mut(),
            mode_hint: null_mut(),
            lbl_device: null_mut(),
            lbl_telemetry: null_mut(),
            last_device_text: String::new(),
            last_telemetry_text: String::new(),
            panel_disabled: null_mut(),
            panel_overlay: null_mut(),
            panel_takeover: null_mut(),
            overlay_rows: [SliderRow {
                slider: null_mut(),
                value_label: null_mut(),
            }; 7],
            takeover_rows: [SliderRow {
                slider: null_mut(),
                value_label: null_mut(),
            }; 10],
            chk_log: null_mut(),
            footer_label: null_mut(),
        });

        let state_raw = state.as_mut() as *mut AppState;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_raw as isize);

        init_ui(&mut state, hinstance);
        add_tray_icon(&mut state);
        ShowWindow(hwnd, SW_SHOW);
        SetTimer(hwnd, UI_TIMER_ID, UI_TIMER_MS, None);

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        // Clean teardown
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        remove_tray_icon(&mut state);
        state.runtime.shutdown();
        state.fonts.destroy();
        let _ = state.bg_brush;
    }
}
