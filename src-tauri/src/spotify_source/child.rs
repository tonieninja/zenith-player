//! Proces rozmawiający ze Spotify przez librespot: loguje własne konto i oddaje klucz oraz adresy utworu.
use std::io::Write;
use std::time::Duration;

use librespot_core::audio_key::AudioKeyError;
use librespot_core::authentication::Credentials;
use librespot_core::cdn_url::CdnUrl;
use librespot_core::error::ErrorKind;
use librespot_core::{Error, FileId, Session, SessionConfig, SpotifyId, SpotifyUri};
use librespot_protocol::authentication::AuthenticationType;
use librespot_protocol::metadata::audio_file::Format;
use librespot_protocol::metadata::Track as Meta;
use protobuf::Message;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio::time::timeout;

use super::{Login, Said, Track, Why};

pub(super) const FLAG: &str = "--spotify";
const CONNECT: Duration = Duration::from_secs(15);
// rodzaj konta przychodzi osobnym pakietem, zaraz po zalogowaniu
const KIND: Duration = Duration::from_secs(5);
/// Po tylu minutach bez pytań proces oddaje pamięć; następny utwór ze Spotify uruchomi go znowu.
const IDLE: Duration = Duration::from_secs(10 * 60);
const BEST: [Format; 3] = [
    Format::OGG_VORBIS_320,
    Format::OGG_VORBIS_160,
    Format::OGG_VORBIS_96,
];

/// Zapisane logowanie; stały numer urządzenia, żeby Spotify nie widziało nowego przy każdym starcie.
#[derive(Serialize, Deserialize)]
struct Account {
    device: String,
    login: Credentials,
}

pub fn run_child() -> bool {
    if std::env::args().nth(1).as_deref() != Some(FLAG) {
        return false;
    }
    // librespot włącza w rustls drugą kryptografię, więc domyślną trzeba wskazać
    let _ = crate::cast::provider().install_default();
    let (tx, lines) = mpsc::channel(8);
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            if tx.blocking_send(line).is_err() {
                return;
            }
        }
        // aplikacja zamknęła wejście albo sama zniknęła
        std::process::exit(0)
    });
    // jeden wątek: librespot nie zdąży zakończyć programu, zanim odpowiedź wyjdzie na wyjście
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    if let Ok(rt) = rt {
        if let Err(why) = rt.block_on(serve(lines)) {
            say(&Said::Down(why));
        }
    }
    true
}

fn say(s: &Said) {
    let mut line = serde_json::to_vec(s).unwrap_or_default();
    line.push(b'\n');
    let mut out = std::io::stdout().lock();
    if out.write_all(&line).and_then(|_| out.flush()).is_err() {
        std::process::exit(0);
    }
}

async fn serve(mut lines: mpsc::Receiver<String>) -> Result<(), Why> {
    let first = lines.recv().await.ok_or(Why::Network)?;
    let login: Login = serde_json::from_str(&first).map_err(|_| Why::Login)?;
    let session = connect(login).await?;
    let account = Account {
        device: session.device_id().into(),
        login: Credentials {
            username: Some(session.username()),
            auth_type: AuthenticationType::AUTHENTICATION_STORED_SPOTIFY_CREDENTIALS,
            auth_data: session.auth_data(),
        },
    };
    say(&Said::Ready(
        serde_json::to_value(account).map_err(|_| Why::Login)?,
    ));
    while let Ok(Some(id)) = timeout(IDLE, lines.recv()).await {
        let found = find(&session, &id).await.map_err(|e| why(&e));
        // zerwanej sesji librespot nie odnowi; następne pytanie dostanie świeży proces
        if session.is_invalid() && found.is_err() {
            return Err(Why::Network);
        }
        say(&Said::Track(id, found));
    }
    Ok(())
}

async fn connect(login: Login) -> Result<Session, Why> {
    let mut config = SessionConfig::default();
    let account = match login {
        Login::Token(t) => Credentials::with_access_token(t),
        Login::Saved(v) => {
            let saved: Account = serde_json::from_value(v).map_err(|_| Why::Login)?;
            config.device_id = saved.device;
            saved.login
        }
    };
    // bez pamięci podręcznej librespota: ani dźwięk, ani dane logowania nie trafiają przez nią na dysk
    let session = Session::new(config, None);
    let login = timeout(CONNECT, session.connect(account, false)).await;
    login.map_err(|_| Why::Network)?.map_err(|e| why(&e))?;
    // przy koncie bez Premium librespot kończy tu cały proces z kodem 1
    let kind = async {
        while session.get_user_attribute("type").is_none() && !session.is_invalid() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let _ = timeout(KIND, kind).await;
    match session.is_invalid() {
        true => Err(Why::Network),
        false => Ok(session),
    }
}

fn why(e: &Error) -> Why {
    let text = e.to_string();
    say(&Said::Log(text.clone()));
    if let Some(AudioKeyError::AesKey) = e.error.downcast_ref() {
        return Why::Refused;
    }
    match e.kind {
        // typów tych dwóch odmów librespot nie wystawia
        ErrorKind::PermissionDenied if text.contains("Premium") => Why::Premium,
        ErrorKind::FailedPrecondition if text.contains("INVALID_CREDENTIALS") => Why::Login,
        ErrorKind::PermissionDenied | ErrorKind::Unauthenticated => Why::Login,
        ErrorKind::NotFound | ErrorKind::InvalidArgument => Why::Gone,
        _ => Why::Network,
    }
}

async fn find(session: &Session, id: &str) -> Result<Track, Error> {
    let id = SpotifyId::from_base62(id)?;
    let meta = session
        .spclient()
        .get_track_metadata(&SpotifyUri::Track { id })
        .await?;
    let (id, file) = best(&Meta::parse_from_bytes(&meta)?)
        .ok_or_else(|| Error::not_found("no Ogg file for this track"))?;
    let cdn = CdnUrl::new(file);
    let (key, cdn) = tokio::join!(
        session.audio_key().request(id, file),
        cdn.resolve_audio(session)
    );
    Ok(Track {
        key: key?.0,
        urls: cdn?.try_get_urls()?.into_iter().map(Into::into).collect(),
    })
}

/// Najlepszy plik Ogg; utwór niedostępny w tym kraju bywa pusty, a pliki ma jego inne wydanie.
fn best(t: &Meta) -> Option<(SpotifyId, FileId)> {
    std::iter::once(t).chain(&t.alternative).find_map(|t| {
        let file = |f: &Format| t.file.iter().find(|x| x.has_format() && x.format() == *f);
        let file = BEST.iter().find_map(file)?;
        let id = SpotifyId::from_raw(t.gid()).ok()?;
        (file.file_id().len() == 20).then(|| (id, FileId::from_raw(file.file_id())))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use librespot_protocol::metadata::AudioFile;

    fn track(gid: u8, files: &[(Format, u8)]) -> Meta {
        let mut t = Meta::new();
        t.set_gid(vec![gid; 16]);
        for (format, id) in files {
            let mut f = AudioFile::new();
            f.set_format(*format);
            f.set_file_id(vec![*id; 20]);
            t.file.push(f);
        }
        t
    }

    #[test]
    fn the_best_ogg_file_wins_also_from_another_release() {
        use Format::*;
        let mut t = track(1, &[(MP3_320, 1), (OGG_VORBIS_160, 2), (OGG_VORBIS_320, 3)]);
        assert_eq!(best(&t).unwrap().1, FileId([3; 20]));
        t.file.clear();
        assert!(best(&t).is_none());
        t.alternative.push(track(2, &[(AAC_48, 4)]));
        t.alternative.push(track(5, &[(OGG_VORBIS_96, 6)]));
        let (id, file) = best(&t).unwrap();
        assert_eq!((id.to_raw(), file), ([5; 16], FileId([6; 20])));
    }

    #[test]
    fn a_refusal_names_its_reason() {
        let no = |text: &str| why(&Error::permission_denied(text.to_string()));
        assert_eq!(no("Premium account required"), Why::Premium);
        assert_eq!(no("Bad credentials"), Why::Login);
        assert_eq!(why(&Error::not_found("x")), Why::Gone);
        assert_eq!(why(&Error::unavailable("x")), Why::Network);
        assert_eq!(why(&AudioKeyError::AesKey.into()), Why::Refused);
        assert_eq!(why(&AudioKeyError::Timeout.into()), Why::Network);
    }
}
