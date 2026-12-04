//! Sparkle auto-updates, loaded dynamically from the packaged app bundle.
//!
//! The framework only exists inside `HEY Desktop.app`, so plain `cargo run` and
//! tests simply leave updates unavailable instead of linking against it.

#[cfg(target_os = "macos")]
mod imp {
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2_foundation::{NSBundle, NSString, ns_string};

    pub struct Updater {
        controller: Retained<AnyObject>,
        updater: Retained<AnyObject>,
    }

    impl Updater {
        /// Starts Sparkle's standard updater controller. Must run on the main
        /// AppKit thread, where `startup` dispatches it.
        pub fn start() -> Option<Self> {
            let main = NSBundle::mainBundle();
            let info = main.infoDictionary()?;
            info.objectForKey(ns_string!("SUFeedURL"))?;

            let frameworks = main.privateFrameworksPath()?;
            let path = std::path::Path::new(&frameworks.to_string()).join("Sparkle.framework");
            let path = path.to_str()?;
            let bundle = NSBundle::bundleWithPath(&NSString::from_str(path))?;
            if !unsafe { bundle.load() } {
                return None;
            }

            let class = AnyClass::get(c"SPUStandardUpdaterController")?;
            let null: *mut AnyObject = std::ptr::null_mut();
            let controller: Retained<AnyObject> = unsafe {
                let allocated: *mut AnyObject = msg_send![class, alloc];
                let initialized: *mut AnyObject = msg_send![
                    allocated,
                    initWithStartingUpdater: Bool::YES,
                    updaterDelegate: null,
                    userDriverDelegate: null
                ];
                Retained::from_raw(initialized)?
            };
            let updater: Retained<AnyObject> = unsafe { msg_send![&*controller, updater] };
            Some(Self {
                controller,
                updater,
            })
        }

        pub fn check_for_updates(&self) {
            let null: *mut AnyObject = std::ptr::null_mut();
            unsafe { msg_send![&*self.controller, checkForUpdates: null] }
        }

        pub fn automatically_checks(&self) -> bool {
            let enabled: Bool = unsafe { msg_send![&*self.updater, automaticallyChecksForUpdates] };
            enabled.as_bool()
        }

        pub fn set_automatically_checks(&self, enabled: bool) {
            unsafe {
                msg_send![
                    &*self.updater,
                    setAutomaticallyChecksForUpdates: Bool::from(enabled)
                ]
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    pub struct Updater;

    impl Updater {
        pub fn start() -> Option<Self> {
            None
        }

        pub fn check_for_updates(&self) {}

        pub fn automatically_checks(&self) -> bool {
            false
        }

        pub fn set_automatically_checks(&self, _enabled: bool) {}
    }
}

pub use imp::Updater;
