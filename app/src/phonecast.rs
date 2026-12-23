// Zenith na liście „Przesyłaj” w telefonie: włączenie i kod parowania w ustawieniach.
use crate::ui::SetRow;
use std::cell::RefCell;
use zenith_player_lib as zp;

pub const ID: &str = "phone-cast";

thread_local! {
    static SEEN: RefCell<zp::LoungeStatus> = RefCell::default();
}

/// Przy starcie i po każdej zmianie wtyczki.
pub fn applied() {
    if crate::settings::plugin_on(ID) {
        zp::lounge_start();
    } else {
        zp::lounge_stop();
    }
}

fn poll() {
    let now = zp::lounge_status();
    if SEEN.with(|s| s.replace(now.clone()) != now) {
        crate::settings::refresh();
    }
}

/// „742177956682” → „742 177 956 682”, tak jak pokazuje go telewizor.
fn spaced(code: &str) -> String {
    let parts: Vec<&str> = code.as_bytes().chunks(3).filter_map(|c| std::str::from_utf8(c).ok()).collect();
    parts.join(" ")
}

pub fn rows() -> Vec<SetRow> {
    let tr = |k: &str| zp::i18n::current().get(k).to_string();
    let row = |id: &str| SetRow { id: format!("{ID}:{id}").into(), sub: 1, ..SetRow::default() };
    let on = crate::settings::plugin_on(ID);
    let mut out = Vec::new();
    if on {
        crate::settings::while_open(ID, 2000, poll);
        let st = SEEN.with(|s| s.borrow().clone());
        out.push(SetRow {
            kind: 6,
            name: tr("phoneCastCode").into(),
            desc: tr("phoneCastCodeDesc").into(),
            value: if st.code.is_empty() { tr("remoteStarting") } else { spaced(&st.code) }.into(),
            ..row("code")
        });
        if !st.phones.is_empty() {
            out.push(SetRow {
                name: tr("phoneCastPhones").into(),
                desc: st.phones.join(", ").into(),
                ..row("phones")
            });
        }
    }
    out.push(SetRow { desc: tr("phoneCastNote").into(), ..row("note") });
    out[0].first = true;
    if let Some(r) = out.last_mut() {
        r.last = true;
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_code_is_grouped_like_on_a_tv() {
        assert_eq!(super::spaced("742177956682"), "742 177 956 682");
        assert_eq!(super::spaced(""), "");
    }
}
