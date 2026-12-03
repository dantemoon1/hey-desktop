//! The rendered view: one WKWebView attached to the app window, showing a thread's
//! HEY-sanitized HTML with JavaScript disabled.
//!
//! Rune has no webview element, so this module attaches a native WKWebView as a
//! subview of the app window's content view and moves it to the reading pane's
//! rect, which the view reports through `El::on_layout`. Only HEY's own cleaned
//! HTML is ever loaded (`hey thread read --html`) after the app sanitizes it,
//! with JavaScript turned off and a restrictive CSP. The navigation delegate
//! allows only the initial document load: link clicks open in the browser and
//! every other navigation is cancelled. The webview never takes keyboard focus,
//! so the app's keys stay the app's keys.
//!
//! All of the FFI lives here, and only here: the crate denies `unsafe_code`
//! everywhere else.

#[cfg(target_os = "macos")]
mod imp {
    use std::sync::{Arc, Mutex};

    use block2::Block;
    use objc2::{
        DefinedClass, MainThreadOnly, define_class, msg_send,
        rc::{PartialInit, Retained},
        runtime::{NSObject, ProtocolObject},
    };
    use objc2_app_kit::{NSEvent, NSView};
    use objc2_foundation::{
        MainThreadMarker, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSURL,
    };
    use objc2_web_kit::{
        WKNavigation, WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate,
        WKNavigationType, WKWebView, WKWebViewConfiguration,
    };
    use raw_window_handle::RawWindowHandle;

    pub struct QuietWebViewIvars {
        /// A click in the webview is a click in the reading pane: it must move
        /// the app's keyboard zone there even though the native subview sits
        /// above Rune's own press handling.
        on_focus: Arc<dyn Fn() + Send + Sync>,
    }

    // A WKWebView that never becomes first responder, so the keyboard stays with
    // the app. Mouse events (scrolling, link clicks) are unaffected; clicks also
    // tell the app that the reading pane is the addressed column.
    define_class!(
        #[unsafe(super(WKWebView))]
        #[name = "HeyQuietWebView"]
        #[thread_kind = MainThreadOnly]
        #[ivars = QuietWebViewIvars]
        pub struct QuietWebView;

        impl QuietWebView {
            #[unsafe(method(acceptsFirstResponder))]
            fn accepts_first_responder(&self) -> bool {
                false
            }

            #[unsafe(method(mouseDown:))]
            fn mouse_down(&self, event: &NSEvent) {
                (self.ivars().on_focus)();
                // SAFETY: forward the same event to WKWebView's implementation.
                unsafe { msg_send![super(self), mouseDown: event] }
            }
        }
    );

    pub struct NavDelegateIvars {
        open_link: Arc<dyn Fn(String) + Send + Sync>,
        base_url: Arc<Mutex<String>>,
    }

    // Allows the initial document load and sends link clicks to the browser.
    // Every other navigation — forms, frames, redirects, meta refreshes — is
    // cancelled.
    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "HeyNavDelegate"]
        #[thread_kind = MainThreadOnly]
        #[ivars = NavDelegateIvars]
        pub struct NavDelegate;

        unsafe impl NSObjectProtocol for NavDelegate {}

        unsafe impl WKNavigationDelegate for NavDelegate {
            #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
            fn decide_policy(
                &self,
                _webview: &WKWebView,
                action: &WKNavigationAction,
                handler: &Block<dyn Fn(WKNavigationActionPolicy)>,
            ) {
                // SAFETY: reading the navigation action is a plain getter.
                let navigation_type = unsafe { action.navigationType() };
                let request = unsafe { action.request() };
                let url = request
                    .URL()
                    .and_then(|url| url.absoluteString())
                    .map(|url| url.to_string());
                if navigation_type == WKNavigationType::LinkActivated {
                    if let Some(url) = url {
                        (self.ivars().open_link)(url);
                    }
                    handler.call((WKNavigationActionPolicy::Cancel,));
                    return;
                }

                let is_main_frame = unsafe { action.targetFrame() }
                    .is_some_and(|frame| unsafe { frame.isMainFrame() });
                let base_url = self
                    .ivars()
                    .base_url
                    .lock()
                    .ok()
                    .map(|base| base.clone())
                    .unwrap_or_default();
                handler.call((
                    if navigation_is_allowed(
                        navigation_type,
                        is_main_frame,
                        url.as_deref(),
                        &base_url,
                    ) {
                        WKNavigationActionPolicy::Allow
                    } else {
                        WKNavigationActionPolicy::Cancel
                    },
                ));
            }

            #[unsafe(method(webView:didFinishNavigation:))]
            fn did_finish(&self, _webview: &WKWebView, _navigation: &WKNavigation) {
                eprintln!("rich: page finished loading");
            }
        }
    );

    /// Only the initial main-frame document may load. Link clicks are handled
    /// separately; forms, frames, redirects and meta refreshes are refused.
    fn navigation_is_allowed(
        navigation_type: WKNavigationType,
        is_main_frame: bool,
        url: Option<&str>,
        base_url: &str,
    ) -> bool {
        navigation_type == WKNavigationType::Other
            && is_main_frame
            && url.is_some_and(|url| url == base_url || url == "about:blank")
    }

    /// The attached webview. Create once, show and hide as the reading pane needs.
    pub struct Rich {
        webview: Retained<QuietWebView>,
        // The delegate must outlive its use by the webview.
        _delegate: Retained<NavDelegate>,
        base_url: Arc<Mutex<String>>,
    }

    impl Rich {
        /// Attaches a hidden webview to the app window. Must run on the UI thread;
        /// `with_raw_handle` only answers there, and answers not at all headless.
        pub fn attach(
            window: &rune::WindowHandle,
            open_link: Arc<dyn Fn(String) + Send + Sync>,
            on_focus: Arc<dyn Fn() + Send + Sync>,
        ) -> Result<Rich, String> {
            window.with_raw_handle(|handle| {
                let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
                    return Err("the window is not AppKit".to_owned());
                };
                let marker = MainThreadMarker::new().ok_or("not the main thread")?;
                // SAFETY: the handle borrows the window's live NSView for the call.
                let view: Retained<NSView> =
                    unsafe { Retained::retain(appkit.ns_view.as_ptr().cast()).ok_or("no view")? };

                // No script surface: HEY's HTML is cleaned server-side, and with
                // JavaScript off nothing in the message can run.
                let config = unsafe { WKWebViewConfiguration::new(marker) };
                unsafe {
                    config
                        .defaultWebpagePreferences()
                        .setAllowsContentJavaScript(false);
                }

                let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(64.0, 64.0));
                // SAFETY: set the ivars before the designated initializer.
                let partial = QuietWebView::alloc(marker).set_ivars(QuietWebViewIvars { on_focus });
                let ptr = PartialInit::as_ptr(&partial);
                let webview: Retained<QuietWebView> = unsafe {
                    let raw: *mut QuietWebView =
                        msg_send![&*ptr, initWithFrame: frame, configuration: &*config];
                    Retained::from_raw(raw).ok_or("no webview")?
                };

                let base_url = Arc::new(Mutex::new(String::new()));
                // SAFETY: alloc, set the ivars, then the plain NSObject init.
                let partial = NavDelegate::alloc(marker).set_ivars(NavDelegateIvars {
                    open_link,
                    base_url: base_url.clone(),
                });
                let ptr = PartialInit::as_ptr(&partial);
                let raw: *mut NavDelegate = unsafe { msg_send![&*ptr, init] };
                let delegate = unsafe { Retained::retain(raw) }.expect("allocated delegate");
                // SAFETY: setNavigationDelegate takes a weak-ish reference; we keep
                // the delegate alive in Rich for as long as the webview lives.
                unsafe {
                    webview.setNavigationDelegate(Some(ProtocolObject::from_ref(&*delegate)))
                };

                // Match the app's page colour so a loading or empty webview does
                // not flash white.
                let bg = objc2_app_kit::NSColor::colorWithSRGBRed_green_blue_alpha(
                    0.957, 0.957, 0.949, 1.0,
                );
                // SAFETY: plain setter.
                unsafe { webview.setUnderPageBackgroundColor(Some(&bg)) };
                view.addSubview(&webview);
                webview.setHidden(true);
                Ok(Rich {
                    webview,
                    _delegate: delegate,
                    base_url,
                })
            })?
        }

        /// Moves the webview over the reading pane. `rect` is `[x, y, w, h]` in
        /// window points with a top-left origin; match the superview's coordinate
        /// system whether or not it is flipped.
        pub fn show(&self, rect: [f32; 4]) {
            let [x, y, w, h] = rect;
            // SAFETY: reading the superview and its geometry are plain getters.
            let Some(superview) = (unsafe { self.webview.superview() }) else {
                return;
            };
            let view_h = superview.bounds().size.height as f32;
            let ns_y = webview_origin_y(y, h, view_h, superview.isFlipped());
            let frame = NSRect::new(
                NSPoint::new(x as f64, ns_y as f64),
                NSSize::new(w as f64, h as f64),
            );
            self.webview.setFrame(frame);
            self.webview.setHidden(false);
        }

        pub fn hide(&self) {
            self.webview.setHidden(true);
        }

        /// Loads one thread's sanitized HTML, with the thread's HEY web address as
        /// the base so relative links and proxied pictures resolve.
        pub fn load(&self, html: &str, base_url: &str) {
            if let Ok(mut current) = self.base_url.lock() {
                *current = base_url.to_owned();
            }
            let html = NSString::from_str(html);
            // SAFETY: plain Foundation/WKWebView message sends.
            let base = NSURL::URLWithString(&NSString::from_str(base_url));
            unsafe { self.webview.loadHTMLString_baseURL(&html, base.as_deref()) };
        }

        /// Scrolls the rendered document without taking keyboard focus.
        pub fn scroll_by(&self, delta: f32) {
            let script = format!("window.scrollBy(0, {delta});");
            let script = NSString::from_str(&script);
            // SAFETY: the script is a fixed numeric scroll command.
            unsafe {
                self.webview
                    .evaluateJavaScript_completionHandler(&script, None);
            }
        }

        /// Jumps to the top or bottom of the rendered document.
        pub fn scroll_to_edge(&self, end: bool) {
            let script = if end {
                "window.scrollTo(0, document.body.scrollHeight);"
            } else {
                "window.scrollTo(0, 0);"
            };
            let script = NSString::from_str(script);
            // SAFETY: the script is a fixed scroll command.
            unsafe {
                self.webview
                    .evaluateJavaScript_completionHandler(&script, None);
            }
        }
    }

    impl Drop for Rich {
        fn drop(&mut self) {
            // The app is quitting on the main thread when this runs.
            // SAFETY: called on the main thread at teardown.
            if let Some(superview) = unsafe { self.webview.superview() } {
                self.webview.removeFromSuperview();
                let _ = superview;
            }
        }
    }

    /// Converts a top-left window rect's vertical origin into the superview's
    /// coordinate space. Flipped NSViews (like WinitView) already have top-left
    /// origins; non-flipped NSViews measure from the bottom.
    fn webview_origin_y(y: f32, h: f32, view_h: f32, is_flipped: bool) -> f32 {
        if is_flipped { y } else { view_h - y - h }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn webview_origin_respects_flipped_superviews() {
            assert_eq!(webview_origin_y(44.0, 716.0, 760.0, true), 44.0);
            assert_eq!(webview_origin_y(44.0, 716.0, 760.0, false), 0.0);
            assert_eq!(webview_origin_y(100.0, 500.0, 760.0, true), 100.0);
            assert_eq!(webview_origin_y(100.0, 500.0, 760.0, false), 160.0);
        }

        #[test]
        fn only_the_initial_main_document_loads() {
            let base = "https://app.hey.com/topics/1";
            assert!(navigation_is_allowed(
                WKNavigationType::Other,
                true,
                Some(base),
                base
            ));
            assert!(navigation_is_allowed(
                WKNavigationType::Other,
                true,
                Some("about:blank"),
                base
            ));
            assert!(!navigation_is_allowed(
                WKNavigationType::LinkActivated,
                true,
                Some(base),
                base
            ));
            assert!(!navigation_is_allowed(
                WKNavigationType::FormSubmitted,
                true,
                Some(base),
                base
            ));
            assert!(!navigation_is_allowed(
                WKNavigationType::Other,
                false,
                Some(base),
                base
            ));
            assert!(!navigation_is_allowed(
                WKNavigationType::Other,
                true,
                Some("https://evil.example/"),
                base
            ));
        }
    }
}

#[cfg(target_os = "macos")]
pub use imp::Rich;

/// Off macOS there is no attached webview; callers fall back to the browser.
#[cfg(not(target_os = "macos"))]
pub struct Rich;

#[cfg(not(target_os = "macos"))]
impl Rich {
    pub fn attach(
        _window: &rune::WindowHandle,
        _open_link: std::sync::Arc<dyn Fn(String) + Send + Sync>,
    ) -> Result<Rich, String> {
        Err("the rendered view is macOS-only for now".to_owned())
    }

    pub fn show(&self, _rect: [f32; 4]) {}

    pub fn hide(&self) {}

    pub fn load(&self, _html: &str, _base_url: &str) {}

    pub fn scroll_by(&self, _delta: f32) {}

    pub fn scroll_to_edge(&self, _end: bool) {}
}
