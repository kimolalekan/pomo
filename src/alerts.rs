//! Phase-end alerts. Posts a macOS notification when the app runs from a
//! bundle and the user allowed notifications; otherwise plays the system
//! chime. Never both.

use crate::timer::Phase;

#[cfg(target_os = "macos")]
use objc2_foundation::NSString;
#[cfg(target_os = "macos")]
use objc2_user_notifications::{
    UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent,
    UNNotificationRequest, UNNotificationSettings, UNNotificationSound, UNUserNotificationCenter,
};

/// Ask once, the first time the user starts a session. A no-op outside a
/// bundle, where notifications can't be delivered.
pub fn request_permission() {
    #[cfg(target_os = "macos")]
    {
        if !bundled() {
            return;
        }
        let handler = block2::RcBlock::new(
            |_granted: objc2::runtime::Bool, _error: *mut objc2_foundation::NSError| {},
        );
        center().requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
            &handler,
        );
    }
}

/// Alert that `finished` ended, falling back to the chime when a notification
/// can't be shown: no bundle identifier (`cargo run`) or permission denied.
pub fn notify(body: &str, finished: Phase) {
    #[cfg(target_os = "macos")]
    {
        if bundled() {
            let body = body.to_owned();
            let handler =
                block2::RcBlock::new(move |settings: std::ptr::NonNull<UNNotificationSettings>| {
                    let allowed = unsafe { settings.as_ref() }.authorizationStatus()
                        == UNAuthorizationStatus::Authorized;
                    if allowed {
                        post(&body);
                    } else {
                        chime(finished);
                    }
                });
            center().getNotificationSettingsWithCompletionHandler(&handler);
            return;
        }
    }
    chime(finished);
}

pub fn chime(finished: Phase) {
    #[cfg(target_os = "macos")]
    {
        let sound = match finished {
            Phase::Focus => "/System/Library/Sounds/Glass.aiff",
            Phase::ShortBreak | Phase::LongBreak => "/System/Library/Sounds/Hero.aiff",
        };
        let _ = std::process::Command::new("afplay").arg(sound).spawn();
    }
    #[cfg(not(target_os = "macos"))]
    let _ = finished;
}

#[cfg(target_os = "macos")]
fn bundled() -> bool {
    objc2_foundation::NSBundle::mainBundle()
        .bundleIdentifier()
        .is_some()
}

#[cfg(target_os = "macos")]
fn center() -> objc2::rc::Retained<UNUserNotificationCenter> {
    UNUserNotificationCenter::currentNotificationCenter()
}

#[cfg(target_os = "macos")]
fn post(body: &str) {
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_ID: AtomicU64 = AtomicU64::new(0);
    let id = NSString::from_str(&format!(
        "pomo-{}-{}",
        NEXT_ID.fetch_add(1, Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    ));

    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str("Pomo"));
    content.setBody(&NSString::from_str(body));
    content.setSound(Some(&UNNotificationSound::defaultSound()));

    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&id, &content, None);
    center().addNotificationRequest_withCompletionHandler(&request, None);
}
