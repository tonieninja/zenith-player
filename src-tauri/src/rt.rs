// Jeden runtime tokio na cały proces.
use std::future::Future;
use std::pin::Pin;
use std::sync::OnceLock;
use tokio::runtime::Runtime;
use tokio::task::JoinHandle;

static RT: OnceLock<Runtime> = OnceLock::new();

pub fn runtime() -> &'static Runtime {
    // cztery wystarczą: każdy wątek to do 0,25 MB stosu i 27 KB zmiennych wątku, a okładki i tak liczy pula obok
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(cores.min(4))
            // domyślne 10 s trzymało po każdej stronie kilkadziesiąt bezczynnych wątków, razem 2–4 MB
            .thread_keep_alive(std::time::Duration::from_secs(2))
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
    // jeden typ na wynik: osobna kopia kodu zadań tokio dla każdego z 400 wywołań zajmowała w programie 5 MB
    let f: Pin<Box<dyn Future<Output = F::Output> + Send>> = Box::pin(f);
    runtime().spawn(f)
}

pub fn spawn_blocking<F, R>(f: F) -> JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let f: Box<dyn FnOnce() -> R + Send> = Box::new(f);
    runtime().spawn_blocking(f)
}

/// `spawn_blocking` dla obrazów: trzy naraz, a reszta czeka bez wątku. Strona pełna okładek zakładała po wątku na każdą
/// i trzymała wszystkie rozpakowane, przez co na chwilę zajmowała ponad 90 MB.
pub async fn heavy<F, R>(f: F) -> Result<R, tokio::task::JoinError>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    static LANES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);
    let _one = LANES.acquire().await;
    spawn_blocking(f).await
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
