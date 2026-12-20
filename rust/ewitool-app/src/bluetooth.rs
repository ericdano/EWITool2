//! Bluetooth MIDI pairing with Apple's own screens, opened from inside the
//! app. macOS: the window Audio MIDI Setup shows (CoreAudioKit's
//! `CABTLEMIDIWindowController`). iOS: CoreAudioKit's
//! `CABTMIDICentralViewController` as a sheet with a Done button (iOS only
//! connects Bluetooth MIDI devices from inside an app). Once a device such as
//! an Xvive MD1 is connected, it is an ordinary CoreMIDI port and the Ports
//! dialog lists it. Elsewhere this does nothing (Windows pairs in its
//! settings).

/// Whether this build can show the pairing window.
pub const AVAILABLE: bool = cfg!(any(target_os = "macos", target_os = "ios"));

/// Open the pairing window (or bring it to the front). Main thread only.
pub fn show_pairing() {
    #[cfg(target_os = "macos")]
    imp::show();
    #[cfg(target_os = "ios")]
    ios::show_pairing();
}

/// True once, after the pairing window has been closed: time to list the
/// MIDI ports again.
pub fn take_closed() -> bool {
    #[cfg(target_os = "macos")]
    return imp::take_closed();
    #[cfg(target_os = "ios")]
    return CLOSED.swap(false, std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    false
}

/// iOS: the screen's current safe area insets (top, left, bottom, right) in
/// points, clear of the status bar, camera housing and home indicator.
pub fn safe_insets() -> Option<[f32; 4]> {
    #[cfg(target_os = "ios")]
    return ios::safe_insets();
    #[cfg(not(target_os = "ios"))]
    None
}

/// iOS: set when the pairing screen closes (Done or swiped away).
#[cfg(target_os = "ios")]
static CLOSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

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

#[cfg(target_os = "ios")]
mod ios {
    use std::cell::OnceCell;

    use block2::Block;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, NSObject};
    use objc2::{class, define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};

    #[link(name = "CoreAudioKit", kind = "framework")]
    unsafe extern "C" {}

    // UIKit constants.
    const UI_BAR_BUTTON_SYSTEM_ITEM_DONE: isize = 0;
    const UI_MODAL_PRESENTATION_FORM_SHEET: isize = 2;

    define_class!(
        // SAFETY: NSObject has no subclassing requirements; no Drop impl.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "EWIToolPairingCloser"]
        struct Closer;

        impl Closer {
            /// The Done button's action: close whatever the root presents.
            #[unsafe(method(done:))]
            fn done(&self, _sender: *mut AnyObject) {
                super::CLOSED.store(true, std::sync::atomic::Ordering::Relaxed);
                if let Some(root) = root_view_controller() {
                    unsafe {
                        let _: () = msg_send![
                            &*root,
                            dismissViewControllerAnimated: true,
                            completion: None::<&Block<dyn Fn()>>
                        ];
                    }
                }
            }

            /// UIAdaptivePresentationControllerDelegate: the sheet was
            /// swiped away (iPhone).
            #[unsafe(method(presentationControllerDidDismiss:))]
            fn did_dismiss(&self, _controller: *mut AnyObject) {
                super::CLOSED.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        }
    );

    thread_local! {
        // A bar button doesn't retain its target, so keep one alive here.
        static CLOSER: OnceCell<Retained<Closer>> = const { OnceCell::new() };
    }

    /// UIKit's UIEdgeInsets (CGFloat is f64 on 64-bit iOS).
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct EdgeInsets {
        top: f64,
        left: f64,
        bottom: f64,
        right: f64,
    }

    unsafe impl objc2::Encode for EdgeInsets {
        const ENCODING: objc2::Encoding =
            objc2::Encoding::Struct("UIEdgeInsets", &[f64::ENCODING; 4]);
    }

    /// The app view's safe area insets right now (top, left, bottom, right),
    /// in points. egui-winit only reads them on some window events, so an
    /// app that starts in landscape kept the portrait values.
    pub fn safe_insets() -> Option<[f32; 4]> {
        MainThreadMarker::new()?;
        // The root view's insets follow rotation; on iPhone the window's
        // own stayed at the portrait values in landscape.
        let root = root_view_controller()?;
        let view: Option<Retained<AnyObject>> = unsafe { msg_send![&*root, view] };
        let view = view?;
        let i: EdgeInsets = unsafe { msg_send![&*view, safeAreaInsets] };
        let (t, l, b, r) = (i.top as f32, i.left as f32, i.bottom as f32, i.right as f32);
        // On iPhone the reported insets stay at their portrait values when
        // the app is turned to landscape (seen on an iPhone 17 Pro, iOS 27:
        // top 62, bottom 34, sides 0). Turn them into the landscape layout
        // iOS uses: the camera housing's inset on both sides, no top inset,
        // a lower home indicator (21 pt for 34 pt in portrait).
        let bounds: CGRect = unsafe { msg_send![&*view, bounds] };
        let size = bounds.size;
        let landscape = size.width > size.height;
        if landscape && is_phone() && l == 0.0 && r == 0.0 && t > 0.0 {
            return Some([0.0, t, b.min(21.0), t]);
        }
        Some([t, l, b, r])
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGRect {
        origin: CGSize,
        size: CGSize,
    }

    unsafe impl objc2::Encode for CGSize {
        const ENCODING: objc2::Encoding =
            objc2::Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
    }

    unsafe impl objc2::Encode for CGRect {
        // origin is a CGPoint (two CGFloats, same layout as CGSize).
        const ENCODING: objc2::Encoding = objc2::Encoding::Struct(
            "CGRect",
            &[
                objc2::Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]),
                CGSize::ENCODING,
            ],
        );
    }

    /// UIDevice.currentDevice.userInterfaceIdiom == .phone
    fn is_phone() -> bool {
        unsafe {
            let dev: Option<Retained<AnyObject>> = msg_send![class!(UIDevice), currentDevice];
            dev.is_some_and(|d| {
                let idiom: isize = msg_send![&*d, userInterfaceIdiom];
                idiom == 0
            })
        }
    }

    /// The scene's key window (the one winit created).
    fn key_window() -> Option<Retained<AnyObject>> {
        unsafe {
            let app: Option<Retained<AnyObject>> =
                msg_send![class!(UIApplication), sharedApplication];
            let scenes: Option<Retained<AnyObject>> = msg_send![&*app?, connectedScenes];
            let scene: Option<Retained<AnyObject>> = msg_send![&*scenes?, anyObject];
            let scene = scene?;
            let is_window_scene: bool = msg_send![&*scene, isKindOfClass: class!(UIWindowScene)];
            if !is_window_scene {
                return None;
            }
            let mut window: Option<Retained<AnyObject>> = msg_send![&*scene, keyWindow];
            if window.is_none() {
                let windows: Option<Retained<AnyObject>> = msg_send![&*scene, windows];
                window = msg_send![&*windows?, firstObject];
            }
            window
        }
    }

    /// The key window's root view controller (the one winit created).
    pub fn root_view_controller() -> Option<Retained<AnyObject>> {
        let window = key_window()?;
        unsafe { msg_send![&*window, rootViewController] }
    }

    pub fn show_pairing() {
        let Some(mtm) = MainThreadMarker::new() else {
            log::warn!("Bluetooth pairing: not on the main thread");
            return;
        };
        let Some(root) = root_view_controller() else {
            log::warn!("Bluetooth pairing: no root view controller");
            return;
        };
        let Some(central_class) = AnyClass::get(c"CABTMIDICentralViewController") else {
            log::warn!("Bluetooth pairing: CoreAudioKit not available");
            return;
        };
        let closer = CLOSER.with(|c| {
            c.get_or_init(|| unsafe { msg_send![Closer::alloc(mtm), init] })
                .clone()
        });
        unsafe {
            // Already showing something (e.g. this screen): leave it.
            let presented: Option<Retained<AnyObject>> = msg_send![&*root, presentedViewController];
            if presented.is_some() {
                return;
            }
            let central: Retained<AnyObject> = msg_send![central_class, new];
            let done: Retained<AnyObject> = msg_send![
                msg_send![class!(UIBarButtonItem), alloc],
                initWithBarButtonSystemItem: UI_BAR_BUTTON_SYSTEM_ITEM_DONE,
                target: &*closer,
                action: sel!(done:)
            ];
            // On the left: the pairing screen puts its own "searching"
            // indicator on the right, which on iPhone replaced our button.
            let item: Retained<AnyObject> = msg_send![&*central, navigationItem];
            let _: () = msg_send![&*item, setLeftBarButtonItem: &*done];
            let nav: Retained<AnyObject> = msg_send![
                msg_send![class!(UINavigationController), alloc],
                initWithRootViewController: &*central
            ];
            let _: () =
                msg_send![&*nav, setModalPresentationStyle: UI_MODAL_PRESENTATION_FORM_SHEET];
            // Hear about the sheet being swiped away, too.
            let pc: Option<Retained<AnyObject>> = msg_send![&*nav, presentationController];
            if let Some(pc) = pc {
                let _: () = msg_send![&*pc, setDelegate: &*closer];
            }
            let _: () = msg_send![
                &*root,
                presentViewController: &*nav,
                animated: true,
                completion: None::<&Block<dyn Fn()>>
            ];
        }
    }
}
