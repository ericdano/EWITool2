//! Bluetooth MIDI pairing (macOS): Apple's own Bluetooth MIDI window, the
//! one Audio MIDI Setup shows (CoreAudioKit's `CABTLEMIDIWindowController`),
//! opened from inside the app. Once a device such as an Xvive MD1 is
//! connected there, it is an ordinary CoreMIDI port and the Ports dialog
//! lists it. Elsewhere this does nothing (Windows pairs in its settings).

/// Whether this build can show the pairing window.
pub const AVAILABLE: bool = cfg!(target_os = "macos");

/// Open the pairing window (or bring it to the front). Main thread only.
pub fn show_pairing() {
    #[cfg(target_os = "macos")]
    imp::show();
}

/// True once, after the pairing window has been closed: time to list the
/// MIDI ports again.
pub fn take_closed() -> bool {
    #[cfg(target_os = "macos")]
    return imp::take_closed();
    #[cfg(not(target_os = "macos"))]
    false
}

#[cfg(target_os = "macos")]
mod imp {
    use std::cell::RefCell;

    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};

    #[link(name = "CoreAudioKit", kind = "framework")]
    unsafe extern "C" {}

    thread_local! {
        // The window controller, kept alive while its window may be open,
        // and whether that window was showing at the last look.
        static PAIRING: RefCell<Option<(Retained<AnyObject>, bool)>> = const { RefCell::new(None) };
    }

    /// Whether the controller's window is on screen.
    fn visible(controller: &AnyObject) -> bool {
        // SAFETY: main thread; reading the window's visibility only.
        unsafe {
            let window: Option<Retained<AnyObject>> = msg_send![controller, window];
            window.is_some_and(|w| {
                let v: Bool = msg_send![&*w, isVisible];
                v.as_bool()
            })
        }
    }

    pub fn show() {
        PAIRING.with_borrow_mut(|pairing| {
            // A controller only scans for devices (and so can connect or
            // disconnect them) the first time its window opens: once closed,
            // make a new one rather than showing the old one again.
            if pairing.as_ref().is_some_and(|(c, _)| !visible(c)) {
                *pairing = None;
            }
            if pairing.is_none() {
                let Some(class) = AnyClass::get(c"CABTLEMIDIWindowController") else {
                    return;
                };
                // SAFETY: a plain NSWindowController subclass, made and used
                // on the main thread (egui's update runs there on macOS).
                let controller: Option<Retained<AnyObject>> = unsafe { msg_send![class, new] };
                let Some(controller) = controller else { return };
                *pairing = Some((controller, false));
            }
            if let Some((controller, shown)) = pairing {
                // SAFETY: as above; `showWindow:` takes any sender, here nil.
                unsafe {
                    let _: () = msg_send![&**controller, showWindow: None::<&AnyObject>];
                    let window: Option<Retained<AnyObject>> = msg_send![&**controller, window];
                    if let Some(w) = window {
                        let _: () = msg_send![&*w, makeKeyAndOrderFront: None::<&AnyObject>];
                    }
                }
                *shown = true;
            }
        });
    }

    pub fn take_closed() -> bool {
        PAIRING.with_borrow_mut(|pairing| {
            let Some((controller, shown)) = pairing else {
                return false;
            };
            let visible = visible(controller);
            let closed = *shown && !visible;
            *shown = visible;
            closed
        })
    }
}
