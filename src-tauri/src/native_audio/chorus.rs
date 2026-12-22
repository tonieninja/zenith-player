//! Podgląd najlepszego fragmentu innego utworu: własny milknie w miejscu, a po podglądzie gra dalej od tej samej próbki.
use super::*;

/// Długość podglądu w sekundach.
const SPAN: f64 = 15.0;

/// Początek okna `span` sekund z największą średnią; brzegi utworu to zwykle wstęp i wyciszenie.
fn best(points: &[(f64, f64)], d: f64, span: f64) -> f64 {
    let last = (d - span - (d * 0.05).min(8.0)).max(0.0);
    let first = (d * 0.1).min(12.0).min(last);
    let mean = |from: f64| {
        let inside = points
            .iter()
            .filter(|(t, _)| (from..from + span).contains(t));
        let (sum, n) = inside.fold((0.0, 0u32), |a, (_, v)| (a.0 + v, a.1 + 1));
        sum / f64::from(n.max(1))
    };
    points
        .iter()
        .map(|p| p.0)
        .filter(|t| (first..=last).contains(t))
        .map(|t| (t, mean(t)))
        // przy równych wygrywa wcześniejszy
        .fold((first, f64::MIN), |a, b| if b.1 > a.1 { b } else { a })
        .0
}

/// Gra podgląd utworu `id` do końca fragmentu albo do `alive() == false`; `ready` woła się tuż przed dźwiękiem.
pub async fn chorus_preview(
    id: String,
    alive: impl Fn() -> bool + Send + Sync + 'static,
    ready: impl FnOnce() + Send + 'static,
) -> Result<(), String> {
    let local = crate::local_files::is_local_id(&id);
    let heat = async {
        if local {
            return Vec::new();
        }
        let got = crate::marks::track_marks(id.clone()).await;
        got.map(|m| m.heat).unwrap_or_default()
    };
    let (url, heat) = tokio::join!(crate::stream::get_stream_url(id.clone(), None), heat);
    let url = url?.ok_or("no stream")?;
    if !alive() {
        return Ok(());
    }
    let buf = source::open(&url);
    let (b, gone) = (buf.clone(), alive);
    let done = crate::rt::spawn_blocking(move || {
        let d = decode::length(b.clone())?;
        let points = match heat.is_empty() {
            false => heat,
            // bez „najczęściej odtwarzane” liczy się najgłośniejszy kawałek, a do tego trzeba całego pliku
            true => decode::waveform(b.clone(), d, 240)?
                .iter()
                .enumerate()
                .map(|(i, v)| (i as f64 * d / 240.0, f64::from(*v)))
                .collect(),
        };
        let from = best(&points, d, SPAN);
        let gain = gain_of(&id);
        // otwarcie karty może zmienić częstotliwość, wtedy próbki liczą się drugi raz
        for _ in 0..2 {
            let sr = output::sample_rate();
            let pcm = decode::clip(b.clone(), from, SPAN, sr, &|| !gone())?;
            if !gone() || pcm.is_empty() {
                return Ok(());
            }
            output::guest_start(pcm, sr, gain);
            hush();
            if output::guest_wait(&gone) {
                break;
            }
        }
        Ok(())
    });
    ready();
    let r = done.await.map_err(|e| e.to_string()).and_then(|r| r);
    buf.cancel();
    r
}

fn gain_of(id: &str) -> f32 {
    let norm = known_loudness(id).filter(|_| decode::NORM_ON.load(Ordering::SeqCst));
    let norm = norm.map_or(1.0, |db| norm_level().youtube_pregain(db));
    with(|st| {
        if st.muted {
            0.0
        } else {
            volume_gain(st.master) * norm
        }
    })
    .unwrap_or(0.0) as f32
}

/// Własny utwór gaśnie przez ćwierć sekundy zamiast urwać się w pół taktu.
fn hush() {
    with(|st| {
        for d in &st.decks {
            d.out.glide.store(250, Ordering::SeqCst);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::best;

    #[test]
    fn the_best_window_skips_the_edges_and_a_lone_spike() {
        let d = 200.0;
        let flat = |v: f64| (0..100).map(move |i| (i as f64 * 2.0, v));
        let mut p: Vec<(f64, f64)> = flat(0.2).collect();
        // początek filmu zawsze ma najwięcej odtworzeń, a pojedynczy skok to jeszcze nie refren
        (p[0].1, p[1].1, p[80].1) = (1.0, 1.0, 1.0);
        for x in &mut p[30..38] {
            x.1 = 0.7;
        }
        assert_eq!(best(&p, d, 15.0), 60.0);
        assert_eq!(best(&flat(0.5).collect::<Vec<_>>(), d, 15.0), 12.0);
        assert_eq!(
            best(&[(0.0, 1.0)], 10.0, 15.0),
            0.0,
            "krótszy od podglądu gra od początku"
        );
        assert_eq!(best(&[], d, 15.0), 12.0);
    }
}
