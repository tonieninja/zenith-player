//! Dekoder AAC z faad2 dla tego, czego symphonia nie gra: więcej niż dwóch kanałów i HE-AAC w pełnym paśmie.
use std::ffi::{c_char, c_long, c_uchar, c_ulong, c_void};
use std::ptr::NonNull;
use symphonia::core::audio::{AsAudioBufferRef, AudioBuffer, AudioBufferRef, Channels};
use symphonia::core::audio::{Signal, SignalSpec};
use symphonia::core::codecs::{
    CodecDescriptor, CodecParameters, Decoder, DecoderOptions, FinalizeResult, CODEC_TYPE_AAC,
};
use symphonia::core::errors::{decode_error, unsupported_error, Result};
use symphonia::core::formats::Packet;

const FMT_FLOAT: c_uchar = 4;
// ramka AAC ma najwyżej 1024 próbki, a SBR ją podwaja
const FRAME: u64 = 2048;

#[repr(C)]
struct Config {
    object_type: c_uchar,
    sample_rate: c_ulong,
    output_format: c_uchar,
    down_matrix: c_uchar,
    old_adts: c_uchar,
    no_implicit_sbr: c_uchar,
}

#[repr(C)]
struct FrameInfo {
    bytes: c_ulong,
    samples: c_ulong,
    channels: c_uchar,
    error: c_uchar,
    sample_rate: c_ulong,
    sbr: c_uchar,
    object_type: c_uchar,
    header_type: c_uchar,
    front: c_uchar,
    side: c_uchar,
    back: c_uchar,
    lfe: c_uchar,
    position: [c_uchar; 64],
    ps: c_uchar,
}

#[repr(C)]
#[derive(Default)]
struct Asc {
    object_type: c_uchar,
    rate_index: c_uchar,
    rate: c_ulong,
    channels: c_uchar,
    frame_length: c_uchar,
    depends: c_uchar,
    core_delay: u16,
    extension: c_uchar,
    section: c_uchar,
    scalefactor: c_uchar,
    spectral: c_uchar,
    ep: c_uchar,
    sbr: c_char,
    up: c_char,
    down_sbr: c_char,
    ps: c_char,
}

extern "C" {
    fn NeAACDecOpen() -> *mut c_void;
    fn NeAACDecClose(h: *mut c_void);
    fn NeAACDecGetCurrentConfiguration(h: *mut c_void) -> *mut Config;
    fn NeAACDecSetConfiguration(h: *mut c_void, c: *mut Config) -> c_uchar;
    fn NeAACDecInit2(
        h: *mut c_void,
        asc: *mut c_uchar,
        len: c_ulong,
        rate: *mut c_ulong,
        ch: *mut c_uchar,
    ) -> c_char;
    fn NeAACDecPostSeekReset(h: *mut c_void, frame: c_long);
    fn NeAACDecDecode(
        h: *mut c_void,
        info: *mut FrameInfo,
        data: *mut c_uchar,
        len: c_ulong,
    ) -> *mut c_void;
    fn NeAACDecAudioSpecificConfig(data: *mut c_uchar, len: c_ulong, asc: *mut Asc) -> c_char;
}

struct Handle(NonNull<c_void>);

// SAFETY: uchwyt ma jednego właściciela, a faad2 nie trzyma zmiennego stanu globalnego
unsafe impl Send for Handle {}
// SAFETY: Handle nie ma metod na &self; dekoder woła faad2 tylko przez &mut self
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: uchwyt z NeAACDecOpen, zamykany tylko tu, raz
        unsafe { NeAACDecClose(self.0.as_ptr()) }
    }
}

pub struct Faad {
    h: Handle,
    params: CodecParameters,
    buf: AudioBuffer<f32>,
}

// c_ulong ma 64 bity wszędzie poza Windows
#[allow(clippy::unnecessary_cast)]
fn hz(rate: c_ulong) -> u32 {
    rate as u32
}

const RATES: [u32; 13] = [
    96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350,
];

/// Opis strumienia; plik .aac (ADTS) go nie niesie, więc powstaje z nagłówka ramki.
fn config_of(p: &CodecParameters) -> Option<Vec<u8>> {
    if let Some(asc) = p.extra_data.as_deref().filter(|d| d.len() >= 2) {
        return Some(asc.to_vec());
    }
    let rate = RATES.iter().position(|r| Some(*r) == p.sample_rate)? as u8;
    let ch = match p.channels?.count() as u8 {
        8 => 7,
        n @ 1..=6 => n,
        _ => return None,
    };
    Some(vec![(2 << 3) | (rate >> 1), (rate << 7) | (ch << 3)])
}

/// HE-AAC zapisany wprost w nagłówku; sam rdzeń, który gra symphonia, kończy się na połowie pasma.
fn has_sbr(p: &CodecParameters) -> bool {
    let Some(mut asc) = p.extra_data.as_deref().map(<[u8]>::to_vec) else {
        return false;
    };
    let mut out = Asc::default();
    // SAFETY: wskaźnik i długość z jednego Vec, a Asc ma układ mp4AudioSpecificConfig z neaacdec.h
    let code =
        unsafe { NeAACDecAudioSpecificConfig(asc.as_mut_ptr(), asc.len() as c_ulong, &mut out) };
    code == 0 && out.sbr == 1
}

/// Kanały w kolejności biblioteki; powtórzone miejsce dostaje pierwsze wolne, żeby żaden kanał nie zniknął.
fn layout(position: &[u8]) -> Vec<Channels> {
    let mut used = Channels::empty();
    position
        .iter()
        .map(|p| {
            let want = match p {
                1 => Channels::FRONT_CENTRE,
                2 => Channels::FRONT_LEFT,
                3 => Channels::FRONT_RIGHT,
                4 => Channels::SIDE_LEFT,
                5 => Channels::SIDE_RIGHT,
                6 => Channels::REAR_LEFT,
                7 => Channels::REAR_RIGHT,
                8 => Channels::REAR_CENTRE,
                _ => Channels::LFE1,
            };
            let free = |c: &Channels| !used.contains(*c);
            let c = Some(want)
                .filter(free)
                .or_else(|| Channels::all().iter().find(free))
                .unwrap_or(want);
            used |= c;
            c
        })
        .collect()
}

impl Decoder for Faad {
    fn try_new(params: &CodecParameters, _: &DecoderOptions) -> Result<Self> {
        let Some(mut asc) = config_of(params) else {
            return unsupported_error("aac: no stream description");
        };
        // SAFETY: bez argumentów; null odrzuca NonNull
        let Some(h) = NonNull::new(unsafe { NeAACDecOpen() }).map(Handle) else {
            return decode_error("aac: out of memory");
        };
        let (mut rate, mut ch) = (0, 0);
        // SAFETY: konfiguracja należy do niepustego uchwytu, a asc i jego długość pochodzą z jednego Vec
        let ok = unsafe {
            let c = NeAACDecGetCurrentConfiguration(h.0.as_ptr());
            (*c).output_format = FMT_FLOAT;
            (*c).down_matrix = 0;
            NeAACDecSetConfiguration(h.0.as_ptr(), c) == 1
                && NeAACDecInit2(
                    h.0.as_ptr(),
                    asc.as_mut_ptr(),
                    asc.len() as c_ulong,
                    &mut rate,
                    &mut ch,
                ) == 0
        };
        if !ok || rate == 0 || ch == 0 {
            return unsupported_error("aac: stream not supported");
        }
        // bez tego pierwsza ramka jest połykana i dźwięk wyprzedza obraz oraz tekst o jej długość
        // SAFETY: uchwyt po udanym NeAACDecInit2
        unsafe { NeAACDecPostSeekReset(h.0.as_ptr(), 1) };
        let spec = SignalSpec::new(hz(rate), Channels::FRONT_LEFT);
        let mut params = params.clone();
        params.channels = params
            .channels
            .filter(|c| c.count() == ch as usize)
            .or_else(|| {
                Channels::from_bits(
                    Channels::all()
                        .iter()
                        .take(ch as usize)
                        .fold(0, |a, c| a | c.bits()),
                )
            });
        Ok(Self {
            h,
            params,
            buf: AudioBuffer::new(FRAME, spec),
        })
    }

    fn supported_codecs() -> &'static [CodecDescriptor] {
        &[]
    }

    fn reset(&mut self) {
        // SAFETY: uchwyt żyje tak długo jak self
        unsafe { NeAACDecPostSeekReset(self.h.0.as_ptr(), 1) }
    }

    fn codec_params(&self) -> &CodecParameters {
        &self.params
    }

    fn decode(&mut self, packet: &Packet) -> Result<AudioBufferRef<'_>> {
        let mut data = packet.data.to_vec();
        let mut info = std::mem::MaybeUninit::<FrameInfo>::zeroed();
        // SAFETY: data i długość z jednego Vec; FrameInfo to same liczby, więc zera są poprawne i bez zapisu
        let (out, info) = unsafe {
            let out = NeAACDecDecode(
                self.h.0.as_ptr(),
                info.as_mut_ptr(),
                data.as_mut_ptr(),
                data.len() as c_ulong,
            );
            (out as *const f32, info.assume_init())
        };
        self.buf.clear();
        if info.error != 0 {
            return decode_error("aac: broken frame");
        }
        let (total, ch) = (info.samples as usize, info.channels as usize);
        if out.is_null() || ch == 0 || ch > info.position.len() || total == 0 {
            return Ok(self.buf.as_audio_buffer_ref());
        }
        // SAFETY: przy FMT_FLOAT out to `samples` liczb f32 w buforze uchwytu, ważnym do następnego wywołania
        let pcm = unsafe { std::slice::from_raw_parts(out, total) };
        let places = layout(&info.position[..ch]);
        let channels = places.iter().fold(Channels::empty(), |a, c| a | *c);
        let spec = SignalSpec::new(hz(info.sample_rate), channels);
        let frames = total / ch;
        if *self.buf.spec() != spec || self.buf.capacity() < frames {
            self.buf = AudioBuffer::new((frames as u64).max(FRAME), spec);
            self.params.channels = Some(channels);
        }
        self.buf.render_reserved(Some(frames));
        for (i, place) in places.iter().enumerate() {
            // symphonia układa kanały według bitów maski
            let at = places.iter().filter(|c| c.bits() < place.bits()).count();
            for (to, from) in self
                .buf
                .chan_mut(at)
                .iter_mut()
                .zip(pcm[i..].iter().step_by(ch))
            {
                *to = *from;
            }
        }
        Ok(self.buf.as_audio_buffer_ref())
    }

    fn finalize(&mut self) -> FinalizeResult {
        FinalizeResult::default()
    }

    fn last_decoded(&self) -> AudioBufferRef<'_> {
        self.buf.as_audio_buffer_ref()
    }
}

/// Dekoder utworu: symphonia, a tam, gdzie nie daje rady z AAC albo gra pół pasma, faad2.
pub fn open(p: &CodecParameters) -> Result<Box<dyn Decoder>> {
    let opts = DecoderOptions::default();
    let faad = || Faad::try_new(p, &opts).map(|d| Box::new(d) as Box<dyn Decoder>);
    if p.codec == CODEC_TYPE_AAC && has_sbr(p) {
        if let Ok(d) = faad() {
            return Ok(d);
        }
    }
    match symphonia::default::get_codecs().make(p, &opts) {
        Err(e) if p.codec == CODEC_TYPE_AAC => faad().map_err(|_| e),
        made => made,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_an_adts_stream_from_its_rate_and_channels() {
        let mut p = CodecParameters::new();
        p.for_codec(CODEC_TYPE_AAC)
            .with_sample_rate(44_100)
            .with_channels(Channels::from_bits_truncate(0x3f));
        // AAC-LC, 44,1 kHz, układ 6 (5.1), tak samo jak w pliku m4a z ffmpeg
        assert_eq!(config_of(&p), Some(vec![0x12, 0x30]));
        assert!(Faad::try_new(&p, &DecoderOptions::default()).is_ok());
        assert_eq!(config_of(&CodecParameters::new()), None);
    }

    #[test]
    fn repeated_places_keep_every_channel() {
        let all = layout(&[1, 2, 3, 4, 5, 4, 5, 9]);
        let mask = all.iter().fold(Channels::empty(), |a, c| a | *c);
        assert_eq!((all.len(), mask.count()), (8, 8));
        assert_eq!(
            all[..3],
            [
                Channels::FRONT_CENTRE,
                Channels::FRONT_LEFT,
                Channels::FRONT_RIGHT
            ]
        );
    }

    #[test]
    fn garbage_is_an_error_and_not_a_crash() {
        let mut p = CodecParameters::new();
        p.for_codec(CODEC_TYPE_AAC)
            .with_extra_data(Box::from([0x12, 0x30]));
        let mut d = Faad::try_new(&p, &DecoderOptions::default()).unwrap();
        let mut x = 1u32;
        for n in 0..400 {
            let junk: Vec<u8> = (0..n * 3)
                .map(|_| {
                    x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (x >> 24) as u8
                })
                .collect();
            let _ = d.decode(&Packet::new_from_slice(0, 0, 1024, &junk));
        }
        assert!(Faad::try_new(
            p.with_extra_data(Box::from([0xff; 8])),
            &DecoderOptions::default()
        )
        .is_err());
    }
}
