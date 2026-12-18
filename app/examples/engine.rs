// Silnik bez okna: start, utwór z YouTube przy głośności 0 i pozycja co sekundę; ID [sekundy]
use zenith_player_lib::{host, native_audio, rt, stream};

struct Console;

impl host::Ui for Console {
    fn emit(&self, _: Option<&str>, event: &str, _: serde_json::Value) {
        println!("zdarzenie {event}");
    }
    fn on_main(&self, f: Box<dyn FnOnce() + Send>) -> bool {
        f();
        true
    }
    fn deliver(&self, event: &'static str, _: &str, _: bool) {
        println!("do okna {event}");
    }
    fn show_main(&self) {}
    fn main_visible(&self) -> bool {
        false
    }
    fn main_focused(&self) -> bool {
        false
    }
}

fn main() {
    if zenith_player_lib::run_child() {
        return;
    }
    let mut args = std::env::args().skip(1);
    let id = args.next().expect("id utworu");
    let secs: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(10);
    host::install(zenith::engine::ID, Box::new(Console));
    println!("start silnika");
    zenith_player_lib::start_engine();
    println!("silnik gotowy, szukam strumienia");
    rt::block_on(async move {
        let url = stream::get_stream_url(id, None).await;
        println!(
            "strumień: {}",
            url.as_ref()
                .map_or("błąd", |u| if u.is_some() { "jest" } else { "brak" })
        );
        let Ok(Some(url)) = url else { return };
        native_audio::zaudio_cmd(native_audio::Cmd::Volume { v: 0.0 });
        native_audio::zaudio_cmd(native_audio::Cmd::SetSrc { url });
        println!("play: {:?}", native_audio::zaudio_play().await.map(|s| s.t));
        for _ in 0..secs {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            println!("t = {:.1}", native_audio::zaudio_snapshot().t);
        }
    });
}
