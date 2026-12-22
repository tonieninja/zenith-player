//! Skrypt YouTube w kawałkach: drzewo składni całych 3 MB zajmuje w QuickJS 200 MB, jednego kawałka prawie nic.

use std::ops::Range;

/// W `frame` zamiast treści funkcji obejmującej skrypt stoi `"zenith:rows"`, a w `rows` zamiast treści funkcji N
/// jest `"zenith:N"`; `bodies` to miejsca tych funkcji w skrypcie, od nawiasu parametrów do końca.
#[derive(Debug, PartialEq)]
pub struct Split {
    pub frame: String,
    pub rows: Vec<String>,
    pub bodies: Vec<Range<usize>>,
}

const MARK: &str = "\"zenith:";
// krótsza treść zajmuje tyle samo co pytanie o nią
const MIN_BODY: usize = 24;
// mniejszy kawałek to więcej pytań między procesami, większy to większe drzewo naraz
const ROW: usize = 8 << 10;

#[derive(Clone, Copy, PartialEq)]
enum Open {
    Bracket,
    Block,
    Params(usize),
    Template,
    Body(usize, usize),
}

impl Split {
    /// Czy warunek spełnia sam kawałek albo któraś z funkcji, które w nim stały.
    pub fn any(&self, row: &str, js: &str, is: impl Fn(&str) -> bool) -> bool {
        let of = |p: &str| self.bodies.get(p.split_once('"')?.0.parse::<usize>().ok()?);
        is(row)
            || row
                .split(MARK)
                .skip(1)
                .any(|p| of(p).is_some_and(|b| is(&js[b.clone()])))
    }

    /// Gotowy skrypt, w którym zamiast `"zenith:rowN"` stoją kawałki, a zamiast treści funkcji pytanie o nią.
    pub fn join(&self, made: &str) -> Option<String> {
        let mut parts = made.split("\"zenith:row");
        let mut out = String::with_capacity(made.len() + 600_000);
        ask_for_bodies(&mut out, parts.next()?)?;
        for p in parts {
            let (n, rest) = p.split_once('"')?;
            ask_for_bodies(&mut out, self.rows.get(n.parse::<usize>().ok()?)?)?;
            ask_for_bodies(&mut out, rest)?;
        }
        Some(out)
    }
}

fn ask_for_bodies(out: &mut String, text: &str) -> Option<()> {
    let mut parts = text.split(MARK);
    out.push_str(parts.next()?);
    for p in parts {
        let (n, mut rest) = p.split_once('"')?;
        let at = out.rfind("function(").filter(|at| {
            let args = out[at + 9..].strip_suffix("){");
            args.is_some_and(|a| a.bytes().all(|c| word(c) || c == b','))
        });
        // funkcja bez nazwy z jednego wspólnego wzoru zajmuje dziesięć razy mniej niż własna definicja
        if let Some(at) = at {
            out.truncate(at);
            out.push_str(&format!("(__zf({n},__zeval))"));
            rest = rest.strip_prefix('}')?;
        } else {
            out.push_str(&format!(
                "return __zbody({n},__zeval).apply(this,arguments)"
            ));
        }
        out.push_str(rest);
    }
    Some(())
}

/// Tnie funkcję, która obejmuje cały skrypt, i wyjmuje funkcje leżące bezpośrednio w niej; None, gdy nawiasy się
/// nie zgadzają albo takich funkcji jest więcej.
pub fn split(js: &str) -> Option<Split> {
    if js.contains("zenith:") {
        return None;
    }
    let b = js.as_bytes();
    let (mut frame, mut rows, mut bodies) = (String::new(), Vec::new(), Vec::new());
    // powstający kawałek, poziom nawiasów funkcji obejmującej i początek parametrów ostatniej
    let (mut row, mut wrap, mut args, mut last) = (String::new(), 0, 0, b';');
    let (mut open, mut depth, mut done, mut i) = (Vec::new(), 0, 0, 0);
    // `value`: przed nami stoi wartość, więc `/` dzieli; w innym miejscu zaczyna wyrażenie regularne
    let (mut value, mut params, mut body) = (false, false, false);
    while i < b.len() {
        let (at, c) = (i, b[i]);
        i += 1;
        let (was_params, was_body, prev) = (params, body, last);
        if !c.is_ascii_whitespace() {
            (body, last) = (false, c);
        }
        match c {
            _ if c.is_ascii_whitespace() => {}
            b'/' if b.get(i) == Some(&b'/') => {
                i += js[i..].find('\n').unwrap_or(js.len() - i);
                body = was_body;
            }
            b'/' if b.get(i) == Some(&b'*') => {
                i += 1 + js[i + 1..].find("*/")? + 2;
                body = was_body;
            }
            b'/' if !value => {
                i = regex(b, i)?;
                value = true;
            }
            b'"' | b'\'' => {
                i = quoted(b, i, c)?;
                value = true;
            }
            b'`' => (i, value) = template(b, i, &mut open)?,
            b'(' => {
                open.push(if was_params {
                    Open::Params(at)
                } else {
                    Open::Bracket
                });
                (value, params) = (false, false);
            }
            b'[' => {
                open.push(Open::Bracket);
                value = false;
            }
            b'{' => {
                open.push(if was_body {
                    Open::Body(args, at)
                } else if matches!(prev, b'=' | b'(' | b',' | b':' | b'[' | b'?' | b'|' | b'&') {
                    Open::Bracket
                } else {
                    Open::Block
                });
                depth += was_body as u32;
                value = false;
                if was_body && depth == 1 {
                    if wrap > 0 {
                        return None;
                    }
                    wrap = open.len();
                    frame.push_str(&js[..i]);
                    frame.push_str("\"zenith:rows\"");
                    done = i;
                }
            }
            b')' | b']' => {
                if let Open::Params(at) = open.pop()? {
                    (body, args) = (true, at);
                }
                value = true;
            }
            b'}' => match open.pop()? {
                Open::Template => (i, value) = template(b, i, &mut open)?,
                Open::Body(args, from) => {
                    depth -= 1;
                    value = true;
                    if depth == 1 && at - from > MIN_BODY && alone(js, args, &open[wrap..]) {
                        row.push_str(&js[done..=from]);
                        row.push_str(&format!("\"zenith:{}\"", bodies.len()));
                        bodies.push(args..i);
                        done = at;
                    } else if depth == 0 {
                        row.push_str(&js[done..at]);
                        rows.push(std::mem::take(&mut row));
                        done = at;
                    }
                }
                _ => value = false,
            },
            _ if word(c) => {
                while b.get(i).is_some_and(|c| word(*c)) {
                    i += 1;
                }
                let name = &js[at..i];
                let field = at > 0 && b[at - 1] == b'.';
                value = field || !BEFORE_VALUE.contains(&name);
                // nazwa funkcji stoi między `function` a nawiasem; generator i async zostają w szkielecie
                params =
                    was_params || name == "function" && !field && !js[..at].ends_with("async ");
            }
            b'+' | b'-' if b.get(i) == Some(&c) => i += 1,
            b';' if depth == 1 && open.len() == wrap && row.len() + i - done > ROW => {
                (value, params) = (false, false);
                let next = js[i..].trim_start();
                // `if (a) b; else c` i `do a; while (b)` to jedna instrukcja
                if !next.starts_with("else") && !next.starts_with("while") {
                    row.push_str(&js[done..i]);
                    rows.push(std::mem::take(&mut row));
                    done = i;
                }
            }
            _ => (value, params) = (false, false),
        }
    }
    frame.push_str(&js[done..]);
    (open.is_empty() && wrap > 0).then_some(Split {
        frame,
        rows,
        bodies,
    })
}

/// Treść widzi tylko zmienne funkcji obejmującej, więc da się ją uruchomić poza swoim miejscem.
fn alone(js: &str, args: usize, open: &[Open]) -> bool {
    let head = js[..args].trim_end();
    // własna nazwa funkcji w wyrażeniu też jest taką zmienną, a w deklaracji nie
    let own_name = || {
        let at = head.rfind("function").unwrap_or(0);
        !js[..at].trim_end().ends_with([';', '{', '}'])
    };
    !open.contains(&Open::Block) && (head.ends_with("function") || !own_name())
}

const BEFORE_VALUE: [&str; 13] = [
    "return",
    "typeof",
    "case",
    "in",
    "of",
    "delete",
    "void",
    "instanceof",
    "new",
    "do",
    "else",
    "throw",
    "yield",
];

fn word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'$' || c >= 0x80
}

fn quoted(b: &[u8], mut i: usize, end: u8) -> Option<usize> {
    while *b.get(i)? != end {
        i += 1 + (b[i] == b'\\') as usize;
    }
    Some(i + 1)
}

fn regex(b: &[u8], mut i: usize) -> Option<usize> {
    let mut set = false;
    loop {
        match *b.get(i)? {
            b'\n' => return None,
            b'\\' => i += 1,
            b'[' => set = true,
            b']' => set = false,
            b'/' if !set => break,
            _ => {}
        }
        i += 1;
    }
    i += 1;
    while b.get(i).is_some_and(|c| word(*c)) {
        i += 1;
    }
    Some(i)
}

/// Do końca szablonu albo do `${`, za którym znów stoi zwykły kod.
fn template(b: &[u8], mut i: usize, open: &mut Vec<Open>) -> Option<(usize, bool)> {
    loop {
        match *b.get(i)? {
            b'`' => return Some((i + 1, true)),
            b'\\' => i += 1,
            b'$' if b.get(i + 1) == Some(&b'{') => {
                open.push(Open::Template);
                return Some((i + 2, false));
            }
            _ => {}
        }
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn back(js: &str, s: &Split) -> String {
        let rows = s.frame.replacen("\"zenith:rows\"", &s.rows.concat(), 1);
        s.bodies.iter().enumerate().fold(rows, |t, (n, b)| {
            let (b, mark) = (&js[b.clone()], format!("\"zenith:{n}\""));
            let at = (1..b.len()).find(|k| t.contains(&format!("{}{mark}", &b[..*k])));
            t.replacen(&mark, &b[at.unwrap()..b.len() - 1], 1)
        })
    }

    #[test]
    fn only_big_functions_right_under_the_wrapper_are_taken_out() {
        let long = "x=1;".repeat(80);
        let tricky = r#"var a=b/c/d,r=/[/}"]\/{/g,s="}'",t=`}${{a:"`"}.a}{`;if(a)return/}/.test(s);a++/2;//}
            /* } */function in_it(){}"#;
        let js = format!(
            "var p={{}};(function(g){{var z=[1];g.a=function(a,b={{}}){{{tricky}{long}}};function n(){{{long}}}\
             g.small=function(){{return 1}};g.o={{f:function(){{{long}{tricky}\n}}}};async function k(){{{long}}}\
             function*m(){{{long}}}g.n=function own(){{{long}}};try{{z()}}catch(e){{g.e=function(){{e;{long}}}}}}})(p);"
        );
        let s = split(&js).unwrap();
        assert_eq!(s.bodies.len(), 3);
        assert!(js[s.bodies[0].clone()].starts_with("(a,b={}){var a=b"));
        assert_eq!(js[s.bodies[1].clone()], format!("(){{{long}}}"));
        let rows = s.rows.concat();
        assert!(rows.contains("function n(){\"zenith:1\"}") && rows.contains("return 1"));
        assert_eq!(back(&js, &s), js);
        let made = s
            .join(&s.frame.replace("\"zenith:rows\"", "\"zenith:row0\""))
            .unwrap();
        assert!(made.contains("g.o={f:(__zf(2,__zeval))};"));
        assert!(made.contains("function n(){return __zbody(1,__zeval).apply(this,arguments)}"));
        assert!(s.join("\"zenith:row9\"").is_none());
    }

    #[test]
    fn rows_end_only_between_statements() {
        let long = "y".repeat(ROW);
        let js =
            format!("(function(){{var a='{long}';if(a)b='{long}';else c();for(;;)d();var e=1}})()");
        let s = split(&js).unwrap();
        let starts: Vec<_> = s.rows.iter().map(|r| &r[..5]).collect();
        assert_eq!(starts, ["var a", "if(a)", "for(;"]);
        assert_eq!(back(&js, &s), js);
    }

    #[test]
    fn a_script_that_does_not_add_up_is_left_alone() {
        for js in [
            "(function(){",
            "a)",
            "var a='",
            "x=\"zenith:0\"",
            "b=/x",
            "`${1",
            "a()",
            "(function(){})();(function(){})()",
        ] {
            assert_eq!(split(js), None, "{js}");
        }
    }
}
