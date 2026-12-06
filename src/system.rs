//! Sleep and screen-lock events. AppKit callbacks arrive on the main thread
//! but outside any GPUI context, so they forward messages over a channel that
//! a GPUI task drains, the same way tray events do.

use futures::channel::mpsc::{UnboundedReceiver, unbounded};

#[derive(Clone, Copy, Debug)]
pub enum SystemEvent {
    Sleep,
    Lock,
}

pub fn observe() -> UnboundedReceiver<SystemEvent> {
    let (tx, rx) = unbounded();
    #[cfg(target_os = "macos")]
    unsafe {
        macos::observe(tx);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = tx;
    rx
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::OnceLock;

    use block2::RcBlock;
    use futures::channel::mpsc::UnboundedSender;
    use objc2_app_kit::{NSWorkspace, NSWorkspaceWillSleepNotification};
    use objc2_core_foundation::{
        CFDictionary, CFNotificationCenter, CFNotificationName, CFNotificationSuspensionBehavior,
        CFString,
    };
    use objc2_foundation::NSNotification;

    use super::SystemEvent;

    static SENDER: OnceLock<UnboundedSender<SystemEvent>> = OnceLock::new();

    pub unsafe fn observe(tx: UnboundedSender<SystemEvent>) {
        let _ = SENDER.set(tx.clone());

        // NSWorkspace posts sleep/wake to its own notification center.
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        let block = RcBlock::new(move |_: std::ptr::NonNull<NSNotification>| {
            let _ = tx.unbounded_send(SystemEvent::Sleep);
        });
        let token = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceWillSleepNotification),
                None,
                None,
                &block,
            )
        };
        // The center keeps the observer; leaking our handle just means it lives
        // for the process, which is what we want for an app-lifetime observer.
        std::mem::forget(token);

        // The screen lock is a distributed notification, which has no block
        // observer API in the bindings: register a C callback instead.
        let Some(center) = CFNotificationCenter::distributed_center() else {
            return;
        };
        let name = CFString::from_str("com.apple.screenIsLocked");
        unsafe {
            center.add_observer(
                ptr::null(),
                Some(on_lock),
                Some(&name),
                ptr::null(),
                CFNotificationSuspensionBehavior::DeliverImmediately,
            );
        }
        // Leak both: the center doesn't own them, and the app is single-shot.
        std::mem::forget(name);
        std::mem::forget(center);
    }

    unsafe extern "C-unwind" fn on_lock(
        _center: *mut CFNotificationCenter,
        _observer: *mut c_void,
        _name: *const CFNotificationName,
        _object: *const c_void,
        _user_info: *const CFDictionary,
    ) {
        if let Some(tx) = SENDER.get() {
            let _ = tx.unbounded_send(SystemEvent::Lock);
        }
    }
}
