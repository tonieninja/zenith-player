/// Początek błędu, gdy żądanie nie dostało żadnej odpowiedzi (brak sieci, DNS, zerwane połączenie).
pub(crate) const NO_CONNECTION: &str = "no connection";

pub(crate) struct Reply {
    pub status: u16,
    pub body: String,
}

impl Reply {
    pub(crate) fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

// strona Genius i paczka JS Musixmatch mają po kilka MB; większa odpowiedź to błąd serwera albo atak
const MAX_BODY: usize = 16 << 20;
// ten sam UA, który wysyłała wtyczka http, gdy źródło nie podało własnego
const DEFAULT_UA: &str = "tauri-plugin-http/2.9.0";

#[derive(Clone)]
pub(crate) enum Http {
    Net(crate::player::Http),
    #[cfg(test)]
    Fake(std::sync::Arc<dyn Fn(&fake::Req) -> fake::Out + Send + Sync>),
}

impl Http {
    pub(crate) fn net() -> Option<Self> {
        crate::player::client("", 20, true).map(Http::Net)
    }

    // POST do API nie potrzebuje przekierowań, a przejście https→http na tym samym hoście wysłałoby ciasteczko jawnie
    pub(crate) fn api() -> Option<Self> {
        crate::player::client("", 20, false).map(Http::Net)
    }

    pub(crate) async fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Reply, String> {
        self.send(false, url, headers, None).await
    }

    pub(crate) async fn post(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: String,
    ) -> Result<Reply, String> {
        self.send(true, url, headers, Some(body)).await
    }

    // źródła zgłaszają też „nie ma tekstu” jako błąd, więc brak połączenia musi dać się od tego odróżnić
    async fn send(
        &self,
        post: bool,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<String>,
    ) -> Result<Reply, String> {
        match self {
            Http::Net(c) => {
                let paced = crate::pace::applies(url);
                if paced {
                    crate::pace::turn().await?;
                }
                let mut rb = if post { c.post(url) } else { c.get(url) };
                if !headers
                    .iter()
                    .any(|(k, _)| k.eq_ignore_ascii_case("user-agent"))
                {
                    rb = rb.header("User-Agent", DEFAULT_UA);
                }
                for (k, v) in headers {
                    rb = rb.header(*k, *v);
                }
                if let Some(b) = body {
                    rb = rb.body(b);
                }
                let offline = |e: reqwest::Error| format!("{NO_CONNECTION}: {e}");
                let mut res = rb.send().await.map_err(offline)?;
                let account = headers.iter().find(|(k, _)| *k == "Cookie");
                if let Some((_, sent)) =
                    account.filter(|_| crate::ytm_api::takes_cookies(res.url()))
                {
                    crate::auth_store::take_in(sent, res.headers());
                }
                let status = res.status().as_u16();
                if paced {
                    crate::pace::seen(status);
                }
                let mut buf = Vec::new();
                while let Some(chunk) = res.chunk().await.map_err(offline)? {
                    if buf.len() + chunk.len() > MAX_BODY {
                        return Err("response too large".into());
                    }
                    buf.extend_from_slice(&chunk);
                }
                Ok(Reply {
                    status,
                    body: String::from_utf8_lossy(&buf).into_owned(),
                })
            }
            #[cfg(test)]
            Http::Fake(f) => {
                let req = fake::Req {
                    url: url.to_string(),
                    headers: headers
                        .iter()
                        .map(|(k, v)| (k.to_ascii_lowercase(), v.to_string()))
                        .collect(),
                    body,
                };
                let (delay, out) = f(&req);
                if delay > 0 {
                    tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
                }
                out
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod fake {
    use std::sync::{Arc, Mutex};

    use super::{Http, Reply};

    pub(crate) struct Req {
        pub url: String,
        pub headers: Vec<(String, String)>,
        pub body: Option<String>,
    }

    impl Req {
        pub(crate) fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.as_str())
        }

        pub(crate) fn param(&self, name: &str) -> Option<String> {
            url::Url::parse(&self.url)
                .ok()?
                .query_pairs()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.into_owned())
        }
    }

    pub(crate) type Out = (u64, Result<Reply, String>);

    pub(crate) fn reply(status: u16, body: &str) -> Out {
        (
            0,
            Ok(Reply {
                status,
                body: body.to_string(),
            }),
        )
    }

    pub(crate) fn json(status: u16, body: serde_json::Value) -> Out {
        reply(status, &body.to_string())
    }

    pub(crate) fn later(ms: u64, out: Out) -> Out {
        (ms, out.1)
    }

    /// Udawany serwer, który zapisuje każdy adres, o który go zapytano.
    pub(crate) fn serve(
        f: impl Fn(&Req) -> Out + Send + Sync + 'static,
    ) -> (Http, Arc<Mutex<Vec<String>>>) {
        let log = Arc::new(Mutex::new(Vec::new()));
        let seen = log.clone();
        let http = Http::Fake(Arc::new(move |r: &Req| {
            seen.lock().unwrap().push(r.url.clone());
            f(r)
        }));
        (http, log)
    }
}
