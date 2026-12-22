use crate::js_bodies::Split;
use crate::js_box::{no_native, Engine, Limits, Native};
use std::collections::HashMap;
use std::io::Write;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const LIB: &str = include_str!("ejs/lib.min.js");
const CORE: &str = include_str!("ejs/core.min.js");

// tego, po co ejs sięga do przeglądarki albo Node, w QuickJS nie ma; meriyah klonuje tylko proste węzły drzewa
const HOST: &str = r#"
globalThis.require = (name) => lib.lib[name];
globalThis.structuredClone = (v) => JSON.parse(JSON.stringify(v));
"#;

// kawałki z `js_bodies` parser czyta dopiero, gdy ejs do nich zajrzy, i zaraz je zwalnia
const PREP: &str = r#"
globalThis.__zprep = (player, hot) => {
  const { meriyah, astring } = lib.lib, { parse } = meriyah, { generate } = astring;
  const inside = (f, ...o) => parse(`(function${f})`, ...o).body[0].expression.body;
  const raw = (text) => ({ type: 'ExpressionStatement', expression: { type: 'Literal', raw: text } });
  let last, body, tree, wrap;
  const read = (n) => {
    if (last !== n) last = n, body = inside(__native('body', n)).body;
    return body;
  };
  const whole = (row) => `(){${row.text ?? __native('row', String(row.n))}}`;
  const nodes = (text) => {
    const v = inside(text, { ranges: true });
    lazy(v);
    return v.body;
  };
  const cut = (row, keep) => {
    const text = whole(row), all = nodes(text), left = all.filter(keep);
    // zakresy liczą się od początku tekstu, przed którym stoi jeszcze `(function`
    if (left.length === all.length) return row;
    return { ...row, text: left.map((v) => text.slice(v.start - 9, v.end - 9)).join(';') };
  };
  class Rows extends Array {
    *[Symbol.iterator]() { for (const row of this.rows) if (row.hot) yield* nodes(whole(row)); }
    filter(keep) { return rows(this.rows.map((row) => cut(row, keep))); }
    push(...more) { this.rows.push(...more.map((v) => ({ hot: true, text: generate(v) }))); }
    slice(from, to) {
      const out = [];
      for (const row of this.rows) if (out.push(...nodes(whole(row))) >= to) break;
      return out.slice(from, to);
    }
    splice(from, n) {
      if (from !== 0) throw 'only from the start';
      this.rows[0] = cut(this.rows[0], (_, i) => i >= n);
    }
  }
  const rows = (list) => Object.assign(new Rows(), { rows: list });
  const lazy = (v) => {
    const mark = v.type === 'BlockStatement' && v.body.length === 1 && v.body[0].expression?.value;
    if (mark === 'zenith:rows') wrap = v, v.body = rows(hot.map((hot, n) => ({ n, hot })));
    else if (typeof mark === 'string' && mark.startsWith('zenith:')) {
      Object.defineProperty(v, 'body', { enumerable: true, get: () => read(mark.slice(7)) });
    } else for (const x of Object.values(v)) if (x && typeof x === 'object') lazy(x);
  };
  hot = JSON.parse(hot);
  if (hot.length) {
    meriyah.parse = (s, ...o) => {
      const t = parse(s, ...o);
      if (s === player) lazy(tree = t);
      return t;
    };
    astring.generate = (v, ...o) => {
      if (v === tree) {
        wrap.body = wrap.body.rows.map((row) => raw(row.text ?? `"zenith:row${row.n}"`));
        // jedno miejsce, z którego treść funkcji widzi zmienne skryptu; nazwany parametr by je zasłonił
        wrap.body.push(raw('function __zeval() { return eval(arguments[0]) }'));
      }
      return generate(v, ...o);
    };
  }
  // ejs na koniec uruchamia gotowy skrypt, a to i tak robi zaraz czysty silnik
  globalThis.Function = () => () => {};
  return jsc.default({ type: 'player', player, requests: [], output_preprocessed: true }).preprocessed_player;
};
"#;

// silnik kompiluje tylko te funkcje, które skrypt woła: ok. 150 z ponad dziesięciu tysięcy
const RUN: &str = r#"
const __zmade = [];
globalThis.__zbody = (n, compile) => __zmade[n] ??= compile(`(function${__native('body', String(n))})`);
globalThis.__zf = (n, compile) => function () { return __zbody(n, compile).apply(this, arguments) };
globalThis.__zload = (pp) => {
  const s = { n: null, sig: null };
  Function('_result', pp)(s);
  globalThis.__zs = s;
};
globalThis.__zsolve = (raw) => {
  const s = globalThis.__zs;
  const req = JSON.parse(raw);
  const out = { n: {}, sig: {}, err: [] };
  for (const kind of ['n', 'sig']) {
    for (const c of req[kind] || []) {
      if (!s[kind]) { out.err.push(kind + ' function missing'); continue; }
      try { out[kind][c] = s[kind](c); } catch (e) { out.err.push(kind + ': ' + String(e)); }
    }
  }
  return JSON.stringify(out);
};
"#;

// następny utwór i tak przychodzi po minutach, a gotowy skrypt wczytuje się w ułamku sekundy
const IDLE: Duration = Duration::from_secs(10);
// długość zwykłego wyzwania; odpowiedź znaczy, że w skrypcie złożonym z części jest działająca funkcja n
const PROBE: &str = r#"{"n":["zenithzenith1234"]}"#;
const MEM_LIMIT: usize = 768 * 1024 * 1024;
const STACK: usize = 64 * 1024 * 1024;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Solved {
    pub n: HashMap<String, String>,
    pub sig: HashMap<String, String>,
}

struct Job {
    player_id: String,
    player_js: Option<String>,
    n: Vec<String>,
    sig: Vec<String>,
    reply: Sender<Result<Solved, String>>,
}

static TX: Mutex<Option<Sender<Job>>> = Mutex::new(None);
// nowy skrypt przygotowuje się 15 s, na słabym komputerze kilka razy dłużej; dalej to już pętla
const JOB_BUDGET_MS: u64 = 75_000;
static CACHE_DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn set_cache_dir(dir: PathBuf) {
    let _ = std::fs::create_dir_all(&dir);
    let _ = CACHE_DIR.set(dir);
}

fn pp_path(player_id: &str) -> Option<PathBuf> {
    pp_in(CACHE_DIR.get()?, player_id)
}

fn pp_in(dir: &Path, player_id: &str) -> Option<PathBuf> {
    let safe: String = player_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if safe.is_empty() {
        return None;
    }
    Some(dir.join(format!("pp-{}-{safe}.parts", env!("CARGO_PKG_VERSION"))))
}

pub fn has_preprocessed(player_id: &str) -> bool {
    pp_path(player_id).map(|p| p.is_file()).unwrap_or(false)
}

/// Skrypt był już tu potrzebny, ale przygotowany jest w innej wersji niż obecna.
pub fn outdated(player_id: &str) -> bool {
    CACHE_DIR.get().is_some_and(|d| outdated_in(d, player_id))
}

fn outdated_in(dir: &Path, player_id: &str) -> bool {
    let used = std::fs::read_dir(dir).is_ok_and(|mut rd| {
        rd.any(|e| e.is_ok_and(|e| e.file_name().to_string_lossy().starts_with("pp-")))
    });
    used && !pp_in(dir, player_id).is_some_and(|p| p.is_file())
}

// YouTube podaje na zmianę dwie wersje, a przygotowanie skasowanej od nowa to kilka sekund procesora
const KEEP_SCRIPTS: usize = 2;

fn prune_old(dir: &Path, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut all: Vec<_> = rd
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("pp-"))
        .map(|e| (e.metadata().and_then(|m| m.modified()).ok(), e.path()))
        .collect();
    all.sort();
    let extra = all.len().saturating_sub(keep);
    for (_, path) in &all[..extra] {
        let _ = std::fs::remove_file(path);
    }
}

/// Skrypty przygotowane starym rozwiązywaczem mogły dawać złe podpisy.
pub fn forget_scripts() {
    if let Some(dir) = CACHE_DIR.get() {
        prune_old(dir, 0);
    }
}

fn sender() -> Sender<Job> {
    let mut g = TX.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(tx) = g.as_ref() {
        return tx.clone();
    }
    let (tx, rx) = channel::<Job>();
    *g = Some(tx.clone());
    let spawned = std::thread::Builder::new()
        .name("zenith-jsc".into())
        .spawn(move || worker(rx));
    if spawned.is_err() {
        *g = None;
    }
    tx
}

pub fn solve(
    player_id: &str,
    player_js: Option<String>,
    n: Vec<String>,
    sig: Vec<String>,
) -> Result<Solved, String> {
    let (rtx, rrx) = channel();
    let job = Job {
        player_id: player_id.to_string(),
        player_js,
        n,
        sig,
        reply: rtx,
    };
    if sender().send(job).is_err() {
        *TX.lock().unwrap_or_else(|p| p.into_inner()) = None;
        return Err("solver thread gone".into());
    }
    rrx.recv_timeout(Duration::from_secs(90))
        .map_err(|_| "solver timed out".to_string())?
}

pub async fn solve_async(
    player_id: String,
    player_js: Option<String>,
    n: Vec<String>,
    sig: Vec<String>,
) -> Result<Solved, String> {
    tokio::task::spawn_blocking(move || solve(&player_id, player_js, n, sig))
        .await
        .map_err(|e| e.to_string())?
}

/// Szkielet skryptu i cały skrypt, z którego silnik bierze treść funkcji dopiero, gdy ją woła.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Script {
    frame: String,
    bodies: Vec<Range<usize>>,
    #[serde(skip)]
    text: String,
}

impl Script {
    /// Pierwszy wiersz to JSON, dalej surowy tekst: w JSON-ie zajmowałby przy czytaniu dwa razy tyle pamięci.
    fn read(path: &Path) -> Option<Script> {
        let mut text = std::fs::read_to_string(path).ok()?;
        let at = text.find('\n')?;
        let mut s: Script = serde_json::from_str(&text[..at]).ok()?;
        text.drain(..=at);
        s.text = text;
        // ucięty plik psułby każde rozwiązanie aż do nowego odtwarzacza YouTube
        s.bodies.iter().all(|b| b.end <= s.text.len()).then_some(s)
    }

    fn write(&self, path: &Path) -> std::io::Result<()> {
        crate::fsx::write_with(path, |f| {
            let mut to = std::io::BufWriter::new(f);
            serde_json::to_writer(&mut to, self)?;
            to.write_all(b"\n")?;
            to.write_all(self.text.as_bytes())?;
            to.flush()
        })
    }
}

fn body(text: &str, bodies: &[Range<usize>], n: Option<String>) -> Result<Option<String>, String> {
    let n: Option<usize> = n.and_then(|n| n.parse().ok());
    let found = n.and_then(|n| text.get(bodies.get(n)?.clone()));
    found.map(|t| Some(t.into())).ok_or("no such part".into())
}

struct Solver {
    js: Engine,
    player_id: String,
    script: Script,
}

fn engine(code: &[&str]) -> Result<Engine, String> {
    let mut js = Engine::start(Limits {
        memory: MEM_LIMIT,
        stack: STACK,
        full: true,
        // na nim stoi zapasowy klient YouTube, więc system bez piaskownicy nie może zatrzymać muzyki
        must_lock: false,
    })?;
    for code in code {
        js.eval(code, JOB_BUDGET_MS, &no_native)?;
    }
    Ok(js)
}

type Ask<'a> = &'a dyn Fn(&mut Engine, &str, &[&str], Native) -> Result<String, String>;

fn load(frame: &str, native: Native, ask: Ask) -> Result<Engine, String> {
    let mut js = engine(&[RUN])?;
    ask(&mut js, "__zload", &[frame], native)?;
    Ok(js)
}

/// Przygotowany skrypt i silnik, który go wczytał. Parser ma własny proces, bo po sobie nie sprząta.
fn prepare(player: String, ask: Ask) -> Result<(Script, Engine), String> {
    let parts = crate::js_bodies::split(&player);
    let bodies = parts.as_ref().map_or(&[][..], |p| &p.bodies);
    let native = |_: &str, n: Option<String>, _: Option<String>| body(&player, bodies, n);
    let in_parts = |lib: &str, core: &str, p: &Split| {
        // przy takim zapisie wbudowany ejs patrzy tylko na te funkcje; nowszy z pakietu dostaje wszystkie
        let all = core != CORE || !player.contains(r#"("alr","yes")"#);
        let hot = |t: &str| all || t.contains("\"alr\"") || t.contains(".prototype=");
        let rows: Vec<_> = p.rows.iter().map(|r| p.any(r, &player, hot)).collect();
        let rows = serde_json::to_string(&rows).map_err(|e| e.to_string())?;
        let part = |op: &str, n: Option<String>, _: Option<String>| {
            if op == "row" {
                let n: Option<usize> = n.and_then(|n| n.parse().ok());
                let row = n.and_then(|n| p.rows.get(n));
                return row.map(|r| Some(r.clone())).ok_or("no such row".into());
            }
            Ok(body(&player, bodies, n)?
                .filter(|t| hot(t))
                .or(Some("(){}".into())))
        };
        let mut js = engine(&[lib, HOST, core, PREP])?;
        let made = ask(&mut js, "__zprep", &[&p.frame, &rows], &part)?;
        drop(js);
        let frame = p.join(&made).ok_or("no such row")?;
        let mut js = load(&frame, &native, ask)?;
        parse_out(&ask(&mut js, "__zsolve", &[PROBE], &native)?)?;
        Ok::<_, String>((frame, js))
    };
    let try_both = |lib: &str, core: &str| {
        if let Some(p) = &parts {
            match in_parts(lib, core, p) {
                Ok(done) => return Ok(done),
                Err(e) => crate::diag::warn(format!("[jsc] script in parts: {e}")),
            }
        }
        let mut js = engine(&[lib, HOST, core, PREP])?;
        let frame = ask(&mut js, "__zprep", &[&player, "[]"], &no_native)?;
        drop(js);
        if frame.is_empty() {
            return Err("empty script".to_string());
        }
        let js = load(&frame, &no_native, ask)?;
        Ok((frame, js))
    };
    let newer = crate::rules::solver().and_then(|newer| {
        try_both(&newer.lib, &newer.core)
            .inspect_err(|e| crate::rules::give_up(e))
            .ok()
    });
    let (frame, js) = newer.map_or_else(|| try_both(LIB, CORE), Ok)?;
    let bodies = parts.map(|p| p.bodies).unwrap_or_default();
    let text = player;
    Ok((
        Script {
            frame,
            bodies,
            text,
        },
        js,
    ))
}

fn handle(solver: &mut Option<Solver>, job: &mut Job) -> Result<Solved, String> {
    let until = Instant::now() + Duration::from_millis(JOB_BUDGET_MS);
    let ask = |js: &mut Engine, name: &str, args: &[&str], native: Native| {
        let left = until.saturating_duration_since(Instant::now());
        js.call(name, args, left.as_millis() as u64, native)
            .map(Option::unwrap_or_default)
    };
    let mut s = match solver.take() {
        Some(s) if s.player_id == job.player_id => s,
        _ => {
            let path = pp_path(&job.player_id);
            let (mut script, js) = match path.as_deref().and_then(Script::read) {
                Some(s) => {
                    let native =
                        |_: &str, n: Option<String>, _: Option<String>| body(&s.text, &s.bodies, n);
                    let js = load(&s.frame, &native, &ask)?;
                    (s, js)
                }
                _ => {
                    let player = job.player_js.take().ok_or("need player")?;
                    let (script, js) = prepare(player, &ask)?;
                    if let Some(p) = &path {
                        let _ = script.write(p);
                        if let Some(dir) = p.parent() {
                            prune_old(dir, KEEP_SCRIPTS);
                        }
                    }
                    (script, js)
                }
            };
            // silnik już go wczytał
            script.frame = String::new();
            let player_id = job.player_id.clone();
            Solver {
                js,
                player_id,
                script,
            }
        }
    };
    let req = serde_json::json!({ "n": job.n, "sig": job.sig }).to_string();
    let Script { text, bodies, .. } = &s.script;
    let native = |_: &str, n: Option<String>, _: Option<String>| body(text, bodies, n);
    let solved = parse_out(&ask(&mut s.js, "__zsolve", &[&req], &native)?)?;
    // po błędzie silnik nie wraca na miejsce, więc następne zadanie zaczyna od czystego
    *solver = Some(s);
    Ok(solved)
}

fn parse_out(raw: &str) -> Result<Solved, String> {
    let v: serde_json::Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    let map = |k: &str| -> HashMap<String, String> {
        v[k].as_object()
            .map(|o| {
                o.iter()
                    .filter_map(|(a, b)| b.as_str().map(|s| (a.clone(), s.to_string())))
                    .collect()
            })
            .unwrap_or_default()
    };
    let out = Solved {
        n: map("n"),
        sig: map("sig"),
    };
    if out.n.is_empty() && out.sig.is_empty() {
        if let Some(errs) = v["err"].as_array().filter(|a| !a.is_empty()) {
            return Err(errs
                .iter()
                .filter_map(|e| e.as_str())
                .collect::<Vec<_>>()
                .join("; "));
        }
    }
    Ok(out)
}

fn worker(rx: Receiver<Job>) {
    let mut solver: Option<Solver> = None;
    loop {
        match rx.recv_timeout(IDLE) {
            Ok(mut job) => {
                let answer = handle(&mut solver, &mut job);
                let _ = job.reply.send(answer);
            }
            Err(RecvTimeoutError::Timeout) => solver = None,
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_runaway_script_is_interrupted() {
        let mut js = engine(&[RUN]).expect("engine");
        assert!(js.eval("for(;;){}", 200, &no_native).is_err());
    }

    #[test]
    fn bundled_solver_loads() {
        let mut js = engine(&[LIB, HOST, CORE, PREP]).expect("engine");
        let types = "typeof jsc.default + typeof lib.lib.meriyah.parse";
        let types = js.eval(types, 1000, &no_native).unwrap();
        assert_eq!(types.as_deref(), Some("functionfunction"));
    }

    #[test]
    fn a_fake_player_goes_through_the_whole_pipeline() {
        let player = r#"var _yt_player={};(function(g){var window=this;
var Xy=function(a){this.u=new URLSearchParams(a.split('?')[1]||'');};
Xy.prototype.set=function(k,v){this.u.set(k,v)};
Xy.prototype.get=function(k){return this.u.get(k)};
Xy.prototype.clone=function(){return this};
Xy.prototype.zz=function(){var n=this.u.get('n');if(n)this.u.set('n',n.split('').reverse().join(''));var s=this.u.get('s');if(s)this.u.set('s',s.slice(1))};
g.mk=function(a,b,c){a=new Xy(a);if(c)a.set(b,c);return a};
g.foo=function(a,b,c){a.set("alr","yes");return g.mk(a,b,c)};
})(_yt_player);"#;
        let mut solver = None;
        let mut job = Job {
            player_id: "testonly".into(),
            player_js: Some(player.into()),
            n: vec!["abcdef".into()],
            sig: vec![],
            reply: channel().0,
        };
        let r = handle(&mut solver, &mut job);
        // atrapa nie ma prawdziwej funkcji n; ta treść znaczy, że parser, generator i uruchomienie zadziałały
        assert!(r.unwrap_err().starts_with("n: no solutions"));
    }

    #[test]
    fn a_script_cut_short_on_disk_is_not_used() {
        let path = std::env::temp_dir().join(format!("zenith-jsc-{}.js", std::process::id()));
        let text = "abcdef".to_string();
        let whole = Script {
            frame: "f".into(),
            bodies: vec![0..1, 1..6],
            text,
        };
        whole.write(&path).unwrap();
        assert_eq!(Script::read(&path).unwrap().text, "abcdef");
        let on_disk = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, &on_disk[..on_disk.len() - 1]).unwrap();
        assert!(Script::read(&path).is_none());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_script_in_parts_gives_the_same_answer_as_the_whole_one() {
        let player = r#"var p={};(function(g){var window=this;
g.Xy=function(a){this.u={};this.u.a=a;this.u.b='long enough to be taken out'};
g.Xy.prototype={set:function(k,v){this.u[k]=v},get:function(k){return this.u[k]},
turn:function(){var n=this.u.n;if(n)this.u.n=n.split("").reverse().join("")}};
g.foo=function(a,b,c){a=new g.Xy(a);a.set("alr","yes");if(c)a.set(b,c);return a};
})(p);"#;
        assert!(crate::js_bodies::split(player).unwrap().bodies.len() >= 3);
        let dir = std::env::temp_dir().join(format!("zenith-jsc-parts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pp-x.parts");
        let ask = |js: &mut Engine, name: &str, args: &[&str], native: Native| {
            js.call(name, args, 20_000, native)
                .map(Option::unwrap_or_default)
        };
        let (made, js) = prepare(player.into(), &ask).unwrap();
        assert!(made.frame.contains("turn:(__zf(") && !made.frame.contains("zenith:"));
        made.write(&path).unwrap();
        drop(js);
        let made = Script::read(&path).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        let native =
            |_: &str, n: Option<String>, _: Option<String>| body(&made.text, &made.bodies, n);
        let mut js = load(&made.frame, &native, &ask).unwrap();
        let req = r#"{"n":["abcdef"]}"#;
        let got = parse_out(&ask(&mut js, "__zsolve", &[req], &native).unwrap()).unwrap();
        assert_eq!(got.n["abcdef"], "fedcba");
    }

    #[test]
    fn output_parser_keeps_answers_and_reports_errors() {
        let s = parse_out(r#"{"n":{"a":"b"},"sig":{},"err":[]}"#).unwrap();
        assert_eq!(s.n.get("a").map(String::as_str), Some("b"));
        assert!(parse_out(r#"{"n":{},"sig":{},"err":["n function missing"]}"#).is_err());
    }

    #[test]
    fn cache_names_are_sanitised() {
        set_cache_dir(std::env::temp_dir().join("zenith-jsc-test"));
        let p = pp_path("../../etc/passwd").unwrap();
        assert!(!p.to_string_lossy().contains(".."));
        assert!(pp_path("///").is_none());
    }

    #[test]
    fn only_a_script_needed_before_is_prepared_ahead() {
        let dir = std::env::temp_dir().join(format!("zenith-jsc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!outdated_in(&dir, "0badcafe"));
        std::fs::write(pp_in(&dir, "deadbeef").unwrap(), "x").unwrap();
        assert!(outdated_in(&dir, "0badcafe"));
        assert!(!outdated_in(&dir, "deadbeef"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod live {
    // skrypt playera YouTube wymienia co kilka dni; codzienny test w .github/workflows/youtube.yml
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "talks to youtube"]
    async fn daily_player_script() {
        let dir = std::env::temp_dir().join("zenith-jsc-live");
        let _ = std::fs::remove_dir_all(&dir);
        crate::player_js::init(dir);
        let id = crate::player_js::version().await.expect("player id");
        let js = crate::player_js::download(&id).await.expect("base.js");
        let sts = crate::player_js::parse_sts(&js).expect("signature timestamp");
        let n = "iPmHOVZRxg9mAhaH".to_string();
        let sig: String = ('0'..='9').chain('A'..='Z').chain('a'..='z').collect();
        let sig = format!("{sig}{sig}");
        let t = std::time::Instant::now();
        let ask = |js| super::solve(&id, js, vec![n.clone()], vec![sig.clone()]);
        let first = ask(Some(js)).expect("solver");
        println!(
            "player {id} sts {sts} in {} ms: {first:?}",
            t.elapsed().as_millis()
        );
        assert_eq!(first, ask(None).expect("cached solver"));
        let got = &first.n[&n];
        assert!(got != &n && got.len() >= 8, "n {got}");
        let got = &first.sig[&sig];
        assert!(got != &sig && got.len() > 90, "sig {got}");
    }
}
