// „Granie prosto ze Spotify” w Ustawieniach: ostrzeżenie, logowanie w przeglądarce i powód, gdy Spotify odmawia.
use crate::toast::{self, Tone};
use crate::ui::SetRow;
use std::cell::Cell;
use zenith_player_lib::{self as zp, spotify_source as source, spotify_source::Why};

pub const ID: &str = "spotify-play";

thread_local! {
    // logowania czekające na przeglądarkę; ponowne włączenie wypiera poprzednie, które kończy się po cichu
    static WAITING: Cell<u32> = const { Cell::new(0) };
    static FAILED: Cell<Option<Why>> = const { Cell::new(None) };
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

pub fn fill(r: &mut SetRow) {
    r.kind = 1;
    r.on = source::on();
    let key = match FAILED.get().or_else(source::trouble) {
        _ if WAITING.get() > 0 => return r.note = tr("pmSpotifyWaiting").into(),
        Some(Why::Premium) => "spotifyPlayPremium",
        Some(Why::Login) => "spotifyPlayLogin",
        Some(Why::Refused) => "spotifyPlayRefused",
        Some(Why::Proxy) => "spotifyPlayProxy",
        Some(Why::Network) => "lyrReasonNetwork",
        Some(Why::Gone) | None => return,
    };
    (r.note, r.tone) = (tr(key).into(), 2);
}

pub fn toggle() {
    FAILED.set(None);
    if source::on() {
        return source::sign_out();
    }
    let ask = crate::library::Ask {
        title: tr("spotifyPlay"),
        text: tr("spotifyPlayRisk"),
        ok: tr("spotifyPlayOk"),
        danger: true,
        ..Default::default()
    };
    crate::library::ask_free(ask, |_, which| {
        if which == 1 {
            sign_in();
        }
    });
}

fn sign_in() {
    WAITING.set(WAITING.get() + 1);
    crate::settings::refresh();
    let task = zp::rt::spawn(source::sign_in(crate::settings::open_url));
    let _ = slint::spawn_local(async move {
        let got = task.await.unwrap_or(Err(Why::Network));
        WAITING.set(WAITING.get() - 1);
        match got {
            Ok(true) => toast::push(&tr("pmSpotifyConnected"), Tone::Success),
            Ok(false) => {}
            Err(why) => FAILED.set(Some(why)),
        }
        crate::settings::refresh();
    });
}
