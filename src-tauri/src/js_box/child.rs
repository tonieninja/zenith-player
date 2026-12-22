use super::{read_line, send, Answer, Job, Limits, Said};
use rquickjs::context::intrinsic;
use rquickjs::prelude::{Opt, Rest};
use rquickjs::{Context, Ctx, Error, Exception, Function, Runtime, Value};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::io::{BufRead, Write};
use std::rc::Rc;
use std::time::{Duration, Instant};

struct Pipe<R, W> {
    from: R,
    to: W,
}

impl<R: BufRead, W: Write> Pipe<R, W> {
    fn next<T: serde::de::DeserializeOwned>(&mut self) -> Option<T> {
        serde_json::from_slice(&read_line(&mut self.from)?).ok()
    }
}

// obiekty, z których wtyczki nie korzystają, a w których silniki JS mają najwięcej błędów pamięci, zostają wyłączone
type Small = (
    intrinsic::Eval,
    intrinsic::Json,
    intrinsic::Promise,
    intrinsic::Date,
    intrinsic::RegExpCompiler,
    intrinsic::RegExp,
    intrinsic::MapSet,
);

/// Kończy się razem z wejściem, czyli także wtedy, gdy aplikacja padnie.
pub fn serve<R, W>(from: R, to: W, lock: bool)
where
    R: BufRead + Send + 'static,
    W: Write + Send + 'static,
{
    let mut pipe = Pipe { from, to };
    let Some(limits) = pipe.next::<Limits>() else {
        return;
    };
    let run = move || {
        if lock && !super::system::lock_down() && limits.must_lock {
            let why = "this system has no sandbox for plugins".to_string();
            let _ = send(&mut pipe.to, &Said::Done(Err(why)));
            return;
        }
        if let Err(e) = work(limits, pipe) {
            eprintln!("[js] {e}");
        }
    };
    // QuickJS liczy głębokość rekurencji od początku stosu, więc wątek ma go trochę więcej niż limit
    let _ = std::thread::Builder::new()
        .stack_size(limits.stack + (8 << 20))
        .spawn(run)
        .map(|t| t.join());
}

fn work<R, W>(limits: Limits, pipe: Pipe<R, W>) -> Result<(), Error>
where
    R: BufRead + 'static,
    W: Write + 'static,
{
    let rt = Runtime::new()?;
    rt.set_memory_limit(limits.memory);
    rt.set_max_stack_size(limits.stack);
    let until = Rc::new(Cell::new(Instant::now() + Duration::from_secs(5)));
    let u = until.clone();
    rt.set_interrupt_handler(Some(Box::new(move || Instant::now() > u.get())));
    let ctx = if limits.full {
        Context::full(&rt)?
    } else {
        Context::custom::<Small>(&rt)?
    };
    let pipe = Rc::new(RefCell::new(pipe));
    let bridge = pipe.clone();
    ctx.with(|ctx| {
        let ask = move |ctx: Ctx<'_>, op: String, a: Opt<String>, b: Opt<String>| {
            let mut p = bridge.borrow_mut();
            let answer: Answer = send(&mut p.to, &Said::Native(op, a.0, b.0))
                .and_then(|_| p.next().unwrap_or_else(|| Err("closed".into())));
            answer.map_err(|e| Exception::throw_message(&ctx, &e))
        };
        ctx.globals()
            .set("__native", Function::new(ctx.clone(), ask)?)
    })?;
    loop {
        let Some(job) = pipe.borrow_mut().next::<Job>() else {
            return Ok(());
        };
        let (Job::Eval(_, ms) | Job::Call(_, _, ms)) = &job;
        until.set(Instant::now() + Duration::from_millis(*ms));
        let answer = ctx.with(|ctx| run(&ctx, job));
        if send(&mut pipe.borrow_mut().to, &Said::Done(answer)).is_err() {
            return Ok(());
        }
    }
}

fn run(ctx: &Ctx<'_>, job: Job) -> Answer {
    let out: Result<Value, Error> = match job {
        Job::Eval(code, _) => ctx.eval(code.into_owned()),
        Job::Call(name, args, _) => ctx
            .globals()
            .get::<_, Function>(&*name)
            .and_then(|f| f.call((Rest(args.into_iter().map(Cow::into_owned).collect()),))),
    };
    let out = out.map_err(|e| why(ctx, e))?;
    // async w skrypcie dokańcza się tutaj, w tym samym limicie czasu
    ctx.drain_jobs().map_err(|e| {
        let thrown = e.into_value(ctx).ok();
        thrown
            .as_ref()
            .and_then(thrown_text)
            .unwrap_or_else(|| e.to_string())
    })?;
    Ok(out.as_string().and_then(|s| s.to_string().ok()))
}

fn thrown_text(v: &Value<'_>) -> Option<String> {
    match v.as_exception() {
        Some(ex) => Some(ex.message().unwrap_or_default()),
        None => v.as_string().and_then(|s| s.to_string().ok()),
    }
}

fn why(ctx: &Ctx<'_>, e: Error) -> String {
    if !matches!(e, Error::Exception) {
        return e.to_string();
    }
    thrown_text(&ctx.catch()).unwrap_or_else(|| e.to_string())
}
