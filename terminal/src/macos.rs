use std::ffi::{CStr, c_char};
use std::sync::{Mutex, OnceLock};

use objc2::encode::{Encode, Encoding};
use objc2::ffi;
use objc2::msg_send;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::sel;
use objc2_foundation::{NSPoint, NSRect, NSSize};
use winit::event_loop::EventLoopProxy;

use crate::shell_stream::Progress;
use crate::terminal::UserEvent;

static PROXY: OnceLock<Mutex<EventLoopProxy<UserEvent>>> = OnceLock::new();

fn send(event: UserEvent) {
    if let Some(Ok(proxy)) = PROXY.get().map(Mutex::lock) {
        let _ = proxy.send_event(event);
    }
}

fn class(name: &CStr) -> Option<&'static AnyClass> {
    AnyClass::get(name)
}

fn application() -> Option<&'static AnyObject> {
    let class = class(c"NSApplication")?;
    unsafe { msg_send![class, sharedApplication] }
}

fn string(object: *mut AnyObject) -> Option<String> {
    if object.is_null() {
        return None;
    }
    let pointer: *const c_char = unsafe { msg_send![object, UTF8String] };
    (!pointer.is_null()).then(|| unsafe { CStr::from_ptr(pointer) }.to_string_lossy().into_owned())
}

fn url_strings(array: *mut AnyObject) -> Vec<String> {
    if array.is_null() {
        return Vec::new();
    }
    let count: usize = unsafe { msg_send![array, count] };
    (0..count)
        .filter_map(|index| {
            let url: *mut AnyObject = unsafe { msg_send![array, objectAtIndex: index] };
            if url.is_null() {
                return None;
            }
            let text: *mut AnyObject = unsafe { msg_send![url, absoluteString] };
            string(text)
        })
        .collect()
}

extern "C-unwind" fn open_urls(_this: *mut AnyObject, _selector: Sel, _application: *mut AnyObject, urls: *mut AnyObject) {
    let urls = url_strings(urls);
    if !urls.is_empty() {
        send(UserEvent::Open(urls));
    }
}

extern "C-unwind" fn should_reopen(_this: *mut AnyObject, _selector: Sel, _application: *mut AnyObject, visible: Bool) -> Bool {
    if !visible.as_bool() {
        send(UserEvent::Reopen);
    }
    Bool::YES
}

extern "C-unwind" fn open_in_brisa(
    _this: *mut AnyObject,
    _selector: Sel,
    pasteboard: *mut AnyObject,
    _data: *mut AnyObject,
    _error: *mut *mut AnyObject,
) {
    let (Some(url_class), Some(array_class)) = (class(c"NSURL"), class(c"NSArray")) else { return };
    let classes: *mut AnyObject = unsafe { msg_send![array_class, arrayWithObject: url_class] };
    let objects: *mut AnyObject =
        unsafe { msg_send![pasteboard, readObjectsForClasses: classes, options: std::ptr::null_mut::<AnyObject>()] };
    let urls: Vec<String> = url_strings(objects).into_iter().filter(|url| url.starts_with("file://")).collect();
    if !urls.is_empty() {
        send(UserEvent::Open(urls));
    }
}

fn add_method(target: *const AnyClass, selector: Sel, implementation: Imp, types: &str) {
    let types = std::ffi::CString::new(types).unwrap_or_default();
    unsafe {
        ffi::class_addMethod(target as *mut AnyClass, selector, implementation, types.as_ptr());
    }
}

fn types(result: Encoding, arguments: &[Encoding]) -> String {
    let mut text = format!("{result}{}{}", <*mut AnyObject>::ENCODING, Sel::ENCODING);
    for argument in arguments {
        text.push_str(&argument.to_string());
    }
    text
}

pub fn install(proxy: EventLoopProxy<UserEvent>) {
    let _ = PROXY.set(Mutex::new(proxy));
    let Some(application) = application() else { return };
    let delegate: *mut AnyObject = unsafe { msg_send![application, delegate] };
    if !delegate.is_null() {
        let target = unsafe { ffi::object_getClass(delegate) };
        let object = <*mut AnyObject>::ENCODING;
        add_method(
            target,
            sel!(application:openURLs:),
            unsafe { std::mem::transmute::<extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject), Imp>(open_urls) },
            &types(Encoding::Void, &[object.clone(), object.clone()]),
        );
        add_method(
            target,
            sel!(applicationShouldHandleReopen:hasVisibleWindows:),
            unsafe { std::mem::transmute::<extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, Bool) -> Bool, Imp>(should_reopen) },
            &types(Bool::ENCODING, &[object.clone(), Bool::ENCODING]),
        );
    }
    let Some(base) = class(c"NSObject") else { return };
    let Some(mut builder) = objc2::runtime::ClassBuilder::new(c"BrisaServices", base) else { return };
    unsafe {
        builder.add_method(
            sel!(openInBrisa:userData:error:),
            open_in_brisa as extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject, *mut *mut AnyObject),
        );
    }
    let provider_class = builder.register();
    let provider: *mut AnyObject = unsafe { msg_send![provider_class, new] };
    let _: () = unsafe { msg_send![application, setServicesProvider: provider] };
}

pub fn dock_progress(progress: Option<Progress>) {
    let Some(application) = application() else { return };
    let Some(progress) = progress else {
        let _: () = unsafe { msg_send![application, setApplicationIconImage: std::ptr::null_mut::<AnyObject>()] };
        return;
    };
    let (Some(image_class), Some(color_class), Some(path_class)) = (class(c"NSImage"), class(c"NSColor"), class(c"NSBezierPath")) else {
        return;
    };
    let side = 128.0;
    static ORIGINAL: OnceLock<usize> = OnceLock::new();
    let base = *ORIGINAL.get_or_init(|| {
        let icon: *mut AnyObject = unsafe { msg_send![application, applicationIconImage] };
        if !icon.is_null() {
            let _: *mut AnyObject = unsafe { msg_send![icon, retain] };
        }
        icon as usize
    }) as *mut AnyObject;
    if base.is_null() {
        return;
    }
    let image: *mut AnyObject = unsafe { msg_send![image_class, alloc] };
    let image: *mut AnyObject = unsafe { msg_send![image, initWithSize: NSSize::new(side, side)] };
    if image.is_null() {
        return;
    }
    let canvas = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(side, side));
    let zero = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0));
    let track = NSRect::new(NSPoint::new(side * 0.12, side * 0.10), NSSize::new(side * 0.76, side * 0.09));
    let inset = 1.5;
    let width = track.size.width - inset * 2.0;
    let filled = match progress.percent {
        Some(percent) => width * f64::from(percent) / 100.0,
        None => width,
    };
    let fill =
        NSRect::new(NSPoint::new(track.origin.x + inset, track.origin.y + inset), NSSize::new(filled, track.size.height - inset * 2.0));
    let radius = track.size.height / 2.0;
    unsafe {
        let _: () = msg_send![image, lockFocus];
        let _: () = msg_send![base, drawInRect: canvas, fromRect: zero, operation: 2usize, fraction: 1.0f64];
        let track_color: *mut AnyObject = msg_send![color_class, colorWithWhite: 0.0f64, alpha: 0.55f64];
        let _: () = msg_send![track_color, set];
        let track_path: *mut AnyObject = msg_send![path_class, bezierPathWithRoundedRect: track, xRadius: radius, yRadius: radius];
        let _: () = msg_send![track_path, fill];
        let fill_color: *mut AnyObject = if progress.error {
            msg_send![color_class, systemRedColor]
        } else if progress.percent.is_none() || progress.paused {
            msg_send![color_class, colorWithWhite: 0.75f64, alpha: 1.0f64]
        } else {
            msg_send![color_class, whiteColor]
        };
        let _: () = msg_send![fill_color, set];
        let fill_radius = fill.size.height / 2.0;
        let fill_path: *mut AnyObject = msg_send![path_class, bezierPathWithRoundedRect: fill, xRadius: fill_radius, yRadius: fill_radius];
        let _: () = msg_send![fill_path, fill];
        let _: () = msg_send![image, unlockFocus];
        let _: () = msg_send![application, setApplicationIconImage: image];
        let _: () = msg_send![image, release];
    }
}

pub fn activate() {
    if let Some(application) = application() {
        let _: () = unsafe { msg_send![application, activateIgnoringOtherApps: true] };
    }
}

fn ns_window(window: &winit::window::Window) -> Option<&AnyObject> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else { return None };
    let view = unsafe { &*(appkit.ns_view.as_ptr() as *const AnyObject) };
    unsafe { msg_send![view, window] }
}

pub fn configure_quick(window: &winit::window::Window) {
    if let Some(ns_window) = ns_window(window) {
        let behavior: usize = (1 << 1) | (1 << 8);
        let _: () = unsafe { msg_send![ns_window, setCollectionBehavior: behavior] };
    }
}

pub fn fit_blur_to_rounded_corners(window: &winit::window::Window) {
    let Some(ns_window) = ns_window(window) else { return };
    let Some(color_class) = class(c"NSColor") else { return };
    let nearly_clear: *mut AnyObject = unsafe { msg_send![color_class, colorWithWhite: 0.0f64, alpha: 0.001f64] };
    let _: () = unsafe { msg_send![ns_window, setBackgroundColor: nearly_clear] };
}

pub fn set_alpha(window: &winit::window::Window, alpha: f64) {
    if let Some(ns_window) = ns_window(window) {
        let _: () = unsafe { msg_send![ns_window, setAlphaValue: alpha] };
    }
}

pub fn reduce_motion() -> bool {
    let Some(workspace_class) = class(c"NSWorkspace") else { return false };
    let workspace: *mut AnyObject = unsafe { msg_send![workspace_class, sharedWorkspace] };
    if workspace.is_null() {
        return false;
    }
    let reduce: Bool = unsafe { msg_send![workspace, accessibilityDisplayShouldReduceMotion] };
    reduce.as_bool()
}

pub fn frontmost_other_app() -> Option<i32> {
    let workspace_class = class(c"NSWorkspace")?;
    let workspace: *mut AnyObject = unsafe { msg_send![workspace_class, sharedWorkspace] };
    if workspace.is_null() {
        return None;
    }
    let application: *mut AnyObject = unsafe { msg_send![workspace, frontmostApplication] };
    if application.is_null() {
        return None;
    }
    let pid: i32 = unsafe { msg_send![application, processIdentifier] };
    (pid != std::process::id() as i32).then_some(pid)
}

pub fn activate_app(pid: i32) {
    let Some(running) = class(c"NSRunningApplication") else { return };
    let application: *mut AnyObject = unsafe { msg_send![running, runningApplicationWithProcessIdentifier: pid] };
    if !application.is_null() {
        let _: Bool = unsafe { msg_send![application, activateWithOptions: 0usize] };
    }
}
