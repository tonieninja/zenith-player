//! Parowanie AirPlay 2: kod z ekranu przez SRP-6a, potem X25519 z podpisem Ed25519 i szyfrowane połączenie.

use super::Http;
use num_bigint::BigUint;
use ring::{aead, agreement, hkdf, rand, signature};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

/// Błąd, po którym okno pyta o kod z ekranu.
pub const PAIR: &str = "pairing required";

// grupa 3072 bity z RFC 5054, generator 5
const PRIME: &str = "\
FFFFFFFFFFFFFFFFC90FDAA22168C234C4C6628B80DC1CD129024E088A67CC74020BBEA63B139B22514A08798E3404DD\
EF9519B3CD3A431B302B0A6DF25F14374FE1356D6D51C245E485B576625E7EC6F44C42E9A637ED6B0BFF5CB6F406B7ED\
EE386BFB5A899FA5AE9F24117C4B1FE649286651ECE45B3DC2007CB8A163BF0598DA48361C55D39A69163FA8FD24CF5F\
83655D23DCA3AD961C62F356208552BB9ED529077096966D670C354E4ABC9804F1746C08CA18217C32905E462E36CE3B\
E39E772C180E86039B2783A2EC07A28FB5C55DF06F4C52C9DE2BCBF6955817183995497CEA956AE515D2261898FA0510\
15728E5A8AAAC42DAD33170D04507A33A85521ABDF1CBA64ECFB850458DBEF0A8AEA71575D060C7DB3970F85A6E1E4C7\
ABF5AE8CDB0933D71E8C94E04A25619DCEE3D2261AD2EE6BF12FFA06D98A0864D87602733EC86A64521F2B18177B200C\
BBE117577A615D6C770988C0BAD946E208E24FA074E5AB3143DB5BFCE0FD108E4B82D120A93AD2CAFFFFFFFFFFFFFFFF";
const LEN: usize = 384;

const METHOD: u8 = 0;
const ID: u8 = 1;
const SALT: u8 = 2;
const KEY: u8 = 3;
const PROOF: u8 = 4;
const SEALED: u8 = 5;
const STEP: u8 = 6;
const ERROR: u8 = 7;
const SIGNATURE: u8 = 10;
const NAME: u8 = 17;

fn tlv(items: &[(u8, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (tag, v) in items {
        for part in v.chunks(255) {
            out.extend([*tag, part.len() as u8]);
            out.extend(part);
        }
    }
    out
}

/// Pierwsza wartość o tym znaczniku; dłuższa niż 255 bajtów idzie w kilku kawałkach pod rząd.
fn pick(mut b: &[u8], tag: u8) -> Option<Vec<u8>> {
    let mut out: Option<Vec<u8>> = None;
    while let [t, n, rest @ ..] = b {
        let v = rest.get(..*n as usize)?;
        b = &rest[v.len()..];
        if *t == tag {
            out.get_or_insert_default().extend(v);
        }
        if (*t != tag || *n < 255) && out.is_some() {
            break;
        }
    }
    out
}

fn random<const M: usize>() -> Result<[u8; M], String> {
    let mut b = [0; M];
    getrandom::getrandom(&mut b).map_err(|e| e.to_string())?;
    Ok(b)
}

fn derive(secret: &[u8], salt: &str, info: &str) -> [u8; 32] {
    struct Size;
    impl hkdf::KeyType for Size {
        fn len(&self) -> usize {
            32
        }
    }
    let mut out = [0; 32];
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA512, salt.as_bytes()).extract(secret);
    prk.expand(&[info.as_bytes()], Size)
        .and_then(|k| k.fill(&mut out))
        .expect("HKDF-SHA512 gives up to 16 kB");
    out
}

struct Cipher {
    key: aead::LessSafeKey,
    n: u64,
}

impl Cipher {
    fn new(key: [u8; 32]) -> Cipher {
        let key = aead::UnboundKey::new(&aead::CHACHA20_POLY1305, &key).expect("32-byte key");
        Cipher {
            key: aead::LessSafeKey::new(key),
            n: 0,
        }
    }

    fn next(&mut self) -> [u8; 8] {
        self.n += 1;
        (self.n - 1).to_le_bytes()
    }

    fn seal(&self, nonce: &[u8; 8], aad: &[u8], text: &[u8]) -> Vec<u8> {
        let mut b = text.to_vec();
        self.key
            .seal_in_place_append_tag(wide(nonce), aead::Aad::from(aad), &mut b)
            .expect("frames are far below the ChaCha20 limit");
        b
    }

    fn open(&self, nonce: &[u8; 8], aad: &[u8], mut b: Vec<u8>) -> Option<Vec<u8>> {
        let n = self
            .key
            .open_in_place(wide(nonce), aead::Aad::from(aad), &mut b)
            .ok()?
            .len();
        b.truncate(n);
        Some(b)
    }
}

fn wide(n: &[u8; 8]) -> aead::Nonce {
    let mut full = [0; 12];
    full[4..].copy_from_slice(n);
    aead::Nonce::assume_unique_for_key(full)
}

fn hash(parts: &[&[u8]]) -> [u8; 64] {
    let mut h = Sha512::new();
    parts.iter().for_each(|p| h.update(p));
    h.finalize().into()
}

fn padded(n: &BigUint) -> Vec<u8> {
    let b = n.to_bytes_be();
    let mut out = vec![0; LEN.saturating_sub(b.len())];
    out.extend(b);
    out
}

struct Proof {
    public: Vec<u8>,
    mine: [u8; 64],
    theirs: [u8; 64],
    key: [u8; 64],
}

/// Strona klienta SRP-6a z użytkownikiem „Pair-Setup” i kodem z ekranu jako hasłem.
fn srp(pin: &str, salt: &[u8], server: &[u8], secret: &[u8]) -> Option<Proof> {
    let n = BigUint::parse_bytes(PRIME.as_bytes(), 16)?;
    let g = BigUint::from(5u8);
    let num = BigUint::from_bytes_be;
    let b = num(server);
    if (&b % &n) == BigUint::ZERO {
        return None;
    }
    let a = num(secret);
    let public = padded(&g.modpow(&a, &n));
    let k = num(&hash(&[&padded(&n), &padded(&g)]));
    let u = num(&hash(&[&public, &padded(&b)]));
    let x = num(&hash(&[salt, &hash(&[b"Pair-Setup:", pin.as_bytes()])]));
    let v = g.modpow(&x, &n) * k % &n;
    let s = ((b.clone() + &n - v) % &n).modpow(&(a + u * x), &n);
    let key = hash(&[&padded(&s)]);
    let (hn, hg) = (hash(&[&padded(&n)]), hash(&[&[5]]));
    let mixed: Vec<u8> = hn.iter().zip(hg).map(|(a, b)| a ^ b).collect();
    let mine = hash(&[
        &mixed,
        &hash(&[b"Pair-Setup"]),
        salt,
        &public,
        &padded(&b),
        &key,
    ]);
    let theirs = hash(&[&public, &mine, &key]);
    Some(Proof {
        public,
        mine,
        theirs,
        key,
    })
}

/// Klucze z udanego parowania; bez nich telewizor zapyta o kod od nowa.
#[derive(Serialize, Deserialize, Clone)]
pub struct Creds {
    id: String,
    seed: [u8; 32],
    tv: Vec<u8>,
    tv_key: Vec<u8>,
}

fn post(http: &mut Http, path: &str, body: &[u8]) -> Result<Vec<u8>, String> {
    let head = [
        ("User-Agent", "AirPlay/320.20"),
        ("X-Apple-HKP", "3"),
        ("Connection", "keep-alive"),
        ("Content-Type", "application/octet-stream"),
    ];
    let r = http.send("POST", path, &head, body)?;
    match r.code {
        200..=299 => Ok(r.body),
        401 | 403 | 470 => Err(PAIR.into()),
        c => Err(format!("http {c}")),
    }
}

fn need(b: &[u8], tag: u8) -> Result<Vec<u8>, String> {
    match (pick(b, ERROR), pick(b, tag)) {
        // 2 to zły kod, reszta to m.in. za dużo prób
        (Some(e), _) if e == [2] => Err("bad pin".into()),
        (Some(e), _) => Err(format!("pairing refused: {e:?}")),
        (_, Some(v)) => Ok(v),
        _ => Err("bad pairing reply".into()),
    }
}

/// Parowanie w połowie: telewizor pokazuje kod.
pub struct Setup {
    http: Http,
    salt: Vec<u8>,
    server: Vec<u8>,
}

pub fn start(host: &str, port: u16) -> Result<Setup, String> {
    let mut http = Http::new(host, port, Duration::from_secs(8))?;
    post(&mut http, "/pair-pin-start", b"")?;
    let r = post(
        &mut http,
        "/pair-setup",
        &tlv(&[(METHOD, &[0]), (STEP, &[1])]),
    )?;
    Ok(Setup {
        salt: need(&r, SALT)?,
        server: need(&r, KEY)?,
        http,
    })
}

impl Setup {
    pub fn finish(mut self, pin: &str) -> Result<Creds, String> {
        let p = srp(pin, &self.salt, &self.server, &random::<32>()?).ok_or("bad pairing reply")?;
        let r = post(
            &mut self.http,
            "/pair-setup",
            &tlv(&[(STEP, &[3]), (KEY, &p.public), (PROOF, &p.mine)]),
        )?;
        if need(&r, PROOF)? != p.theirs {
            return Err("bad pin".into());
        }
        let seed = random()?;
        let me =
            signature::Ed25519KeyPair::from_seed_unchecked(&seed).map_err(|e| e.to_string())?;
        let public = signature::KeyPair::public_key(&me).as_ref();
        let id = super::airplay::session_id();
        let x = derive(
            &p.key,
            "Pair-Setup-Controller-Sign-Salt",
            "Pair-Setup-Controller-Sign-Info",
        );
        let signed = me.sign(&[&x, id.as_bytes(), public].concat());
        let box_ = Cipher::new(derive(
            &p.key,
            "Pair-Setup-Encrypt-Salt",
            "Pair-Setup-Encrypt-Info",
        ));
        let inner = tlv(&[
            (ID, id.as_bytes()),
            (KEY, public),
            (SIGNATURE, signed.as_ref()),
            // {"name": "Zenith"} w formacie OPACK: tak podpisuje się wpis na liście w telewizorze
            (NAME, b"\xE1\x44name\x46Zenith"),
        ]);
        let sealed = box_.seal(b"PS-Msg05", b"", &inner);
        let r = post(
            &mut self.http,
            "/pair-setup",
            &tlv(&[(STEP, &[5]), (SEALED, &sealed)]),
        )?;
        let inner = box_
            .open(b"PS-Msg06", b"", need(&r, SEALED)?)
            .ok_or("bad pairing reply")?;
        Ok(Creds {
            id,
            seed,
            tv: need(&inner, ID)?,
            tv_key: need(&inner, KEY)?,
        })
    }
}

/// Sprawdza obie strony na świeżym połączeniu i oddaje je razem ze wspólnym sekretem.
pub fn verify(http: &mut Http, c: &Creds) -> Result<Vec<u8>, String> {
    let rng = rand::SystemRandom::new();
    let failed = |_| "key exchange failed".to_string();
    let mine =
        agreement::EphemeralPrivateKey::generate(&agreement::X25519, &rng).map_err(failed)?;
    let public = mine.compute_public_key().map_err(failed)?;
    let public = public.as_ref();
    let r = post(http, "/pair-verify", &tlv(&[(STEP, &[1]), (KEY, public)]))?;
    // telewizor, który nas usunął ze swojej listy, odmawia właśnie tutaj
    let theirs = need(&r, KEY).map_err(|_| PAIR.to_string())?;
    let peer = agreement::UnparsedPublicKey::new(&agreement::X25519, &theirs);
    let shared = agreement::agree_ephemeral(mine, &peer, <[u8]>::to_vec).map_err(failed)?;
    let box_ = Cipher::new(derive(
        &shared,
        "Pair-Verify-Encrypt-Salt",
        "Pair-Verify-Encrypt-Info",
    ));
    let inner = box_.open(b"PV-Msg02", b"", need(&r, SEALED)?).ok_or(PAIR)?;
    let (id, sign) = (need(&inner, ID)?, need(&inner, SIGNATURE)?);
    let known = signature::UnparsedPublicKey::new(&signature::ED25519, &c.tv_key);
    if id != c.tv
        || known
            .verify(&[&theirs, &id, public].concat(), &sign)
            .is_err()
    {
        return Err(PAIR.into());
    }
    let me = signature::Ed25519KeyPair::from_seed_unchecked(&c.seed).map_err(|e| e.to_string())?;
    let sign = me.sign(&[public, c.id.as_bytes(), &theirs].concat());
    let sealed = box_.seal(
        b"PV-Msg03",
        b"",
        &tlv(&[(ID, c.id.as_bytes()), (SIGNATURE, sign.as_ref())]),
    );
    let r = post(
        http,
        "/pair-verify",
        &tlv(&[(STEP, &[3]), (SEALED, &sealed)]),
    )?;
    match pick(&r, ERROR) {
        Some(_) => Err(PAIR.into()),
        None => Ok(shared),
    }
}

/// Połączenie po parowaniu: ramki do 1024 bajtów, każda z długością i znacznikiem.
pub struct Sealed {
    tcp: TcpStream,
    out: Cipher,
    inp: Cipher,
    buf: Vec<u8>,
    at: usize,
}

impl Sealed {
    pub fn new(tcp: TcpStream, shared: &[u8], salt: &str, write: &str, read: &str) -> Sealed {
        Sealed {
            tcp,
            out: Cipher::new(derive(shared, salt, write)),
            inp: Cipher::new(derive(shared, salt, read)),
            buf: Vec::new(),
            at: 0,
        }
    }
}

impl Read for Sealed {
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        while self.at == self.buf.len() {
            let mut len = [0; 2];
            match self.tcp.read_exact(&mut len) {
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(0),
                r => r?,
            }
            let mut b = vec![0; u16::from_le_bytes(len) as usize + 16];
            self.tcp.read_exact(&mut b)?;
            let n = self.inp.next();
            self.buf = self
                .inp
                .open(&n, &len, b)
                .ok_or(std::io::ErrorKind::InvalidData)?;
            self.at = 0;
        }
        let n = to.len().min(self.buf.len() - self.at);
        to[..n].copy_from_slice(&self.buf[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

impl Write for Sealed {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        let part = &b[..b.len().min(1024)];
        let len = (part.len() as u16).to_le_bytes();
        let n = self.out.next();
        let mut frame = len.to_vec();
        frame.extend(self.out.seal(&n, &len, part));
        self.tcp.write_all(&frame)?;
        Ok(part.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.tcp.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_reply_never_panics() {
        crate::mangled::bytes(&[tlv(&[(6, &[2]), (3, &[7; 300])])], |b| {
            pick(b, 3);
        });
    }

    #[test]
    fn long_values_travel_in_pieces_and_come_back_whole() {
        let long = vec![7u8; 384];
        let b = tlv(&[(STEP, &[1]), (KEY, &long), (SALT, &[9; 16])]);
        assert_eq!(pick(&b, KEY).unwrap(), long);
        assert_eq!(pick(&b, SALT).unwrap(), [9; 16]);
        assert_eq!(pick(&b, STEP).unwrap(), [1]);
        assert!(pick(&b, PROOF).is_none());
        assert!(pick(&[KEY, 200, 1], KEY).is_none());
        assert_eq!(need(&tlv(&[(ERROR, &[2])]), KEY).unwrap_err(), "bad pin");
    }

    #[test]
    fn both_sides_of_srp_meet_only_with_the_same_pin() {
        let n = BigUint::parse_bytes(PRIME.as_bytes(), 16).unwrap();
        let (g, salt, b) = (
            BigUint::from(5u8),
            [3u8; 16],
            BigUint::from_bytes_be(&[0x42; 32]),
        );
        let num = BigUint::from_bytes_be;
        let x = num(&hash(&[&salt, &hash(&[b"Pair-Setup:1234"])]));
        let v = g.modpow(&x, &n);
        let k = num(&hash(&[&padded(&n), &padded(&g)]));
        let server = padded(&((k * &v + g.modpow(&b, &n)) % &n));
        let theirs = |p: &Proof| {
            let u = num(&hash(&[&p.public, &server]));
            let s = (num(&p.public) * v.modpow(&u, &n)).modpow(&b, &n);
            hash(&[&padded(&s)])
        };
        let good = srp("1234", &salt, &server, &[0x17; 32]).unwrap();
        assert_eq!(good.key, theirs(&good));
        let bad = srp("1235", &salt, &server, &[0x17; 32]).unwrap();
        assert_ne!(bad.key, theirs(&bad));
        assert!(srp("1234", &salt, &padded(&n), &[1; 32]).is_none());
    }

    #[test]
    fn a_sealed_connection_carries_more_than_one_frame() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut a = Sealed::new(
            TcpStream::connect(l.local_addr().unwrap()).unwrap(),
            b"s",
            "salt",
            "w",
            "r",
        );
        let mut b = Sealed::new(l.accept().unwrap().0, b"s", "salt", "r", "w");
        let text: Vec<u8> = (0..3000u32).map(|i| i as u8).collect();
        a.write_all(&text).unwrap();
        drop(a);
        let mut got = Vec::new();
        b.read_to_end(&mut got).unwrap();
        assert_eq!(got, text);
    }
}
