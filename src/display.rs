//! The refresh rate of the display the window is on, for mpv's display sync: knowing it, mpv
//! times every frame to the display's vsync (and interpolates), instead of guessing.

/// Refresh rate in Hz of the display under `point` (logical, top-left origin), if the system
/// says. Variable-rate displays may report 0, which counts as unknown.
pub fn refresh_rate(point: Option<(f64, f64)>) -> Option<f64> {
    imp::refresh_rate(point).filter(|hz| (20.0..=500.0).contains(hz))
}

#[cfg(target_os = "macos")]
mod imp {
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGMainDisplayID() -> u32;
        fn CGGetDisplaysWithPoint(point: CGPoint, max: u32, displays: *mut u32, count: *mut u32) -> i32;
        fn CGDisplayCopyDisplayMode(display: u32) -> *mut c_void;
        fn CGDisplayModeGetRefreshRate(mode: *mut c_void) -> f64;
        fn CGDisplayModeRelease(mode: *mut c_void);
    }

    pub fn refresh_rate(point: Option<(f64, f64)>) -> Option<f64> {
        unsafe {
            let mut id = CGMainDisplayID();
            if let Some((x, y)) = point {
                let (mut d, mut n) = (0u32, 0u32);
                if CGGetDisplaysWithPoint(CGPoint { x, y }, 1, &mut d, &mut n) == 0 && n > 0 {
                    id = d;
                }
            }
            let mode = CGDisplayCopyDisplayMode(id);
            if mode.is_null() {
                return None;
            }
            let hz = CGDisplayModeGetRefreshRate(mode);
            CGDisplayModeRelease(mode);
            Some(hz)
        }
    }
}

#[cfg(windows)]
mod imp {
    const ENUM_CURRENT_SETTINGS: u32 = 0xFFFF_FFFF;
    // DEVMODEW: 220 bytes, dmSize at 68, dmDisplayFrequency at 184
    #[link(name = "user32")]
    extern "system" {
        fn EnumDisplaySettingsW(device: *const u16, mode: u32, devmode: *mut u8) -> i32;
    }

    pub fn refresh_rate(_point: Option<(f64, f64)>) -> Option<f64> {
        let mut dm = [0u8; 220];
        dm[68..70].copy_from_slice(&220u16.to_le_bytes());
        if unsafe { EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, dm.as_mut_ptr()) } == 0 {
            return None;
        }
        let hz = u32::from_le_bytes([dm[184], dm[185], dm[186], dm[187]]);
        // 0 and 1 mean "the hardware default"
        (hz > 1).then_some(hz as f64)
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    pub fn refresh_rate(_point: Option<(f64, f64)>) -> Option<f64> {
        None
    }
}
