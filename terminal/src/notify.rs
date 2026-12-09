#[cfg(target_os = "macos")]
mod platform {
    use std::sync::OnceLock;

    use block2::{DynBlock, RcBlock};
    use objc2::rc::Retained;
    use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{MainThreadOnly, define_class, msg_send};
    use objc2_foundation::{MainThreadMarker, NSBundle, NSError, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationPresentationOptions,
        UNNotificationRequest, UNNotificationResponse, UNNotificationSound, UNUserNotificationCenter,
        UNUserNotificationCenterDelegate,
    };

    static CLICKED: OnceLock<Box<dyn Fn(u64) + Send + Sync>> = OnceLock::new();

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "BrisaNotificationDelegate"]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl UNUserNotificationCenterDelegate for Delegate {
            #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
            fn will_present(
                &self,
                _center: &UNUserNotificationCenter,
                _notification: &UNNotification,
                handler: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
            ) {
                handler.call((UNNotificationPresentationOptions::Banner
                    | UNNotificationPresentationOptions::List
                    | UNNotificationPresentationOptions::Sound,));
            }

            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn did_receive(&self, _center: &UNUserNotificationCenter, response: &UNNotificationResponse, handler: &DynBlock<dyn Fn()>) {
                let identifier = response.notification().request().identifier().to_string();
                if let Some(pane) = identifier.rsplit_once("-p").and_then(|(_, pane)| pane.parse().ok()) {
                    if let Some(clicked) = CLICKED.get() {
                        clicked(pane);
                    }
                }
                handler.call(());
            }
        }
    );

    fn bundled() -> bool {
        NSBundle::mainBundle().bundleIdentifier().is_some()
    }

    pub fn prepare(clicked: Box<dyn Fn(u64) + Send + Sync>) {
        let _ = CLICKED.set(clicked);
        if !bundled() {
            return;
        }
        let center = UNUserNotificationCenter::currentNotificationCenter();
        if let Some(marker) = MainThreadMarker::new() {
            let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(marker), init] };
            center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            std::mem::forget(delegate);
        }
        let done = RcBlock::new(|_granted: Bool, _error: *mut NSError| {});
        center.requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
            &done,
        );
    }

    pub fn show(title: &str, body: &str, pane: Option<u64>) {
        if !bundled() {
            return;
        }
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setBody(&NSString::from_str(body));
        content.setSound(Some(&UNNotificationSound::defaultSound()));
        let suffix = pane.map(|pane| format!("-p{pane}")).unwrap_or_default();
        let identifier = NSString::from_str(&format!("brisa-{}-{}{suffix}", std::process::id(), next_id()));
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&identifier, &content, None);
        UNUserNotificationCenter::currentNotificationCenter().addNotificationRequest_withCompletionHandler(&request, None);
    }

    fn next_id() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        COUNTER.fetch_add(1, Ordering::Relaxed)
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    use std::sync::OnceLock;

    use notify_rust::{Notification, NotificationResponse};

    static CLICKED: OnceLock<Box<dyn Fn(u64) + Send + Sync>> = OnceLock::new();

    pub fn prepare(clicked: Box<dyn Fn(u64) + Send + Sync>) {
        let _ = CLICKED.set(clicked);
    }

    pub fn show(title: &str, body: &str, pane: Option<u64>) {
        let title = title.to_string();
        let body = body.to_string();
        std::thread::spawn(move || {
            let mut notification = Notification::new();
            notification.appname("Brisa").summary(&title).body(&body);
            if cfg!(unix) && pane.is_some() {
                notification.action("default", "Brisa");
            }
            let Ok(handle) = notification.show() else { return };
            let Some(pane) = pane else { return };
            let _ = handle.wait_for_response(|response: &NotificationResponse| {
                if matches!(response, NotificationResponse::Default)
                    && let Some(clicked) = CLICKED.get()
                {
                    clicked(pane);
                }
            });
        });
    }
}

pub use platform::{prepare, show};

pub fn duration(seconds: u64) -> String {
    let (hours, minutes, rest) = (seconds / 3600, seconds % 3600 / 60, seconds % 60);
    if hours > 0 {
        format!("{hours}h {minutes}m")
    } else if minutes > 0 {
        format!("{minutes}m {rest}s")
    } else {
        format!("{rest}s")
    }
}

pub fn clean(text: &str, limit: usize) -> String {
    text.chars().filter(|character| !character.is_control()).take(limit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_text_drops_controls() {
        assert_eq!(clean("a\x1b[31mb\nc", 10), "a[31mbc");
        assert_eq!(clean("abcdef", 3), "abc");
    }

    #[test]
    fn durations_read_like_the_swift_app() {
        assert_eq!(duration(42), "42s");
        assert_eq!(duration(125), "2m 5s");
        assert_eq!(duration(3_725), "1h 2m");
    }
}
