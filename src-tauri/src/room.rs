use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Query, State,
    },
    response::IntoResponse,
    routing::get,
    Router,
};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::OnceCell;

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RoomState {
    pub track_id: String,
    pub title: String,
    pub artist: String,
    pub cover_url: Option<String>,
    pub position: f64,
    pub is_playing: bool,
    pub host_id: String,
    #[serde(default)]
    pub sent_at: Option<u64>,
}

struct RoomInner {
    code: String,
    state: Option<RoomState>,
    clients: HashSet<u64>,
}

struct Hub {
    room: Mutex<Option<RoomInner>>,
    next_id: Mutex<u64>,
    tx: tokio::sync::broadcast::Sender<String>,
}

lazy_static::lazy_static! {
    static ref HUB: Arc<Hub> = {
        let (tx, _) = tokio::sync::broadcast::channel(64);
        Arc::new(Hub {
            room: Mutex::new(None),
            next_id: Mutex::new(1),
            tx,
        })
    };
}

static WS_PORT: OnceCell<u16> = OnceCell::const_new();

fn gen_code() -> String {
    const ALPH: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut bytes = [0u8; 6];
    if getrandom::getrandom(&mut bytes).is_err() {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        for (i, b) in bytes.iter_mut().enumerate() {
            *b = ((seed >> (i * 8)) & 0xFF) as u8;
        }
    }
    bytes
        .iter()
        .map(|&b| ALPH[(b as usize) % ALPH.len()] as char)
        .collect()
}

async fn ensure_ws_server() -> Result<u16, String> {
    let port = *WS_PORT
        .get_or_try_init(|| async {
            let listener = match tokio::net::TcpListener::bind("127.0.0.1:18765").await {
                Ok(l) => l,
                Err(_) => tokio::net::TcpListener::bind("127.0.0.1:0")
                    .await
                    .map_err(|e| e.to_string())?,
            };

            let port = listener.local_addr().map_err(|e| e.to_string())?.port();

            // tylko /ws: każda inna trasa bez kontroli Origin zdradzałaby stronom w przeglądarce, że Zenith działa
            let hub = HUB.clone();
            let app = Router::new().route("/ws", get(ws_handler)).with_state(hub);

            tokio::spawn(async move {
                if let Err(e) = axum::serve(listener, app).await {
                    crate::diag::error(format!("[Zenith] room ws error: {e}"));
                }
            });

            println!("[Zenith] listening-room ws on 127.0.0.1:{port}");
            Ok::<u16, String>(port)
        })
        .await?;
    Ok(port)
}

fn app_origin(o: &str) -> bool {
    matches!(
        o,
        "http://tauri.localhost" | "https://tauri.localhost" | "tauri://localhost"
    ) || (cfg!(debug_assertions) && o == "http://localhost:1420")
}

#[derive(Deserialize)]
struct WsQuery {
    code: String,
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    Query(q): Query<WsQuery>,
    State(hub): State<Arc<Hub>>,
    headers: axum::http::HeaderMap,
) -> axum::response::Response {
    // łączy się tylko sama aplikacja; cudza strona nie może zgadywać kodu ani sprawdzać, czy Zenith działa
    let origin_ok = headers
        .get(axum::http::header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .is_none_or(app_origin);
    let wanted = q.code.trim().to_uppercase();
    let code_ok = hub
        .room
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|r| r.code == wanted))
        .unwrap_or(false);
    if !origin_ok || !code_ok {
        return axum::http::StatusCode::FORBIDDEN.into_response();
    }
    ws.on_upgrade(move |socket| client_loop(socket, q.code, hub))
        .into_response()
}

async fn client_loop(socket: WebSocket, code: String, hub: Arc<Hub>) {
    let cleaned = code.trim().to_uppercase();
    let client_id = {
        let mut n = hub.next_id.lock().ok();
        let id = n
            .as_mut()
            .map(|x| {
                let v = **x;
                **x += 1;
                v
            })
            .unwrap_or(0);
        id
    };

    {
        let mut guard = match hub.room.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let Some(room) = guard.as_mut() else {
            return;
        };
        if room.code != cleaned {
            return;
        }
        room.clients.insert(client_id);
    }

    let mut rx = hub.tx.subscribe();
    let (mut sink, mut stream) = socket.split();

    let snapshot = hub.room.lock().ok().and_then(|guard| {
        guard
            .as_ref()
            .and_then(|room| room.state.as_ref())
            .and_then(|state| serde_json::to_string(state).ok())
    });
    if let Some(json) = snapshot {
        let _ = sink.send(Message::Text(json.into())).await;
    }

    loop {
        tokio::select! {
            msg = rx.recv() => {
                match msg {
                    Ok(json) => {
                        let still_in_room = hub
                            .room
                            .lock()
                            .ok()
                            .and_then(|guard| guard.as_ref().map(|room| room.code == cleaned))
                            .unwrap_or(false);
                        if !still_in_room {
                            break;
                        }
                        if sink.send(Message::Text(json.into())).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            incoming = stream.next() => {
                match incoming {
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(Message::Ping(p))) => {
                        let _ = sink.send(Message::Pong(p)).await;
                    }
                    _ => {}
                }
            }
        }
    }

    if let Ok(mut guard) = hub.room.lock() {
        if let Some(room) = guard.as_mut() {
            room.clients.remove(&client_id);
        }
    }
}

#[tauri::command]
pub async fn room_create() -> Result<String, String> {
    let _port = ensure_ws_server().await?;
    let code = gen_code();
    {
        let mut guard = HUB.room.lock().map_err(|e| e.to_string())?;
        *guard = Some(RoomInner {
            code: code.clone(),
            state: None,
            clients: HashSet::new(),
        });
    }
    Ok(code)
}

#[tauri::command]
pub async fn room_get_port() -> Result<u16, String> {
    WS_PORT
        .get()
        .copied()
        .ok_or_else(|| "room server not started".into())
}

#[tauri::command]
pub fn room_join(code: String) -> Result<bool, String> {
    let guard = HUB.room.lock().map_err(|e| e.to_string())?;
    if let Some(room) = guard.as_ref() {
        return Ok(room.code == code.trim().to_uppercase());
    }
    Ok(false)
}

#[tauri::command]
pub fn room_leave() -> Result<(), String> {
    let mut guard = HUB.room.lock().map_err(|e| e.to_string())?;
    *guard = None;
    drop(guard);
    // budzi pętle gości: widzą, że pokoju już nie ma, i zamykają gniazdo zamiast czekać na następny stan
    let _ = HUB.tx.send(String::new());
    Ok(())
}

#[tauri::command]
pub fn room_get_code() -> Result<Option<String>, String> {
    let guard = HUB.room.lock().map_err(|e| e.to_string())?;
    Ok(guard.as_ref().map(|r| r.code.clone()))
}

#[tauri::command]
pub fn room_peer_count() -> Result<usize, String> {
    let guard = HUB.room.lock().map_err(|e| e.to_string())?;
    Ok(guard.as_ref().map(|r| r.clients.len()).unwrap_or(0))
}

#[tauri::command]
pub fn room_broadcast(state: RoomState) -> Result<(), String> {
    let json = serde_json::to_string(&state).map_err(|e| e.to_string())?;
    {
        let mut guard = HUB.room.lock().map_err(|e| e.to_string())?;
        if let Some(room) = guard.as_mut() {
            room.state = Some(state.clone());
        } else {
            return Err("no active room".into());
        }
    }
    let _ = HUB.tx.send(json);
    crate::host::emit("zenith-room-sync", &state);
    crate::host::emit("zenith-room-peers", room_peer_count().unwrap_or(0));
    Ok(())
}

/// Bez okna JS gospodarz pokoju nadaje z silnika; gość potrzebuje okna WebView, więc tu go nie ma.
pub fn broadcast_headless(st: &serde_json::Value) {
    let Ok(mut guard) = HUB.room.lock() else {
        return;
    };
    let Some(room) = guard.as_mut() else {
        return;
    };
    // pokój z okna natywnego nie ma jeszcze stanu od JS, więc gospodarz dostaje stałe id
    let host = room
        .state
        .as_ref()
        .map_or_else(|| "zenith".to_string(), |s| s.host_id.clone());
    let Some(id) = st["track"]["id"].as_str() else {
        return;
    };
    let text = |k: &str| st["track"][k].as_str().unwrap_or("").to_string();
    let state = RoomState {
        track_id: id.to_string(),
        title: text("title"),
        artist: text("artist"),
        cover_url: st["track"]["cover"].as_str().map(str::to_string),
        position: st["position"].as_f64().unwrap_or(0.0),
        is_playing: st["playing"].as_bool().unwrap_or(false),
        host_id: host,
        sent_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .map(|d| d.as_millis() as u64),
    };
    if let Ok(json) = serde_json::to_string(&state) {
        room.state = Some(state);
        let _ = HUB.tx.send(json);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_app_origin() {
        assert!(super::app_origin("http://tauri.localhost"));
        assert!(super::app_origin("tauri://localhost"));
        assert!(!super::app_origin("http://evil-tauri.localhost"));
        assert!(!super::app_origin("https://evil.example"));
        assert!(!super::app_origin("null"));
    }
}
