//! Zdarzenia macOS, których winit nie przekazuje: pliki z Findera i klik w ikonę w Docku przy schowanym oknie.
use objc2::ffi::class_addMethod;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{sel, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSView, NSWindowButton, NSWindowStyleMask};
use objc2_foundation::{ns_string, NSArray, NSDateFormatter, NSLocale, NSPoint, NSRect, NSURL};
use slint::ComponentHandle;
use std::sync::OnceLock;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// Szerokość z marginesami, której potrzebują trzy przyciski okna, w punktach.
pub const LIGHTS: f32 = 80.0;

static SHOW: OnceLock<fn()> = OnceLock::new();

type OpenUrls = extern "C-unwind" fn(&AnyObject, Sel, &AnyObject, &NSArray<NSURL>);
type Reopen = extern "C-unwind" fn(&AnyObject, Sel, &AnyObject, Bool) -> Bool;

/// Po kolejce zdarzeń, bo AppKit woła to w środku własnej obsługi okna.
fn show() {
    if let Some(show) = SHOW.get() {
        let _ = slint::invoke_from_event_loop(show);
    }
}

extern "C-unwind" fn open_urls(_: &AnyObject, _: Sel, _: &AnyObject, urls: &NSArray<NSURL>) {
    // pierwszy argument to zawsze nazwa programu
    let mut args = vec![String::new()];
    args.extend(urls.iter().filter_map(|u| u.absoluteString()).map(|u| u.to_string()));
    if zenith_player_lib::second_launch(&args, "/") {
        show();
    }
}

extern "C-unwind" fn reopen(_: &AnyObject, _: Sel, _: &AnyObject, visible: Bool) -> Bool {
    if !visible.as_bool() {
        show();
    }
    Bool::YES
}

/// Dopisuje obie metody do delegata winit: innego mieć nie wolno, bo winit szuka w nim swojego stanu.
pub fn install(on_show: fn()) {
    let _ = SHOW.set(on_show);
    let Some(app) = MainThreadMarker::new().map(NSApplication::sharedApplication) else {
        return;
    };
    let Some(delegate) = app.delegate() else {
        return;
    };
    // SAFETY: delegat żyje do końca procesu, a podpisy funkcji odpowiadają metodom NSApplicationDelegate
    unsafe {
        let object = &*Retained::as_ptr(&delegate).cast::<AnyObject>();
        let class = (object.class() as *const AnyClass).cast_mut();
        let open = std::mem::transmute::<OpenUrls, Imp>(open_urls);
        class_addMethod(class, sel!(application:openURLs:), open, c"v@:@@".as_ptr());
        let again = std::mem::transmute::<Reopen, Imp>(reopen);
        class_addMethod(class, sel!(applicationShouldHandleReopen:hasVisibleWindows:), again, c"B@:@B".as_ptr());
    }
    // AppKit sprawdza, co umie delegat, tylko przy jego ustawianiu
    app.setDelegate(None);
    app.setDelegate(Some(&delegate));
}

/// Ikona w pasku menu, w Docku albo w obu miejscach; bez ikony w pasku menu ta w Docku zostaje zawsze.
pub fn places() {
    let bar = crate::settings::plugin_on("system-tray");
    crate::tray::set_shown(bar);
    let Some(app) = MainThreadMarker::new().map(NSApplication::sharedApplication) else { return };
    let dock = !bar || crate::plugin_opts::flag("zenith_dock_icon", true);
    let policy = if dock { NSApplicationActivationPolicy::Regular } else { NSApplicationActivationPolicy::Accessory };
    if app.activationPolicy() != policy {
        app.setActivationPolicy(policy);
        // zmiana zabiera oknu pierwszy plan
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
}

/// Trzy przyciski okna w połowie wysokości naszego paska. Wołane po każdym zdarzeniu, bo AppKit przy zmianie rozmiaru,
/// motywu i po pełnym ekranie odkłada je na swoje miejsce.
pub fn lights(w: &crate::ui::AppWindow, win: &winit::window::Window) {
    let zoom = w.window().scale_factor() / win.scale_factor() as f32;
    w.set_lights(LIGHTS / zoom);
    let Ok(RawWindowHandle::AppKit(handle)) = win.window_handle().map(|h| h.as_raw()) else { return };
    // SAFETY: żywy widok tego okna, a zdarzenia przychodzą w głównym wątku
    let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
    let Some(window) = view.window() else { return };
    if window.styleMask().contains(NSWindowStyleMask::FullScreen) {
        return;
    }
    let kinds = [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton];
    let [Some(close), Some(mini), Some(full)] = kinds.map(|b| window.standardWindowButton(b)) else { return };
    // SAFETY: widoki czytane w głównym wątku
    let Some(bar) = (unsafe { close.superview() }) else { return };
    // SAFETY: jak wyżej
    let Some(holder) = (unsafe { bar.superview() }) else { return };
    let height = f64::from(w.get_lights_h() * zoom);
    let mut frame = holder.frame();
    let own = close.frame();
    let margin = (height - own.size.height) / 2.0;
    let step = mini.frame().origin.x - own.origin.x;
    let place = |n: f64| {
        let x = margin + n * step.abs();
        let mirrored = i_slint_core::mirrored();
        NSPoint::new(if mirrored { frame.size.width - x - own.size.width } else { x }, margin)
    };
    if frame.size.height == height && own.origin == place(0.0) {
        return;
    }
    let places = [place(0.0), place(1.0), place(2.0)];
    frame.origin.y = window.frame().size.height - height;
    frame.size.height = height;
    holder.setFrame(frame);
    bar.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), frame.size));
    for (button, at) in [close, mini, full].iter().zip(places) {
        button.setFrameOrigin(at);
    }
}

/// „j” w szablonie to godzina zapisana tak, jak chce region użytkownika.
pub fn twelve_hours() -> bool {
    let locale = NSLocale::currentLocale();
    let format = NSDateFormatter::dateFormatFromTemplate_options_locale(ns_string!("j"), 0, Some(&locale));
    format.is_some_and(|f| f.to_string().contains('a'))
}
