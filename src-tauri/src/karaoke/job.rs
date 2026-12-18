//! Separacja w osobnym procesie: crash ONNX Runtime albo brak pamięci kończy tylko jego, a odtwarzacz gra dalej.

use super::net::{split, Model, Net, Split, NETS, SR};
use super::runtime::{self, Engine};
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::Duration;

const FLAG: &str = "--karaoke-job";
// WebGPU i ONNX Runtime piszą czasem na stdout, więc odpowiedzi procesu mają własny znacznik
const TAG: &str = "zk:";

/// Proces z wczytanym modelem; żyje między utworami jak dawniej sesja w wątku.
pub struct Worker {
    child: Child,
    to: ChildStdin,
    from: Receiver<String>,
    pub net: &'static Net,
    pub gpu: bool,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Worker {
    pub fn start(net: &'static Net, gpu: bool, stop: &dyn Fn() -> bool) -> Result<Worker, String> {
        let lib = runtime::lib().ok_or("no runtime")?;
        let model = runtime::model_path(net).ok_or("no model")?;
        let mut cmd = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
        cmd.arg(FLAG)
            .args([lib.as_os_str(), model.as_os_str()])
            .args([net.id, if gpu { "1" } else { "0" }])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // build debug ma konsolę i bez CREATE_NO_WINDOW mignęłoby jej okno
            cmd.creation_flags(0x0800_0000);
        }
        let mut child = cmd.spawn().map_err(|e| format!("worker: {e}"))?;
        let (Some(to), Some(out)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            return Err("worker: no pipes".into());
        };
        let mut w = Worker {
            child,
            to,
            from: lines(out),
            net,
            gpu,
        };
        match w.line(stop)?.split_once(' ') {
            Some(("gpu", on)) => w.gpu = on == "1",
            Some(("e", e)) => return Err(e.to_string()),
            _ => return Err("worker: bad answer".into()),
        }
        Ok(w)
    }

    /// Liczy jeden utwór; `back` i `voc` to pliki tymczasowe, które wołający przenosi na miejsce.
    pub fn run(
        &mut self,
        pcm: Vec<f32>,
        back: &Path,
        voc: &Path,
        progress: &dyn Fn(f32),
        stop: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        let input = back.with_extension("in.part");
        write_f32(&input, &pcm)?;
        drop(pcm);
        let r = self.job(&[&input, back, voc], progress, stop);
        let _ = std::fs::remove_file(&input);
        r
    }

    fn job(
        &mut self,
        paths: &[&Path; 3],
        progress: &dyn Fn(f32),
        stop: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        let line = paths.map(|p| p.to_string_lossy().into_owned()).join("\t");
        if line.contains('\n')
            || paths
                .iter()
                .any(|p| p.to_str().is_none_or(|s| s.contains('\t')))
        {
            return Err("unsupported cache path".into());
        }
        if writeln!(self.to, "{line}")
            .and_then(|_| self.to.flush())
            .is_err()
        {
            return Err(self.died());
        }
        loop {
            let l = self.line(stop)?;
            match l.split_once(' ').unwrap_or((&l, "")) {
                ("p", v) => progress(v.parse().unwrap_or(0.0)),
                ("ok", _) => return Ok(()),
                ("e", e) => return Err(e.to_string()),
                _ => return Err("worker: bad answer".into()),
            }
        }
    }

    fn line(&mut self, stop: &dyn Fn() -> bool) -> Result<String, String> {
        loop {
            match self.from.recv_timeout(Duration::from_millis(250)) {
                Ok(l) => return Ok(l),
                Err(RecvTimeoutError::Timeout) if stop() => return Err("cancelled".into()),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(self.died()),
            }
        }
    }

    // „model”, żeby utwór z karty poszedł jeszcze raz na procesorze, jak przy błędzie sesji w wątku
    fn died(&mut self) -> String {
        let how = self.child.wait().map_or("gone".into(), |s| s.to_string());
        format!("model: the karaoke process stopped ({how})")
    }
}

fn lines(out: impl Read + Send + 'static) -> Receiver<String> {
    let (tx, rx) = channel();
    let _ = std::thread::Builder::new()
        .name("karaoke-pipe".into())
        .spawn(move || {
            for line in BufReader::new(out).lines() {
                let Ok(line) = line else { return };
                let Some(ours) = line.strip_prefix(TAG) else {
                    continue;
                };
                if tx.send(ours.to_string()).is_err() {
                    return;
                }
            }
        });
    rx
}

fn write_f32(p: &Path, v: &[f32]) -> Result<(), String> {
    let mut f = std::io::BufWriter::new(std::fs::File::create(p).map_err(|e| e.to_string())?);
    for c in v.chunks(1 << 16) {
        let b: Vec<u8> = c.iter().flat_map(|x| x.to_le_bytes()).collect();
        f.write_all(&b).map_err(|e| e.to_string())?;
    }
    f.flush().map_err(|e| e.to_string())
}

fn read_f32(p: &Path) -> Result<Vec<f32>, String> {
    let b = std::fs::read(p).map_err(|e| e.to_string())?;
    Ok(b.as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect())
}

/// Wejście procesu potomnego; zwraca false w zwykłym starcie aplikacji.
pub fn run_child() -> bool {
    let a: Vec<String> = std::env::args().collect();
    if a.get(1).map(String::as_str) != Some(FLAG) {
        return false;
    }
    let mut out = std::io::stdout().lock();
    let r = (|| {
        let [lib, model, id, gpu] = a.get(2..6).ok_or("bad arguments")? else {
            return Err("bad arguments".to_string());
        };
        let net = NETS.iter().find(|n| n.id == id).ok_or("unknown model")?;
        let mut e = Engine::open_at(Path::new(lib), Path::new(model), net, gpu == "1")?;
        writeln!(out, "{TAG}gpu {}", u8::from(e.gpu)).map_err(|e| e.to_string())?;
        out.flush().map_err(|e| e.to_string())?;
        let mut model = |x: Vec<f32>| e.infer(x).map_err(|e| format!("model: {e}"));
        serve(std::io::stdin().lock(), &mut out, net, &mut model)
    })();
    if let Err(e) = r {
        let _ = writeln!(out, "{TAG}e {e}");
    }
    true
}

fn serve(
    input: impl BufRead,
    out: &mut impl Write,
    net: &Net,
    model: &mut Model<'_>,
) -> Result<(), String> {
    let out = RefCell::new(out);
    for line in input.lines() {
        let line = line.map_err(|e| e.to_string())?;
        let p: Vec<PathBuf> = line.split('\t').map(PathBuf::from).collect();
        let [src, back, voc] = p.as_slice() else {
            return Err("bad job".into());
        };
        let progress = |v: f32| {
            let mut o = out.borrow_mut();
            let _ = writeln!(o, "{TAG}p {v}").and_then(|_| o.flush());
        };
        let r = one(net, src, back, voc, model, &progress);
        let mut o = out.borrow_mut();
        match r {
            Ok(()) => writeln!(o, "{TAG}ok"),
            Err(e) => writeln!(o, "{TAG}e {e}"),
        }
        .and_then(|_| o.flush())
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn one(
    net: &Net,
    src: &Path,
    back: &Path,
    voc: &Path,
    model: &mut Model<'_>,
    progress: &dyn Fn(f32),
) -> Result<(), String> {
    let Split { backing, vocals } = split(net, read_f32(src)?, model, progress, &|| false)?;
    // dwa wątki, bo zapis obu plików po kolei trwał dłużej niż samo liczenie na karcie
    std::thread::scope(|s| {
        let v = s.spawn(|| crate::audio_export::mp3_from_channels(&vocals, SR, voc));
        crate::audio_export::mp3_from_pcm(&backing, SR, back)?;
        v.join().map_err(|_| "crashed".to_string())?
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_worker_answers_progress_then_ok_and_writes_both_files() {
        let dir = std::env::temp_dir().join(format!("zenith-kjob-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("a.in.part");
        write_f32(&src, &super::super::net::tests::sine(3.0, 220.0)).unwrap();
        assert_eq!(
            read_f32(&src).unwrap().len(),
            (3.0 * SR as f32) as usize * 2
        );
        let (back, voc) = (dir.join("a.part"), dir.join("a.voc.part"));
        let job = format!("{}\t{}\t{}\n", src.display(), back.display(), voc.display());
        let mut out = Vec::new();
        serve(job.as_bytes(), &mut out, &NETS[0], &mut |x| Ok(x)).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(
            text.starts_with("zk:p ") && text.ends_with("zk:ok\n"),
            "{text}"
        );
        let noisy = format!("[WebGPU] adapter\n{text}");
        let got: Vec<String> = lines(std::io::Cursor::new(noisy.into_bytes()))
            .iter()
            .collect();
        assert_eq!(got.last().map(String::as_str), Some("ok"));
        assert!(got.iter().all(|l| !l.contains("WebGPU")));
        assert!(back.metadata().unwrap().len() > 1000 && voc.metadata().unwrap().len() > 1000);

        let mut out = Vec::new();
        let bad = format!(
            "{}\t{}\t{}\n",
            dir.join("none").display(),
            back.display(),
            voc.display()
        );
        serve(bad.as_bytes(), &mut out, &NETS[0], &mut |x| Ok(x)).unwrap();
        assert!(String::from_utf8(out).unwrap().starts_with("zk:e "));
        assert!(serve(
            "one path only\n".as_bytes(),
            &mut Vec::new(),
            &NETS[0],
            &mut |x| Ok(x)
        )
        .is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
