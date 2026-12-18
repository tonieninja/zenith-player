//! Pilot w LAN chodzi po HTTP bez `crypto.subtle`, więc szyfr to HMAC-SHA256 w trybie licznika plus HMAC całości;
//! to samo liczy `remote/index.html`.

use base64::Engine as _;
use ring::hmac;

const TAG: usize = 16;

pub struct Seal {
    enc: hmac::Key,
    mac: hmac::Key,
    down: u64,
    up: u64,
}

fn key(secret: &[u8], label: &str) -> hmac::Key {
    let k = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, secret), label.as_bytes());
    hmac::Key::new(hmac::HMAC_SHA256, k.as_ref())
}

impl Seal {
    /// `secret` to klucz sparowanego telefonu albo PIN, `n` to jednorazowa liczba z uwierzytelnienia tego połączenia,
    /// więc każde połączenie ma własny klucz i liczniki od zera.
    pub fn new(secret: &str, n: &str) -> Self {
        let session = hmac::sign(
            &hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes()),
            format!("ws:{n}").as_bytes(),
        );
        Self {
            enc: key(session.as_ref(), "enc"),
            mac: key(session.as_ref(), "mac"),
            down: 0,
            up: 0,
        }
    }

    fn xor(&self, dir: u8, ctr: u64, data: &mut [u8]) {
        for (j, block) in data.chunks_mut(32).enumerate() {
            let mut head = [0u8; 13];
            head[0] = dir;
            head[1..9].copy_from_slice(&ctr.to_be_bytes());
            head[9..].copy_from_slice(&(j as u32).to_be_bytes());
            let ks = hmac::sign(&self.enc, &head);
            block.iter_mut().zip(ks.as_ref()).for_each(|(b, k)| *b ^= k);
        }
    }

    fn tag(&self, dir: u8, ctr: u64, ct: &[u8]) -> [u8; TAG] {
        let mut ctx = hmac::Context::with_key(&self.mac);
        ctx.update(&[dir]);
        ctx.update(&ctr.to_be_bytes());
        ctx.update(ct);
        let mut t = [0u8; TAG];
        t.copy_from_slice(&ctx.sign().as_ref()[..TAG]);
        t
    }

    /// Wiadomość do telefonu: base64(licznik ‖ szyfrogram ‖ znacznik).
    pub fn close(&mut self, text: &str) -> String {
        let ctr = self.down;
        self.down += 1;
        let mut ct = text.as_bytes().to_vec();
        self.xor(b'd', ctr, &mut ct);
        let tag = self.tag(b'd', ctr, &ct);
        let out = [&ctr.to_be_bytes()[..], &ct, &tag].concat();
        base64::engine::general_purpose::STANDARD.encode(out)
    }

    /// Wiadomość od telefonu; licznik musi być następnym po ostatnim, więc nagrana wiadomość nie zadziała drugi raz.
    pub fn open(&mut self, msg: &str) -> Option<String> {
        let raw = base64::engine::general_purpose::STANDARD.decode(msg).ok()?;
        if raw.len() < 8 + TAG {
            return None;
        }
        let (head, rest) = raw.split_at(8);
        let (ct, tag) = rest.split_at(rest.len() - TAG);
        let ctr = u64::from_be_bytes(head.try_into().ok()?);
        // porównanie bez wczesnego wyjścia, żeby czas odpowiedzi nie zdradzał, ile bajtów znacznika się zgadza
        let diff = self
            .tag(b'u', ctr, ct)
            .iter()
            .zip(tag)
            .fold(0, |a, (x, y)| a | (x ^ y));
        if ctr != self.up || diff != 0 {
            return None;
        }
        self.up += 1;
        let mut pt = ct.to_vec();
        self.xor(b'u', ctr, &mut pt);
        String::from_utf8(pt).ok()
    }
}

/// Strona telefonu w testach: odczyt wiadomości do telefonu bez pilnowania kolejności.
#[cfg(test)]
pub fn read_down(s: &Seal, msg: &str) -> Option<String> {
    let raw = base64::engine::general_purpose::STANDARD.decode(msg).ok()?;
    let (head, rest) = raw.split_at_checked(8)?;
    let (ct, tag) = rest.split_at_checked(rest.len().checked_sub(TAG)?)?;
    let ctr = u64::from_be_bytes(head.try_into().ok()?);
    if s.tag(b'd', ctr, ct) != tag {
        return None;
    }
    let mut pt = ct.to_vec();
    s.xor(b'd', ctr, &mut pt);
    String::from_utf8(pt).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Telefon w teście: ta sama konstrukcja z odwróconymi kierunkami.
    fn phone_close(s: &Seal, ctr: u64, text: &str) -> String {
        let mut ct = text.as_bytes().to_vec();
        s.xor(b'u', ctr, &mut ct);
        let tag = s.tag(b'u', ctr, &ct);
        base64::engine::general_purpose::STANDARD
            .encode([&ctr.to_be_bytes()[..], &ct, &tag].concat())
    }

    #[test]
    fn messages_go_both_ways_once_and_only_with_the_right_key() {
        let mut zenith = Seal::new("klucz", "n1");
        let phone = Seal::new("klucz", "n1");
        let long = "x".repeat(100);
        let sealed = zenith.close(&long);
        assert!(!sealed.contains("xxx"));
        let raw = base64::engine::general_purpose::STANDARD
            .decode(&sealed)
            .unwrap();
        let mut back = raw[8..raw.len() - TAG].to_vec();
        phone.xor(b'd', 0, &mut back);
        assert_eq!(back, long.as_bytes());

        let cmd = phone_close(&phone, 0, r#"{"type":"next"}"#);
        assert_eq!(zenith.open(&cmd).as_deref(), Some(r#"{"type":"next"}"#));
        // ta sama wiadomość drugi raz, licznik z przyszłości i obcy klucz nie przechodzą
        assert_eq!(zenith.open(&cmd), None);
        assert_eq!(zenith.open(&phone_close(&phone, 5, "x")), None);
        assert_eq!(
            zenith.open(&phone_close(&Seal::new("inny", "n1"), 1, "x")),
            None
        );
        assert_eq!(
            zenith.open(&phone_close(&Seal::new("klucz", "n2"), 1, "x")),
            None
        );
        assert_eq!(
            zenith.open(&phone_close(&phone, 1, "y")).as_deref(),
            Some("y")
        );
    }

    #[test]
    fn the_page_and_zenith_agree_on_a_fixed_vector() {
        // ten sam wektor sprawdza po stronie strony `src/__tests__/remoteSeal.test.ts`
        let mut s = Seal::new("abc", "7");
        assert_eq!(s.close("Zenith"), VECTOR);
    }

    pub const VECTOR: &str = "AAAAAAAAAADV6deCMGcbxmm7feZgYqi1R5o5GsGK";
}
