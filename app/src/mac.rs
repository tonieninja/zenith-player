//! Zdarzenia macOS, których winit nie przekazuje: pliki z Findera i klik w ikonę w Docku przy schowanym oknie.
use objc2::ffi::class_addMethod;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{sel, MainThreadMarker};
use objc2_app_kit::NSApplication;
use objc2_foundation::{ns_string, NSArray, NSDateFormatter, NSLocale, NSURL};
use std::sync::OnceLock;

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

/// „j” w szablonie to godzina zapisana tak, jak chce region użytkownika.
pub fn twelve_hours() -> bool {
    let locale = NSLocale::currentLocale();
    let format = NSDateFormatter::dateFormatFromTemplate_options_locale(ns_string!("j"), 0, Some(&locale));
    format.is_some_and(|f| f.to_string().contains('a'))
}
