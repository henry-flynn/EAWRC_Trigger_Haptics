use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

pub const GAME_INPUT_KIND_GAMEPAD: u32 = 0x0004_0000;
pub const GAME_INPUT_DEVICE_CONNECTED: u32 = 0x0000_0001;
pub const GAME_INPUT_BLOCKING_ENUMERATION: i32 = 2;

pub const GAME_INPUT_RUMBLE_LOW_FREQ: u32 = 0x1;
pub const GAME_INPUT_RUMBLE_HIGH_FREQ: u32 = 0x2;
pub const GAME_INPUT_RUMBLE_LEFT_TRIGGER: u32 = 0x4;
pub const GAME_INPUT_RUMBLE_RIGHT_TRIGGER: u32 = 0x8;

pub const GAME_INPUT_DEFAULT_FOCUS_POLICY: u32 = 0x0;
pub const GAME_INPUT_ENABLE_BACKGROUND_INPUT_V2: u32 = 0x40;

type HRESULT = i32;
type GameInputCreateFn = unsafe extern "system" fn(*mut *mut IGameInput) -> HRESULT;
type GameInputDeviceCallbackFn = unsafe extern "system" fn(
    callback_token: u64,
    context: *mut c_void,
    device: *mut IGameInputDevice,
    timestamp: u64,
    current_status: u32,
    previous_status: u32,
);

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct GameInputRumbleParams {
    pub low_frequency: f32,
    pub high_frequency: f32,
    pub left_trigger: f32,
    pub right_trigger: f32,
}

/// Matches offsets 0..112 of `GameInputDeviceInfo` from Windows SDK 10.0.26100.0 `GameInput.h`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct GameInputDeviceInfoHead {
    pub info_size: u32,
    pub vendor_id: u16,
    pub product_id: u16,
    pub revision_number: u16,
    pub interface_number: u8,
    pub collection_number: u8,
    pub usage_page: u16,
    pub usage_id: u16,
    pub hw_version: [u16; 4],
    pub fw_version: [u16; 4],
    pub device_id: [u8; 32],
    pub device_root_id: [u8; 32],
    pub device_family: i32,
    pub capabilities: u32,
    pub supported_input: u32,
    pub supported_rumble_motors: u32,
}

#[repr(C)]
pub struct IGameInput {
    pub vtbl: *const IGameInputVtbl,
}

#[repr(C)]
pub struct IGameInputVtbl {
    // IUnknown (0..=2)
    pub query_interface:
        unsafe extern "system" fn(*mut IGameInput, *const c_void, *mut *mut c_void) -> HRESULT,
    pub add_ref: unsafe extern "system" fn(*mut IGameInput) -> u32,
    pub release: unsafe extern "system" fn(*mut IGameInput) -> u32,
    // IGameInput (3..=21) — exact v0 layout from Windows SDK 10.0.26100.0 GameInput.h
    pub get_current_timestamp: unsafe extern "system" fn(*mut IGameInput) -> u64,
    pub get_current_reading: unsafe extern "system" fn(
        *mut IGameInput,
        u32,
        *mut IGameInputDevice,
        *mut *mut c_void,
    ) -> HRESULT,
    pub get_next_reading: unsafe extern "system" fn(
        *mut IGameInput,
        *mut c_void,
        u32,
        *mut IGameInputDevice,
        *mut *mut c_void,
    ) -> HRESULT,
    pub get_previous_reading: unsafe extern "system" fn(
        *mut IGameInput,
        *mut c_void,
        u32,
        *mut IGameInputDevice,
        *mut *mut c_void,
    ) -> HRESULT,
    pub get_temporal_reading: unsafe extern "system" fn(
        *mut IGameInput,
        u64,
        *mut IGameInputDevice,
        *mut *mut c_void,
    ) -> HRESULT,
    pub register_reading_callback: unsafe extern "system" fn(
        *mut IGameInput,
        *mut IGameInputDevice,
        u32,
        f32,
        *mut c_void,
        *const c_void,
        *mut u64,
    ) -> HRESULT,
    pub register_device_callback: unsafe extern "system" fn(
        *mut IGameInput,
        *mut IGameInputDevice,
        u32,
        u32,
        i32,
        *mut c_void,
        GameInputDeviceCallbackFn,
        *mut u64,
    ) -> HRESULT,
    pub register_system_button_callback: unsafe extern "system" fn(
        *mut IGameInput,
        *mut IGameInputDevice,
        u32,
        *mut c_void,
        *const c_void,
        *mut u64,
    ) -> HRESULT,
    pub register_keyboard_layout_callback: unsafe extern "system" fn(
        *mut IGameInput,
        *mut IGameInputDevice,
        *mut c_void,
        *const c_void,
        *mut u64,
    ) -> HRESULT,
    pub stop_callback: unsafe extern "system" fn(*mut IGameInput, u64),
    pub unregister_callback: unsafe extern "system" fn(*mut IGameInput, u64, u64) -> bool,
    pub create_dispatcher: unsafe extern "system" fn(*mut IGameInput, *mut *mut c_void) -> HRESULT,
    pub create_aggregate_device:
        unsafe extern "system" fn(*mut IGameInput, u32, *mut *mut IGameInputDevice) -> HRESULT,
    pub find_device_from_id: unsafe extern "system" fn(
        *mut IGameInput,
        *const c_void,
        *mut *mut IGameInputDevice,
    ) -> HRESULT,
    pub find_device_from_object: unsafe extern "system" fn(
        *mut IGameInput,
        *mut c_void,
        *mut *mut IGameInputDevice,
    ) -> HRESULT,
    pub find_device_from_platform_handle:
        unsafe extern "system" fn(*mut IGameInput, *mut c_void, *mut *mut IGameInputDevice) -> HRESULT,
    pub find_device_from_platform_string:
        unsafe extern "system" fn(*mut IGameInput, *const u16, *mut *mut IGameInputDevice) -> HRESULT,
    pub enable_oem_device_support:
        unsafe extern "system" fn(*mut IGameInput, u16, u16, u8, u8) -> HRESULT,
    pub set_focus_policy: unsafe extern "system" fn(*mut IGameInput, u32),
}

#[repr(C)]
pub struct IGameInputDevice {
    pub vtbl: *const IGameInputDeviceVtbl,
}

#[repr(C)]
pub struct IGameInputDeviceVtbl {
    // IUnknown (0..=2)
    pub query_interface:
        unsafe extern "system" fn(*mut IGameInputDevice, *const c_void, *mut *mut c_void) -> HRESULT,
    pub add_ref: unsafe extern "system" fn(*mut IGameInputDevice) -> u32,
    pub release: unsafe extern "system" fn(*mut IGameInputDevice) -> u32,
    // IGameInputDevice (3..=10)
    pub get_device_info:
        unsafe extern "system" fn(*mut IGameInputDevice) -> *const GameInputDeviceInfoHead,
    pub get_device_status: unsafe extern "system" fn(*mut IGameInputDevice) -> u32,
    pub get_battery_state: unsafe extern "system" fn(*mut IGameInputDevice, *mut c_void),
    pub create_force_feedback_effect: unsafe extern "system" fn(
        *mut IGameInputDevice,
        u32,
        *const c_void,
        *mut *mut c_void,
    ) -> HRESULT,
    pub is_force_feedback_motor_powered_on:
        unsafe extern "system" fn(*mut IGameInputDevice, u32) -> bool,
    pub set_force_feedback_motor_gain: unsafe extern "system" fn(*mut IGameInputDevice, u32, f32),
    pub set_haptic_motor_state:
        unsafe extern "system" fn(*mut IGameInputDevice, u32, *const c_void) -> HRESULT,
    pub set_rumble_state:
        unsafe extern "system" fn(*mut IGameInputDevice, *const GameInputRumbleParams),
}

#[derive(Debug, Clone)]
pub struct DeviceSummary {
    pub vendor_id: u16,
    pub product_id: u16,
    pub revision: u16,
    pub device_family: i32,
    pub supported_rumble_motors: u32,
}

impl DeviceSummary {
    pub fn family_name(&self) -> &'static str {
        match self.device_family {
            -1 => "Virtual",
            0 => "Aggregate",
            1 => "XboxOne/Series (GIP)",
            2 => "Xbox360",
            3 => "HID",
            4 => "I8042",
            _ => "Unknown",
        }
    }

    pub fn supports_impulse_triggers(&self) -> bool {
        let mask = GAME_INPUT_RUMBLE_LEFT_TRIGGER | GAME_INPUT_RUMBLE_RIGHT_TRIGGER;
        (self.supported_rumble_motors & mask) == mask
    }

    pub fn rumble_motors_str(&self) -> String {
        let mut parts = Vec::new();
        if self.supported_rumble_motors & GAME_INPUT_RUMBLE_LOW_FREQ != 0 {
            parts.push("LowFreq");
        }
        if self.supported_rumble_motors & GAME_INPUT_RUMBLE_HIGH_FREQ != 0 {
            parts.push("HighFreq");
        }
        if self.supported_rumble_motors & GAME_INPUT_RUMBLE_LEFT_TRIGGER != 0 {
            parts.push("LeftTrigger");
        }
        if self.supported_rumble_motors & GAME_INPUT_RUMBLE_RIGHT_TRIGGER != 0 {
            parts.push("RightTrigger");
        }
        if parts.is_empty() {
            "None".to_string()
        } else {
            parts.join(" | ")
        }
    }

    pub fn short_label(&self) -> String {
        format!(
            "VID=0x{:04X} PID=0x{:04X} ({})",
            self.vendor_id,
            self.product_id,
            self.family_name()
        )
    }
}

pub struct GameInputCtx {
    module: HMODULE,
    raw: *mut IGameInput,
}

impl GameInputCtx {
    pub fn new() -> Result<Self, String> {
        let dll_wide: Vec<u16> = "GameInput.dll\0".encode_utf16().collect();
        let module = unsafe { LoadLibraryW(dll_wide.as_ptr()) };
        if module.is_null() {
            return Err("LoadLibraryW(GameInput.dll) returned null".to_string());
        }

        let proc = unsafe { GetProcAddress(module, b"GameInputCreate\0".as_ptr()) };
        let Some(proc_addr) = proc else {
            unsafe {
                let _ = FreeLibrary(module);
            }
            return Err("GetProcAddress(GameInputCreate) returned null".to_string());
        };

        let create_fn: GameInputCreateFn = unsafe { std::mem::transmute(proc_addr) };
        let mut raw: *mut IGameInput = null_mut();
        let hr = unsafe { create_fn(&mut raw) };
        if hr < 0 || raw.is_null() {
            unsafe {
                let _ = FreeLibrary(module);
            }
            return Err(format!("GameInputCreate failed: 0x{:08X}", hr as u32));
        }

        Ok(Self { module, raw })
    }

    pub fn set_focus_policy(&self, policy: u32) {
        unsafe {
            ((*(*self.raw).vtbl).set_focus_policy)(self.raw, policy);
        }
    }

    pub fn enumerate_gamepads(&self) -> Result<Vec<GameInputDevice>, String> {
        let mut devices: Vec<*mut IGameInputDevice> = Vec::new();
        let mut token: u64 = 0;

        let hr = unsafe {
            ((*(*self.raw).vtbl).register_device_callback)(
                self.raw,
                null_mut(),
                GAME_INPUT_KIND_GAMEPAD,
                GAME_INPUT_DEVICE_CONNECTED,
                GAME_INPUT_BLOCKING_ENUMERATION,
                (&mut devices as *mut Vec<*mut IGameInputDevice>).cast(),
                on_device_callback,
                &mut token,
            )
        };

        if token != 0 {
            unsafe {
                ((*(*self.raw).vtbl).unregister_callback)(self.raw, token, 5_000_000);
            }
        }

        if hr < 0 {
            for dev in devices {
                unsafe {
                    ((*(*dev).vtbl).release)(dev);
                }
            }
            return Err(format!(
                "RegisterDeviceCallback failed: 0x{:08X}",
                hr as u32
            ));
        }

        Ok(devices
            .into_iter()
            .map(|raw| GameInputDevice { raw })
            .collect())
    }
}

impl Drop for GameInputCtx {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe {
                ((*(*self.raw).vtbl).release)(self.raw);
            }
            self.raw = null_mut();
        }
        if !self.module.is_null() {
            unsafe {
                let _ = FreeLibrary(self.module);
            }
            self.module = null_mut();
        }
    }
}

unsafe extern "system" fn on_device_callback(
    _callback_token: u64,
    context: *mut c_void,
    device: *mut IGameInputDevice,
    _timestamp: u64,
    current_status: u32,
    _previous_status: u32,
) {
    if context.is_null() || device.is_null() {
        return;
    }
    if current_status & GAME_INPUT_DEVICE_CONNECTED == 0 {
        return;
    }
    let list = &mut *(context as *mut Vec<*mut IGameInputDevice>);
    if !list.contains(&device) {
        ((*(*device).vtbl).add_ref)(device);
        list.push(device);
    }
}

pub struct GameInputDevice {
    raw: *mut IGameInputDevice,
}

impl GameInputDevice {
    pub fn info(&self) -> Option<DeviceSummary> {
        let ptr = unsafe { ((*(*self.raw).vtbl).get_device_info)(self.raw) };
        if ptr.is_null() {
            return None;
        }
        let head = unsafe { *ptr };
        Some(DeviceSummary {
            vendor_id: head.vendor_id,
            product_id: head.product_id,
            revision: head.revision_number,
            device_family: head.device_family,
            supported_rumble_motors: head.supported_rumble_motors,
        })
    }

    pub fn status(&self) -> u32 {
        unsafe { ((*(*self.raw).vtbl).get_device_status)(self.raw) }
    }

    pub fn is_connected(&self) -> bool {
        (self.status() & GAME_INPUT_DEVICE_CONNECTED) != 0
    }

    pub fn set_rumble(&self, low: f32, high: f32, left_trigger: f32, right_trigger: f32) {
        let params = GameInputRumbleParams {
            low_frequency: low.clamp(0.0, 1.0),
            high_frequency: high.clamp(0.0, 1.0),
            left_trigger: left_trigger.clamp(0.0, 1.0),
            right_trigger: right_trigger.clamp(0.0, 1.0),
        };
        unsafe {
            ((*(*self.raw).vtbl).set_rumble_state)(self.raw, &params);
        }
    }

    pub fn stop(&self) {
        unsafe {
            ((*(*self.raw).vtbl).set_rumble_state)(self.raw, null());
        }
    }
}

impl Drop for GameInputDevice {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            self.stop();
            unsafe {
                ((*(*self.raw).vtbl).release)(self.raw);
            }
            self.raw = null_mut();
        }
    }
}

/// RAII guard for Windows multimedia timer resolution (`timeBeginPeriod` / `timeEndPeriod`).
pub struct HighResTimerGuard {
    period_ms: u32,
}

impl HighResTimerGuard {
    pub fn new(period_ms: u32) -> Self {
        unsafe {
            timeBeginPeriod(period_ms);
        }
        Self { period_ms }
    }
}

impl Drop for HighResTimerGuard {
    fn drop(&mut self) {
        unsafe {
            timeEndPeriod(self.period_ms);
        }
    }
}
