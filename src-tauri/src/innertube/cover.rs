//! Własna okładka playlisty: ten sam dwustopniowy upload, którego używa strona YouTube Music.

use std::io::Cursor;

use image::{DynamicImage, ImageDecoder, ImageReader};
use serde_json::{json, Value};

use super::parse::find_renderer;
use super::{change, Ctx, ORIGIN, SESSION_EXPIRED, UA};

const UPLOAD: &str = "/playlist_image_upload/playlist_custom_thumbnail";
const SIDE: u32 = 1200;
const MAX_FILE: u64 = 40 << 20;
// YouTube przyjmuje obraz do 2 MB
const MAX_UPLOAD: usize = 2_000_000;

/// Kwadrat ze środka obrazu jako JPEG; zdjęcia z telefonu obraca według EXIF.
fn square(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut dec = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_decoder()
        .ok()?;
    let turn = dec.orientation().ok()?;
    let mut img = DynamicImage::from_decoder(dec).ok()?;
    img.apply_orientation(turn);
    let side = img.width().min(img.height());
    let img = img.crop_imm(
        (img.width() - side) / 2,
        (img.height() - side) / 2,
        side,
        side,
    );
    let img = if side > SIDE {
        img.resize_exact(SIDE, SIDE, image::imageops::FilterType::CatmullRom)
    } else {
        img
    };
    let rgb = img.to_rgb8();
    [90, 75, 55].into_iter().find_map(|q| {
        let mut out = Vec::new();
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, q);
        rgb.write_with_encoder(enc).ok()?;
        (out.len() <= MAX_UPLOAD).then_some(out)
    })
}

pub(super) async fn send(
    ctx: &Ctx,
    url: &str,
    headers: &[(&str, &str)],
    body: impl Into<reqwest::Body>,
    secs: u64,
) -> Result<reqwest::Response, String> {
    let http = crate::player::client(UA, secs, false).ok_or("HTTP client unavailable")?;
    let mut req = http
        .post(url)
        .header("Origin", ORIGIN)
        .header("X-Origin", ORIGIN)
        .header("Cookie", &ctx.cookie)
        .header("Authorization", ctx.authorization())
        .header("X-Goog-Upload-Protocol", "resumable");
    for (k, v) in ctx.who.headers() {
        req = req.header(k, v);
    }
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let res = req.body(body).send().await.map_err(|e| e.to_string())?;
    match res.status().as_u16() {
        200..=299 => Ok(res),
        401 => Err(SESSION_EXPIRED.into()),
        s => Err(format!("upload HTTP {s}")),
    }
}

/// Identyfikator wysłanego obrazu, którym playlista wskazuje swoją okładkę.
async fn upload(ctx: &Ctx, host: &str, jpeg: Vec<u8>) -> Result<String, String> {
    let size = jpeg.len().to_string();
    let start = [
        ("X-Goog-Upload-Command", "start"),
        ("X-Goog-Upload-Header-Content-Length", size.as_str()),
        ("X-Goog-Upload-Header-Content-Type", "image/jpeg"),
    ];
    let res = send(ctx, &format!("{host}{UPLOAD}"), &start, Vec::new(), 60).await?;
    // adres z odpowiedzi dostałby ciasteczko konta, więc bierzemy z niej tylko numer wysyłki
    let id = res
        .headers()
        .get("x-guploader-uploadid")
        .and_then(|v| v.to_str().ok())
        .filter(|v| {
            !v.is_empty()
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        })
        .ok_or("cover upload: no id")?;
    let url = format!("{host}{UPLOAD}?upload_id={id}&upload_protocol=resumable");
    let finish = [
        ("X-Goog-Upload-Command", "upload, finalize"),
        ("X-Goog-Upload-Offset", "0"),
    ];
    let res = send(ctx, &url, &finish, jpeg, 60).await?;
    let data: Value = res.json().await.map_err(|e| e.to_string())?;
    data["encryptedBlobId"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(String::from)
        .ok_or_else(|| "cover upload: no blob".into())
}

fn action(blob: Option<&str>) -> Value {
    let key = json!({ "name": "studio_square_thumbnail", "type": "PLAYLIST_IMAGE_TYPE_CUSTOM_THUMBNAIL" });
    match blob {
        Some(blob) => json!({
            "action": "ACTION_SET_CUSTOM_THUMBNAIL",
            "addedCustomThumbnail": { "imageKey": key, "playlistScottyEncryptedBlobId": blob },
        }),
        None => {
            json!({ "action": "ACTION_REMOVE_CUSTOM_THUMBNAIL", "deletedCustomThumbnail": key })
        }
    }
}

/// Największa okładka z nagłówka, który YouTube odsyła po zmianie.
fn new_cover(data: &Value) -> Option<String> {
    find_renderer(&data["newHeader"], "musicThumbnailRenderer")?["thumbnail"]["thumbnails"]
        .as_array()?
        .iter()
        .max_by_key(|t| t["width"].as_u64())?["url"]
        .as_str()
        .map(String::from)
}

async fn pick(window: &tauri::WebviewWindow) -> Result<Option<Vec<u8>>, String> {
    let types = &["jpg", "jpeg", "png", "webp"];
    let Some(path) = crate::local_files::pick_file(window, "JPEG, PNG, WebP", types).await? else {
        return Ok(None);
    };
    let read = crate::rt::spawn_blocking(move || {
        let small = std::fs::metadata(&path).is_ok_and(|m| m.len() <= MAX_FILE);
        small.then(|| square(&std::fs::read(&path).ok()?)).flatten()
    });
    let jpeg = read.await.map_err(|e| e.to_string())?;
    jpeg.map(Some).ok_or_else(|| "bad image".into())
}

/// Obraz z okna wyboru na okładkę własnej playlisty albo powrót do tej z YouTube.
/// Zwraca adres nowej okładki; null, gdy okno wyboru zamknięto.
#[tauri::command]
pub async fn playlist_cover(
    window: tauri::WebviewWindow,
    id: String,
    remove: bool,
    lang: String,
) -> Result<Option<String>, String> {
    crate::auth_store::main_window_only(window.as_ref())?;
    let ctx = Ctx::new(window.as_ref(), &lang)?;
    if ctx.authorization().is_empty() {
        return Err(SESSION_EXPIRED.into());
    }
    let blob = if remove {
        None
    } else {
        match pick(&window).await? {
            Some(jpeg) => Some(upload(&ctx, ORIGIN, jpeg).await?),
            None => return Ok(None),
        }
    };
    let fields = json!({ "playlistId": id, "actions": [action(blob.as_deref())] });
    let data = change(&ctx, "browse/edit_playlist", fields).await?;
    Ok(Some(new_cover(&data).unwrap_or_default()))
}

/// playlist_cover dla okna natywnego: `file` wybrany w oknie systemu albo None, czyli znów okładka z YouTube.
pub async fn playlist_cover_native(
    id: String,
    file: Option<std::path::PathBuf>,
) -> Result<String, String> {
    let (ctx, _) = super::native::native()?;
    if ctx.authorization().is_empty() {
        return Err(SESSION_EXPIRED.into());
    }
    let blob = match file {
        Some(path) => {
            let read = crate::rt::spawn_blocking(move || {
                let small = std::fs::metadata(&path).is_ok_and(|m| m.len() <= MAX_FILE);
                small.then(|| square(&std::fs::read(&path).ok()?)).flatten()
            });
            let jpeg = read.await.map_err(|e| e.to_string())?.ok_or("bad image")?;
            Some(upload(&ctx, ORIGIN, jpeg).await?)
        }
        None => None,
    };
    let fields = json!({ "playlistId": id, "actions": [action(blob.as_deref())] });
    let data = change(&ctx, "browse/edit_playlist", fields).await?;
    Ok(new_cover(&data).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::innertube::tests::{ctx, SIGNED};
    use axum::extract::Request;
    use axum::response::IntoResponse;
    use std::sync::{Arc, Mutex};

    fn picture(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbImage::from_fn(w, h, |x, _| {
            // lewa połowa czerwona, prawa niebieska: widać, skąd wycięto kwadrat
            image::Rgb(if x < w / 2 { [255, 0, 0] } else { [0, 0, 255] })
        });
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn crops_the_middle_to_a_square_and_shrinks_it() {
        let out = image::load_from_memory(&square(&picture(3000, 1500)).unwrap())
            .unwrap()
            .to_rgb8();
        assert_eq!(out.dimensions(), (1200, 1200));
        let (l, r) = (out.get_pixel(20, 600).0, out.get_pixel(1180, 600).0);
        assert!(l[0] > 200 && l[2] < 60 && r[2] > 200 && r[0] < 60);
        let small = image::load_from_memory(&square(&picture(90, 60)).unwrap()).unwrap();
        assert_eq!((small.width(), small.height()), (60, 60));
        assert!(square(b"to nie obraz").is_none());
    }

    #[tokio::test]
    async fn sends_the_picture_in_two_steps_and_returns_its_id() {
        type Seen = Arc<Mutex<Vec<(String, String, usize)>>>;
        let seen: Seen = Arc::default();
        let log = seen.clone();
        let app = axum::Router::new().fallback(move |req: Request| {
            let log = log.clone();
            async move {
                let uri = req.uri().to_string();
                let cmd = req.headers()["x-goog-upload-command"].to_str().unwrap();
                let (cmd, auth) = (cmd.to_string(), req.headers().contains_key("authorization"));
                let body = axum::body::to_bytes(req.into_body(), 1 << 20)
                    .await
                    .unwrap();
                assert!(auth);
                log.lock().unwrap().push((uri, cmd.clone(), body.len()));
                if cmd == "start" {
                    ([("x-guploader-uploadid", "ABC-1_2")], "").into_response()
                } else {
                    axum::Json(json!({ "encryptedBlobId": "blob" })).into_response()
                }
            }
        });
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await });
        let http = crate::lyrics::http::Http::api().unwrap();
        let ctx = ctx(SIGNED, http, "pl");
        assert_eq!(upload(&ctx, &host, vec![7; 900]).await, Ok("blob".into()));
        let seen = seen.lock().unwrap();
        assert_eq!(
            *seen,
            [
                (UPLOAD.to_string(), "start".to_string(), 0),
                (
                    format!("{UPLOAD}?upload_id=ABC-1_2&upload_protocol=resumable"),
                    "upload, finalize".to_string(),
                    900
                )
            ]
        );
    }

    #[test]
    fn reads_the_new_cover_from_the_answer() {
        let data = json!({ "newHeader": { "musicEditablePlaylistDetailHeaderRenderer": { "header": {
            "musicResponsiveHeaderRenderer": { "thumbnail": { "musicThumbnailRenderer": { "thumbnail": {
                "thumbnails": [{ "url": "mała", "width": 60 }, { "url": "duża", "width": 544 }]
            } } } }
        } } } });
        assert_eq!(new_cover(&data).as_deref(), Some("duża"));
        assert_eq!(new_cover(&json!({})), None);
    }
}
