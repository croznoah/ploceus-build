//! macOS: Chromium needs the process's NSApplication to be one that implements
//! its event-handling protocols. Made before CEF starts. (Adapted from cef-rs's
//! cefsimple example.) Not yet built or run on a Mac.

use cef::application_mac::{CefAppProtocol, CrAppControlProtocol, CrAppProtocol};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{ClassType, DefinedClass, MainThreadMarker, define_class, extern_methods, msg_send};
use objc2::runtime::NSObjectProtocol;
use objc2_app_kit::{NSApplication, NSEvent};
use std::cell::Cell;

#[derive(Default)]
pub struct Ivars {
    handling_send_event: Cell<Bool>,
}

define_class!(
    #[unsafe(super(NSApplication))]
    #[ivars = Ivars]
    pub struct BrowserApplication;

    impl BrowserApplication {
        #[unsafe(method(sendEvent:))]
        unsafe fn send_event(&self, event: &NSEvent) {
            let was = self.ivars().handling_send_event.get();
            self.ivars().handling_send_event.set(Bool::YES);
            let _: () = msg_send![super(self), sendEvent: event];
            self.ivars().handling_send_event.set(was);
        }

        /// The app ends this process by closing its stdin; ignore Cocoa's quit.
        #[unsafe(method(terminate:))]
        unsafe fn terminate(&self, _sender: Option<&AnyObject>) {}
    }

    unsafe impl CrAppControlProtocol for BrowserApplication {
        #[unsafe(method(setHandlingSendEvent:))]
        unsafe fn _set_handling_send_event(&self, handling: Bool) {
            self.ivars().handling_send_event.set(handling);
        }
    }

    unsafe impl CrAppProtocol for BrowserApplication {
        #[unsafe(method(isHandlingSendEvent))]
        unsafe fn _is_handling_send_event(&self) -> Bool {
            self.ivars().handling_send_event.get()
        }
    }

    unsafe impl CefAppProtocol for BrowserApplication {}
);

impl BrowserApplication {
    extern_methods! {
        #[unsafe(method(sharedApplication))]
        fn shared_application() -> Retained<Self>;
    }
}

pub fn init_application() {
    let _ = MainThreadMarker::new().expect("ploceus-browser must start on the main thread");
    let app = BrowserApplication::shared_application();
    assert!(app.isKindOfClass(BrowserApplication::class()));
}

/// Whether this process can be sandboxed: CEF's `libcef_sandbox.dylib` is in
/// the framework where the app bundle puts it. The main process looks from
/// `Ploceus Browser.app/Contents/MacOS`, a helper from its own app inside
/// `Contents/Frameworks` (where `cef::sandbox::Sandbox` loads it from).
pub fn sandboxed() -> bool {
    const LIB: &str = "Chromium Embedded Framework.framework/Libraries/libcef_sandbox.dylib";
    let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())) else {
        return false;
    };
    let helper = std::env::args().any(|a| a.starts_with("--type="));
    let lib = if helper { dir.join("../../..").join(LIB) } else { dir.join("../Frameworks").join(LIB) };
    lib.is_file()
}
