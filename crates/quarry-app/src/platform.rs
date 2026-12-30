//! Hover while another app is active (macOS).
//!
//! On macOS, winit only receives mouse-moved events while its window is the
//! key window, and AppKit only applies a window's cursor while its app is
//! active. So when the user hovers Quarry while working in another app (a
//! terminal beside it, say), buttons neither highlight nor show the
//! pointing hand. [`BackgroundHover::install`] adds a tracking area that keeps
//! mouse moves coming while inactive, and [`BackgroundHover::update`] then
//! sets egui's cursor directly, the way browsers do for background windows.
//! Elsewhere both are no-ops.

use eframe::egui;

#[derive(Default)]
pub struct BackgroundHover {
    #[cfg(target_os = "macos")]
    view: Option<objc2::rc::Retained<objc2_app_kit::NSView>>,
}

impl BackgroundHover {
    /// Starts tracking the mouse over the window even while the app is inactive.
    pub fn install(window: &impl raw_window_handle::HasWindowHandle) -> Self {
        #[cfg(target_os = "macos")]
        {
            Self { view: mac::install(window) }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = window;
            Self::default()
        }
    }

    /// Call once per frame after all widgets chose their cursor.
    pub fn update(&self, ctx: &egui::Context) {
        #[cfg(target_os = "macos")]
        if let Some(view) = &self.view {
            mac::update(view, ctx.output(|o| o.cursor_icon));
        }
        #[cfg(not(target_os = "macos"))]
        let _ = ctx;
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use eframe::egui::CursorIcon;
    use objc2::rc::Retained;
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSCursor, NSTrackingArea, NSTrackingAreaOptions, NSView};
    use objc2_foundation::NSRect;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    pub fn install(window: &impl HasWindowHandle) -> Option<Retained<NSView>> {
        let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else { return None };
        // SAFETY: eframe hands out its live content view; we keep our own retain.
        let view: Retained<NSView> = unsafe { Retained::retain(handle.ns_view.as_ptr().cast())? };
        let options = NSTrackingAreaOptions::MouseMoved
            | NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::ActiveAlways
            | NSTrackingAreaOptions::InVisibleRect;
        // SAFETY: the view owns the area and outlives it; winit's view
        // already handles the `mouseMoved:` / `mouseEntered:` / `mouseExited:`
        // messages it sends.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::ZERO,
                options,
                Some(&view),
                None,
            )
        };
        view.addTrackingArea(&area);
        allow_background_cursor();
        Some(view)
    }

    /// AppKit ignores `-[NSCursor set]` from an inactive app unless the
    /// window-server connection opts in. Chromium (Chrome, VS Code, …) sets
    /// this same property; it is not public API, so failures are ignored.
    fn allow_background_cursor() {
        use objc2_foundation::{NSNumber, NSString};
        #[link(name = "CoreGraphics", kind = "framework")]
        unsafe extern "C" {
            fn _CGSDefaultConnection() -> i32;
            fn CGSSetConnectionProperty(
                cid: i32,
                target: i32,
                key: *const std::ffi::c_void,
                value: *const std::ffi::c_void,
            ) -> i32;
        }
        let key = NSString::from_str("SetsCursorInBackground");
        // `@YES` is toll-free bridged to `kCFBooleanTrue`.
        let yes = NSNumber::new_bool(true);
        // SAFETY: plain C calls with valid CF objects that outlive them.
        unsafe {
            let cid = _CGSDefaultConnection();
            CGSSetConnectionProperty(cid, cid, (&*key as *const NSString).cast(), (&*yes as *const NSNumber).cast());
        }
    }

    pub fn update(view: &NSView, icon: CursorIcon) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        if NSApplication::sharedApplication(mtm).isActive() {
            return; // winit's cursor rects apply.
        }
        // Only while the pointer is really over our view: a repaint (e.g. a
        // spinner) must not change the cursor over another app's window.
        let Some(window) = view.window() else { return };
        let point = view.convertPoint_fromView(window.mouseLocationOutsideOfEventStream(), None);
        let b = view.bounds();
        let inside = point.x >= b.origin.x
            && point.y >= b.origin.y
            && point.x <= b.origin.x + b.size.width
            && point.y <= b.origin.y + b.size.height;
        if !inside || !window.isVisible() {
            return;
        }
        let cursor = match icon {
            CursorIcon::PointingHand => NSCursor::pointingHandCursor(),
            CursorIcon::Text => NSCursor::IBeamCursor(),
            #[allow(deprecated)]
            CursorIcon::ResizeHorizontal
            | CursorIcon::ResizeColumn
            | CursorIcon::ResizeEast
            | CursorIcon::ResizeWest => NSCursor::resizeLeftRightCursor(),
            #[allow(deprecated)]
            CursorIcon::ResizeVertical | CursorIcon::ResizeRow | CursorIcon::ResizeNorth | CursorIcon::ResizeSouth => {
                NSCursor::resizeUpDownCursor()
            }
            _ => NSCursor::arrowCursor(),
        };
        cursor.set();
    }
}
