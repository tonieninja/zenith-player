// Pęk kluczy wprost przez D-Bus, bo `secret-tool` na Debianie i pochodnych siedzi w osobnej paczce.
// shortcut: KWallet (Chrome na KDE) ma własne API i nie jest tu czytany, dodać po pierwszym zgłoszeniu
use std::collections::HashMap;

use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

const DEST: &str = "org.freedesktop.secrets";
const ROOT: &str = "/org/freedesktop/secrets";

type Paths = Vec<OwnedObjectPath>;
// sesja, parametry szyfru, hasło, typ treści
type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

/// Hasło przeglądarki po atrybucie `application`; zablokowany pęk sam pyta o odblokowanie.
pub fn lookup(conn: &Connection, application: &str) -> zbus::Result<Option<Vec<u8>>> {
    let service = Proxy::new(conn, DEST, ROOT, "org.freedesktop.Secret.Service")?;
    let wanted = HashMap::from([("application", application)]);
    let (mut items, locked): (Paths, Paths) = service.call("SearchItems", &(wanted,))?;
    if items.is_empty() && !locked.is_empty() {
        let (_, prompt): (Paths, OwnedObjectPath) = service.call("Unlock", &(&locked,))?;
        if prompt.as_str() != "/" && !confirmed(conn, &prompt)? {
            return Ok(None);
        }
        items = locked;
    }
    let Some(item) = items.first() else {
        return Ok(None);
    };
    // „plain”: hasło idzie lokalną magistralą, którą i tak czyta tylko ten użytkownik
    let (_, session): (OwnedValue, OwnedObjectPath) =
        service.call("OpenSession", &("plain", Value::from("")))?;
    let item = Proxy::new(conn, DEST, item, "org.freedesktop.Secret.Item")?;
    let ((_, _, value, _),): (Secret,) = item.call("GetSecret", &(session,))?;
    Ok(Some(value))
}

fn confirmed(conn: &Connection, prompt: &OwnedObjectPath) -> zbus::Result<bool> {
    let prompt = Proxy::new(conn, DEST, prompt, "org.freedesktop.Secret.Prompt")?;
    let mut done = prompt.receive_signal("Completed")?;
    prompt.call::<_, _, ()>("Prompt", &("",))?;
    let Some(signal) = done.next() else {
        return Ok(false);
    };
    let (dismissed, _): (bool, OwnedValue) = signal.body().deserialize()?;
    Ok(!dismissed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use zbus::blocking::connection::Builder;
    use zbus::object_server::SignalEmitter;
    use zbus::AuthMechanism;

    fn path(p: &str) -> OwnedObjectPath {
        OwnedObjectPath::try_from(p).unwrap()
    }

    struct Service(Arc<AtomicBool>);

    #[zbus::interface(name = "org.freedesktop.Secret.Service")]
    impl Service {
        fn search_items(&self, attributes: HashMap<String, String>) -> (Paths, Paths) {
            let hit = match attributes.get("application").map(String::as_str) {
                Some("chrome") => vec![path("/item")],
                _ => Vec::new(),
            };
            if self.0.load(Ordering::SeqCst) {
                (Vec::new(), hit)
            } else {
                (hit, Vec::new())
            }
        }

        fn unlock(&self, _objects: Paths) -> (Paths, OwnedObjectPath) {
            (Vec::new(), path("/prompt"))
        }

        fn open_session(&self, kind: &str, _input: Value<'_>) -> (OwnedValue, OwnedObjectPath) {
            assert_eq!(kind, "plain");
            (Value::from("").try_to_owned().unwrap(), path("/session"))
        }
    }

    struct Item(Arc<AtomicBool>);

    #[zbus::interface(name = "org.freedesktop.Secret.Item")]
    impl Item {
        fn get_secret(&self, session: OwnedObjectPath) -> zbus::fdo::Result<(Secret,)> {
            if self.0.load(Ordering::SeqCst) {
                return Err(zbus::fdo::Error::AccessDenied("locked".into()));
            }
            let value = b"pass word\n".to_vec();
            Ok(((session, Vec::new(), value, "text/plain".into()),))
        }
    }

    struct Prompt {
        locked: Arc<AtomicBool>,
        dismiss: bool,
    }

    #[zbus::interface(name = "org.freedesktop.Secret.Prompt")]
    impl Prompt {
        async fn prompt(
            &self,
            _window: &str,
            #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        ) -> zbus::fdo::Result<()> {
            self.locked.store(self.dismiss, Ordering::SeqCst);
            Self::completed(&emitter, self.dismiss, Value::from("")).await?;
            Ok(())
        }

        #[zbus(signal)]
        async fn completed(
            emitter: &SignalEmitter<'_>,
            dismissed: bool,
            result: Value<'_>,
        ) -> zbus::Result<()>;
    }

    // atrapa na gołym połączeniu: test nie dotyka prawdziwego pęku kluczy
    #[allow(deprecated)]
    fn ask(locked: bool, dismiss: bool, application: &str) -> Option<Vec<u8>> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, _) = listener.accept().unwrap();
        let locked = Arc::new(AtomicBool::new(locked));
        let serve = std::thread::spawn(move || {
            Builder::tcp_stream(server)
                .auth_mechanism(AuthMechanism::Anonymous)
                .server(zbus::Guid::generate())
                .unwrap()
                .p2p()
                .serve_at(ROOT, Service(locked.clone()))
                .unwrap()
                .serve_at("/item", Item(locked.clone()))
                .unwrap()
                .serve_at("/prompt", Prompt { locked, dismiss })
                .unwrap()
                .build()
                .unwrap()
        });
        let conn = Builder::tcp_stream(client)
            .auth_mechanism(AuthMechanism::Anonymous)
            .p2p()
            .build()
            .unwrap();
        let _serving = serve.join().unwrap();
        lookup(&conn, application).unwrap()
    }

    #[test]
    fn reads_the_password_without_secret_tool() {
        assert_eq!(
            ask(false, false, "chrome").as_deref(),
            Some(&b"pass word\n"[..])
        );
        assert_eq!(ask(false, false, "brave"), None);
    }

    #[test]
    fn a_locked_keyring_asks_first() {
        assert!(ask(true, false, "chrome").is_some());
        assert_eq!(ask(true, true, "chrome"), None);
    }
}
