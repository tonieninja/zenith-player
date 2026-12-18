// Jeden runtime tokio na cały proces; stara aplikacja oddaje go Tauri, więc obie warstwy dzielą te same wątki.
use std::future::Future;
use std::sync::OnceLock;
use tokio::runtime::Runtime;
use tokio::task::JoinHandle;

static RT: OnceLock<Runtime> = OnceLock::new();

pub fn runtime() -> &'static Runtime {
    // shortcut: tyle wątków roboczych co rdzeni, jak domyślnie w Tauri; mniej dopiero z pomiarem w #74
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("zenith-rt")
            .build()
            .expect("tokio runtime")
    })
}

pub fn spawn<F>(f: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    runtime().spawn(f)
}

pub fn spawn_blocking<F, R>(f: F) -> JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    runtime().spawn_blocking(f)
}

pub fn block_on<F: Future>(f: F) -> F::Output {
    runtime().block_on(f)
}

#[cfg(test)]
mod tests {
    #[test]
    fn spawned_work_comes_back() {
        let h = super::spawn(async { 2 + 2 });
        assert_eq!(super::block_on(h).unwrap(), 4);
        let b = super::spawn_blocking(|| "ok");
        assert_eq!(super::block_on(b).unwrap(), "ok");
    }
}
