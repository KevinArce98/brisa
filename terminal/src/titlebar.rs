use winit::window::{Window, WindowAttributes};

#[cfg(target_os = "macos")]
pub fn configure(attributes: WindowAttributes) -> WindowAttributes {
    use winit::platform::macos::WindowAttributesExtMacOS;
    attributes.with_titlebar_transparent(true).with_fullsize_content_view(true).with_title_hidden(true)
}

/// A see-through window on Windows must not keep a GDI redirection surface:
/// that surface is white, sits under the GPU content, and is what the
/// translucent background used to blend with instead of the desktop.
///
/// winit registers its window class without an icon, so the title bar and the
/// taskbar showed the generic one; both take the icon build.rs embeds (resource 1).
#[cfg(windows)]
pub fn configure(attributes: WindowAttributes) -> WindowAttributes {
    use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
    use winit::window::Icon;
    let transparent = attributes.transparent;
    let icon = |size: Option<u32>| Icon::from_resource(1, size.map(|side| winit::dpi::PhysicalSize::new(side, side))).ok();
    attributes
        .with_no_redirection_bitmap(transparent)
        .with_window_icon(icon(None))
        .with_taskbar_icon(icon(Some(256)))
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn configure(attributes: WindowAttributes) -> WindowAttributes {
    attributes
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn activation(attributes: WindowAttributes, token: Option<String>) -> WindowAttributes {
    use winit::platform::startup_notify::WindowAttributesExtStartupNotify;
    match token {
        Some(token) => attributes.with_activation_token(winit::window::ActivationToken::from_raw(token)),
        None => attributes,
    }
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
pub fn activation(attributes: WindowAttributes, _token: Option<String>) -> WindowAttributes {
    attributes
}

#[cfg(target_os = "macos")]
pub fn height(window: &Window) -> f32 {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;
    use objc2_foundation::NSRect;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    const FALLBACK_POINTS: f32 = 28.0;
    let scale = window.scale_factor() as f32;
    let points = (|| {
        let handle = window.window_handle().ok()?;
        let RawWindowHandle::AppKit(appkit) = handle.as_raw() else { return None };
        let view = unsafe { &*(appkit.ns_view.as_ptr() as *const AnyObject) };
        let ns_window: Option<&AnyObject> = unsafe { msg_send![view, window] };
        let ns_window = ns_window?;
        let frame: NSRect = unsafe { msg_send![ns_window, frame] };
        let layout: NSRect = unsafe { msg_send![ns_window, contentLayoutRect] };
        Some((frame.size.height - layout.size.height).max(0.0) as f32)
    })()
    .unwrap_or(FALLBACK_POINTS);
    (points * scale).round()
}

/// Paints the native Windows title bar with the terminal's own colors so it does
/// not sit on top of the theme as a foreign strip, and, for a see-through window,
/// asks DWM for the Windows 11 acrylic backdrop (winit's blur uses the old
/// DwmEnableBlurBehindWindow, which Windows 10/11 no longer blurs). Older Windows
/// ignores the attributes it does not know.
#[cfg(windows)]
pub fn style(window: &Window, theme: &crate::config::Theme, transparent: bool) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    const DWMWA_CAPTION_COLOR: u32 = 35;
    const DWMWA_TEXT_COLOR: u32 = 36;
    const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
    const DWMSBT_NONE: u32 = 1;
    const DWMSBT_TRANSIENTWINDOW: u32 = 3;
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(hwnd: isize, attribute: u32, value: *const core::ffi::c_void, size: u32) -> i32;
    }

    let Ok(handle) = window.window_handle() else { return };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else { return };
    let hwnd = win32.hwnd.get();
    let colorref = |rgb: crate::config::Rgb| u32::from(rgb.r) | u32::from(rgb.g) << 8 | u32::from(rgb.b) << 16;
    let set = |attribute: u32, value: u32| unsafe {
        DwmSetWindowAttribute(hwnd, attribute, (&value as *const u32).cast(), std::mem::size_of::<u32>() as u32);
    };
    set(DWMWA_CAPTION_COLOR, colorref(theme.background));
    set(DWMWA_TEXT_COLOR, colorref(theme.foreground));
    set(DWMWA_SYSTEMBACKDROP_TYPE, if transparent { DWMSBT_TRANSIENTWINDOW } else { DWMSBT_NONE });
}

#[cfg(not(windows))]
pub fn style(_window: &Window, _theme: &crate::config::Theme, _transparent: bool) {}

#[cfg(not(target_os = "macos"))]
pub fn height(_window: &Window) -> f32 {
    0.0
}

#[cfg(target_os = "macos")]
pub fn work_area(at_pointer: bool) -> Option<(f64, f64, f64, f64)> {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2_foundation::{NSPoint, NSRect};

    let class = AnyClass::get(c"NSScreen")?;
    let screens: Option<&AnyObject> = unsafe { msg_send![class, screens] };
    let screens = screens?;
    let count: usize = unsafe { msg_send![screens, count] };
    let primary: Option<&AnyObject> = unsafe { msg_send![screens, firstObject] };
    let primary_frame: NSRect = unsafe { msg_send![primary?, frame] };
    let mut chosen: Option<&AnyObject> = unsafe { msg_send![class, mainScreen] };
    if at_pointer {
        let event = AnyClass::get(c"NSEvent")?;
        let pointer: NSPoint = unsafe { msg_send![event, mouseLocation] };
        for index in 0..count {
            let screen: &AnyObject = unsafe { msg_send![screens, objectAtIndex: index] };
            let frame: NSRect = unsafe { msg_send![screen, frame] };
            let inside = pointer.x >= frame.origin.x
                && pointer.x < frame.origin.x + frame.size.width
                && pointer.y >= frame.origin.y
                && pointer.y < frame.origin.y + frame.size.height;
            if inside {
                chosen = Some(screen);
                break;
            }
        }
    }
    let visible: NSRect = unsafe { msg_send![chosen?, visibleFrame] };
    let top = primary_frame.size.height - (visible.origin.y + visible.size.height);
    Some((visible.origin.x, top, visible.size.width, visible.size.height))
}

#[cfg(windows)]
pub fn work_area(at_pointer: bool) -> Option<(f64, f64, f64, f64)> {
    #[repr(C)]
    #[derive(Default)]
    struct Area {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    #[derive(Default)]
    struct MonitorInfo {
        size: u32,
        monitor: Area,
        work: Area,
        flags: u32,
    }
    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MonitorFromPoint(point: Point, flags: u32) -> isize;
        fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfo) -> i32;
    }
    #[link(name = "shcore")]
    unsafe extern "system" {
        fn GetDpiForMonitor(monitor: isize, kind: u32, x: *mut u32, y: *mut u32) -> i32;
    }
    const MONITOR_DEFAULTTOPRIMARY: u32 = 1;
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    let (point, flags) = match pointer_position().filter(|_| at_pointer) {
        Some((x, y)) => (Point { x: x as i32, y: y as i32 }, MONITOR_DEFAULTTONEAREST),
        None => (Point { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY),
    };
    let monitor = unsafe { MonitorFromPoint(point, flags) };
    let mut info = MonitorInfo { size: std::mem::size_of::<MonitorInfo>() as u32, ..MonitorInfo::default() };
    if monitor == 0 || unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
        return None;
    }
    let (mut dpi_x, mut dpi_y) = (96, 96);
    let scale = if unsafe { GetDpiForMonitor(monitor, 0, &mut dpi_x, &mut dpi_y) } == 0 { dpi_x as f64 / 96.0 } else { 1.0 };
    let work = info.work;
    Some((
        work.left as f64 / scale,
        work.top as f64 / scale,
        (work.right - work.left) as f64 / scale,
        (work.bottom - work.top) as f64 / scale,
    ))
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn work_area(_at_pointer: bool) -> Option<(f64, f64, f64, f64)> {
    None
}

#[cfg(target_os = "macos")]
pub fn pointer_position() -> Option<(f64, f64)> {
    None
}

#[cfg(windows)]
pub fn pointer_position() -> Option<(f64, f64)> {
    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetCursorPos(point: *mut Point) -> i32;
    }
    let mut point = Point { x: 0, y: 0 };
    (unsafe { GetCursorPos(&mut point) } != 0).then_some((point.x as f64, point.y as f64))
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn pointer_position() -> Option<(f64, f64)> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::ConnectionExt;
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return None;
    }
    let (connection, screen) = x11rb::connect(None).ok()?;
    let root = connection.setup().roots.get(screen)?.root;
    let pointer = connection.query_pointer(root).ok()?.reply().ok()?;
    Some((pointer.root_x as f64, pointer.root_y as f64))
}
