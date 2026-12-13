// Pęk kluczy wprost przez D-Bus, bo `secret-tool` na Debianie i pochodnych siedzi w osobnej paczce.
// shortcut: hasła Chrome na starszym KDE leżą w KWallet poza tym API, dodać po pierwszym zgłoszeniu
use std::collections::HashMap;

use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

const DEST: &str = "org.freedesktop.secrets";
const ROOT: &str = "/org/freedesktop/secrets";

type Paths = Vec<OwnedObjectPath>;
// sesja, parametry szyfru, hasło, typ treści
type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    Secret(Vec<u8>),
    Missing,
    /// Użytkownik zamknął pytanie o odblokowanie.
    Refused,
}

/// Błąd mówi, że pęku kluczy w tym systemie nie ma, a nie że właśnie się nie otworzył.
pub fn absent(e: &zbus::Error) -> bool {
    let e = e.to_string();
    [
        "Error.ServiceUnknown",
        "Error.NameHasNoOwner",
        "Error.Spawn.",
    ]
    .iter()
    .any(|kind| e.contains(kind))
}

fn service(conn: &Connection) -> zbus::Result<Proxy<'_>> {
    Proxy::new(conn, DEST, ROOT, "org.freedesktop.Secret.Service")
}

// „plain”: hasło idzie lokalną magistralą, którą i tak czyta tylko ten użytkownik
fn session(service: &Proxy) -> zbus::Result<OwnedObjectPath> {
    let (_, session): (OwnedValue, OwnedObjectPath) =
        service.call("OpenSession", &("plain", Value::from("")))?;
    Ok(session)
}

fn unlock(conn: &Connection, service: &Proxy, locked: &Paths) -> zbus::Result<bool> {
    let (_, prompt): (Paths, OwnedObjectPath) = service.call("Unlock", &(locked,))?;
    confirmed(conn, &prompt)
}

/// Hasło po atrybucie `application`; zablokowany pęk sam pyta o odblokowanie.
pub fn lookup(conn: &Connection, application: &str) -> zbus::Result<Found> {
    let service = service(conn)?;
    let wanted = HashMap::from([("application", application)]);
    let (mut items, locked): (Paths, Paths) = service.call("SearchItems", &(wanted,))?;
    if items.is_empty() && !locked.is_empty() {
        if !unlock(conn, &service, &locked)? {
            return Ok(Found::Refused);
        }
        items = locked;
    }
    let Some(item) = items.first() else {
        return Ok(Found::Missing);
    };
    let item = Proxy::new(conn, DEST, item, "org.freedesktop.Secret.Item")?;
    let ((_, _, value, _),): (Secret,) = item.call("GetSecret", &(session(&service)?,))?;
    Ok(Found::Secret(value))
}

/// Dopisuje hasło do domyślnego pęku i oddaje to, co po zapisie w nim leży; None, gdy domyślnego pęku nie ma.
pub fn store(
    conn: &Connection,
    application: &str,
    label: &str,
    secret: &[u8],
) -> zbus::Result<Option<Found>> {
    let service = service(conn)?;
    let collection: OwnedObjectPath = service.call("ReadAlias", &("default",))?;
    if collection.as_str() == "/" {
        return Ok(None);
    }
    let locked = vec![collection.clone()];
    if !unlock(conn, &service, &locked)? {
        return Ok(Some(Found::Refused));
    }
    // KWallet nie pokazuje wpisów zamkniętego portfela, więc dopiero teraz wiadomo, że naszego nie ma
    match lookup(conn, application)? {
        Found::Missing => {}
        found => return Ok(Some(found)),
    }
    let about = HashMap::from([
        ("org.freedesktop.Secret.Item.Label", Value::from(label)),
        (
            "org.freedesktop.Secret.Item.Attributes",
            Value::from(HashMap::from([("application", application)])),
        ),
    ]);
    let text = "text/plain".to_string();
    let secret: Secret = (session(&service)?, Vec::new(), secret.to_vec(), text);
    let to = Proxy::new(conn, DEST, collection, "org.freedesktop.Secret.Collection")?;
    let (_, prompt): (OwnedObjectPath, OwnedObjectPath) =
        to.call("CreateItem", &(about, secret, true))?;
    if !confirmed(conn, &prompt)? {
        return Ok(Some(Found::Refused));
    }
    lookup(conn, application).map(Some)
}

fn confirmed(conn: &Connection, prompt: &OwnedObjectPath) -> zbus::Result<bool> {
    if prompt.as_str() == "/" {
        return Ok(true);
    }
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
    use std::sync::{Arc, Mutex};
    use zbus::blocking::connection::Builder;
    use zbus::object_server::SignalEmitter;
    use zbus::AuthMechanism;

    fn path(p: &str) -> OwnedObjectPath {
        OwnedObjectPath::try_from(p).unwrap()
    }

    #[derive(Default)]
    struct Vault {
        locked: bool,
        dismiss: bool,
        no_default: bool,
        items: Vec<(String, Vec<u8>)>,
    }
    type Shared = Arc<Mutex<Vault>>;

    struct Service(Shared);

    #[zbus::interface(name = "org.freedesktop.Secret.Service")]
    impl Service {
        fn search_items(&self, attributes: HashMap<String, String>) -> (Paths, Paths) {
            let v = self.0.lock().unwrap();
            let hit = v
                .items
                .iter()
                .position(|(app, _)| Some(app) == attributes.get("application"))
                .map(|i| path(&format!("/item{i}")))
                .into_iter()
                .collect();
            if v.locked {
                (Vec::new(), hit)
            } else {
                (hit, Vec::new())
            }
        }

        fn unlock(&self, objects: Paths) -> (Paths, OwnedObjectPath) {
            if self.0.lock().unwrap().locked {
                (Vec::new(), path("/prompt"))
            } else {
                (objects, path("/"))
            }
        }

        fn open_session(&self, kind: &str, _input: Value<'_>) -> (OwnedValue, OwnedObjectPath) {
            assert_eq!(kind, "plain");
            (Value::from("").try_to_owned().unwrap(), path("/session"))
        }

        fn read_alias(&self, name: &str) -> OwnedObjectPath {
            assert_eq!(name, "default");
            path(if self.0.lock().unwrap().no_default {
                "/"
            } else {
                "/login"
            })
        }
    }

    struct Collection(Shared);

    #[zbus::interface(name = "org.freedesktop.Secret.Collection")]
    impl Collection {
        fn create_item(
            &self,
            about: HashMap<String, OwnedValue>,
            secret: Secret,
            replace: bool,
        ) -> zbus::fdo::Result<(OwnedObjectPath, OwnedObjectPath)> {
            let mut v = self.0.lock().unwrap();
            if v.locked {
                return Err(zbus::fdo::Error::AccessDenied("locked".into()));
            }
            assert!(replace);
            let attributes = &about["org.freedesktop.Secret.Item.Attributes"];
            let attributes: HashMap<String, String> =
                attributes.try_clone().unwrap().try_into().unwrap();
            v.items.push((attributes["application"].clone(), secret.2));
            Ok((path("/item0"), path("/")))
        }
    }

    struct Item(Shared, usize);

    #[zbus::interface(name = "org.freedesktop.Secret.Item")]
    impl Item {
        fn get_secret(&self, session: OwnedObjectPath) -> zbus::fdo::Result<(Secret,)> {
            let v = self.0.lock().unwrap();
            if v.locked {
                return Err(zbus::fdo::Error::AccessDenied("locked".into()));
            }
            let value = v.items[self.1].1.clone();
            Ok(((session, Vec::new(), value, "text/plain".into()),))
        }
    }

    struct Prompt(Shared);

    #[zbus::interface(name = "org.freedesktop.Secret.Prompt")]
    impl Prompt {
        async fn prompt(
            &self,
            _window: &str,
            #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        ) -> zbus::fdo::Result<()> {
            let dismissed = {
                let mut v = self.0.lock().unwrap();
                v.locked = v.dismiss;
                v.dismiss
            };
            Self::completed(&emitter, dismissed, Value::from("")).await?;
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
    fn with<T>(vault: Vault, f: impl FnOnce(&Connection) -> T) -> (T, Vault) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, _) = listener.accept().unwrap();
        let vault = Arc::new(Mutex::new(vault));
        let v = vault.clone();
        let serve = std::thread::spawn(move || {
            Builder::tcp_stream(server)
                .auth_mechanism(AuthMechanism::Anonymous)
                .server(zbus::Guid::generate())
                .unwrap()
                .p2p()
                .serve_at(ROOT, Service(v.clone()))
                .unwrap()
                .serve_at("/login", Collection(v.clone()))
                .unwrap()
                .serve_at("/item0", Item(v.clone(), 0))
                .unwrap()
                .serve_at("/prompt", Prompt(v))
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
        let got = f(&conn);
        let left = std::mem::take(&mut *vault.lock().unwrap());
        (got, left)
    }

    fn chrome(locked: bool, dismiss: bool) -> Vault {
        Vault {
            locked,
            dismiss,
            items: vec![("chrome".into(), b"pass word\n".to_vec())],
            ..Vault::default()
        }
    }

    #[test]
    fn reads_the_password_without_secret_tool() {
        let ask = |app| with(chrome(false, false), |c| lookup(c, app).unwrap()).0;
        assert_eq!(ask("chrome"), Found::Secret(b"pass word\n".to_vec()));
        assert_eq!(ask("brave"), Found::Missing);
    }

    #[test]
    fn a_locked_keyring_asks_first() {
        let ask = |dismiss| with(chrome(true, dismiss), |c| lookup(c, "chrome").unwrap()).0;
        assert!(matches!(ask(false), Found::Secret(_)));
        assert_eq!(ask(true), Found::Refused);
    }

    #[test]
    fn our_own_entry_is_written_once_and_read_back() {
        let save = |c: &Connection, s: &[u8]| store(c, "zenith", "Zenith", s).unwrap();
        let locked = Vault {
            locked: true,
            ..Vault::default()
        };
        let (got, left) = with(locked, |c| (save(c, b"one"), save(c, b"two")));
        let one = Some(Found::Secret(b"one".to_vec()));
        assert_eq!(got, (one.clone(), one));
        assert_eq!(left.items, vec![("zenith".into(), b"one".to_vec())]);
        let refused = Vault {
            locked: true,
            dismiss: true,
            ..Vault::default()
        };
        assert_eq!(with(refused, |c| save(c, b"x")).0, Some(Found::Refused));
        let bare = Vault {
            no_default: true,
            ..Vault::default()
        };
        assert_eq!(with(bare, |c| save(c, b"x")).0, None);
    }

    #[test]
    fn a_missing_service_is_not_a_locked_one() {
        let says = |name: &str| {
            let name = zbus::names::ErrorName::try_from(name).unwrap().into();
            let call = zbus::Message::method_call("/", "X").unwrap();
            let msg = call.build(&()).unwrap();
            absent(&zbus::Error::MethodError(name, None, msg))
        };
        assert!(says("org.freedesktop.DBus.Error.ServiceUnknown"));
        assert!(says("org.freedesktop.DBus.Error.Spawn.ExecFailed"));
        assert!(!says("org.freedesktop.DBus.Error.NoReply"));
        assert!(!says("org.freedesktop.Secret.Error.IsLocked"));
    }
}
