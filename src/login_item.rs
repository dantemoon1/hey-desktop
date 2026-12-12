//! Registering the background agent with the system, so it starts at login.
//!
//! On macOS this is `SMAppService` and the launchd property list the bundle
//! carries in `Contents/Library/LaunchAgents`. The item shows under the app's own
//! name in System Settings › Login Items, where it can be switched off; that
//! answer is reported here as [`Status::RequiresApproval`] and is respected.
//! Outside a packaged macOS app there is nothing to register with.

/// The launchd label, and the name of the property list that carries it.
pub const LABEL: &str = "dev.hey-desktop.agent";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// The bundle carries the item and it is not registered yet.
    NotRegistered,
    /// Registered: launchd starts the agent at login and keeps it running.
    Enabled,
    /// Registered, and switched off by the user in System Settings.
    RequiresApproval,
    /// Not a packaged macOS app, or the bundle carries no agent.
    Unavailable,
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{LABEL, Status};
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2::{msg_send, rc::autoreleasepool};
    use objc2_foundation::{NSBundle, NSString};

    #[link(name = "ServiceManagement", kind = "framework")]
    unsafe extern "C" {}

    /// Whether this process runs from an app bundle that carries the agent.
    pub fn bundled() -> bool {
        let Some(path) = bundle_path() else {
            return false;
        };
        path.join("Contents/Library/LaunchAgents")
            .join(format!("{LABEL}.plist"))
            .exists()
    }

    fn bundle_path() -> Option<std::path::PathBuf> {
        let path = NSBundle::mainBundle().bundlePath().to_string();
        path.ends_with(".app")
            .then(|| std::path::PathBuf::from(path))
    }

    fn service() -> Option<Retained<AnyObject>> {
        if !bundled() {
            return None;
        }
        let class = AnyClass::get(c"SMAppService")?;
        let name = NSString::from_str(&format!("{LABEL}.plist"));
        // SAFETY: `+[SMAppService agentServiceWithPlistName:]` takes an NSString
        // and returns an autoreleased SMAppService, retained here.
        unsafe { msg_send![class, agentServiceWithPlistName: &*name] }
    }

    pub fn status() -> Status {
        autoreleasepool(|_| {
            let Some(service) = service() else {
                return Status::Unavailable;
            };
            // SAFETY: `-[SMAppService status]` returns `SMAppServiceStatus`, an
            // NSInteger enum.
            let raw: isize = unsafe { msg_send![&*service, status] };
            match raw {
                1 => Status::Enabled,
                2 => Status::RequiresApproval,
                // 0 is not registered; 3 is "not found", which is also how a
                // bundle that was never registered reports itself.
                _ => Status::NotRegistered,
            }
        })
    }

    pub fn register() -> Result<(), String> {
        change(true)
    }

    pub fn unregister() -> Result<(), String> {
        change(false)
    }

    fn change(on: bool) -> Result<(), String> {
        autoreleasepool(|_| {
            let service = service().ok_or_else(|| "Not running from the app bundle".to_owned())?;
            let mut error: *mut AnyObject = std::ptr::null_mut();
            // SAFETY: both selectors take an `NSError **` out-parameter and
            // return BOOL; `error` is only read when the call reports failure.
            let done: Bool = unsafe {
                if on {
                    msg_send![&*service, registerAndReturnError: &mut error]
                } else {
                    msg_send![&*service, unregisterAndReturnError: &mut error]
                }
            };
            if done.as_bool() {
                return Ok(());
            }
            if error.is_null() {
                return Err("The system refused the login item".to_owned());
            }
            // SAFETY: a non-null `error` is the autoreleased NSError the call
            // just wrote, and `localizedDescription` returns an NSString.
            let description: Retained<NSString> = unsafe { msg_send![error, localizedDescription] };
            Err(description.to_string())
        })
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::Status;

    pub fn bundled() -> bool {
        false
    }

    pub fn status() -> Status {
        Status::Unavailable
    }

    pub fn register() -> Result<(), String> {
        Err("Login items are not available here".to_owned())
    }

    pub fn unregister() -> Result<(), String> {
        Ok(())
    }
}

pub use imp::{bundled, register, status, unregister};
