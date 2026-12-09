use winit::window::{Window, WindowAttributes};

#[cfg(target_os = "macos")]
pub fn configure(attributes: WindowAttributes) -> WindowAttributes {
    use winit::platform::macos::WindowAttributesExtMacOS;
    attributes.with_titlebar_transparent(true).with_fullsize_content_view(true).with_title_hidden(true)
}

#[cfg(not(target_os = "macos"))]
pub fn configure(attributes: WindowAttributes) -> WindowAttributes {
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

#[cfg(not(target_os = "macos"))]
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
