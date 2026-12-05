use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::native_audio::FileDecoder;
use crate::opus_tags::Tags;

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Original,
    Mp3,
    Flac,
    Wav,
}

fn io(e: std::io::Error) -> String {
    e.to_string()
}

fn pcm16(x: f32) -> i16 {
    (x.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

fn wav_header(sr: u32, data: u32) -> Vec<u8> {
    let mut h = Vec::with_capacity(44);
    h.extend(b"RIFF");
    h.extend(36u32.saturating_add(data).to_le_bytes());
    h.extend(b"WAVEfmt ");
    h.extend(16u32.to_le_bytes());
    h.extend(1u16.to_le_bytes());
    h.extend(2u16.to_le_bytes());
    h.extend(sr.to_le_bytes());
    h.extend((sr * 4).to_le_bytes());
    h.extend(4u16.to_le_bytes());
    h.extend(16u16.to_le_bytes());
    h.extend(b"data");
    h.extend(data.to_le_bytes());
    h
}

fn write_wav(dec: &mut FileDecoder, out: &Path) -> Result<(), String> {
    let sr = dec.sample_rate();
    let mut f = BufWriter::new(File::create(out).map_err(io)?);
    f.write_all(&wav_header(sr, 0)).map_err(io)?;
    let mut data = 0u64;
    let mut bytes = Vec::new();
    while let Some(p) = dec.next_packet()? {
        bytes.clear();
        bytes.extend(p.iter().flat_map(|&x| pcm16(x).to_le_bytes()));
        f.write_all(&bytes).map_err(io)?;
        data += bytes.len() as u64;
    }
    // RIFF liczy rozmiar na 32 bitach, czyli najwyżej ~6 h stereo 48 kHz
    let data = u32::try_from(data)
        .ok()
        .filter(|d| *d < u32::MAX - 36)
        .ok_or("too long for wav")?;
    let mut f = f.into_inner().map_err(|e| e.to_string())?;
    f.seek(SeekFrom::Start(0)).map_err(io)?;
    f.write_all(&wav_header(sr, data)).map_err(io)
}

fn write_mp3(dec: &mut FileDecoder, out: &Path, tags: &Tags) -> Result<(), String> {
    use mp3lame_encoder::{Bitrate, Builder, FlushGap, Id3Tag, InterleavedPcm, Quality};
    let e = |e: &dyn std::fmt::Debug| format!("mp3: {e:?}");
    let art = tags
        .cover_jpeg
        .filter(|c| c.len() <= mp3lame_encoder::MAX_ALBUM_ART_SIZE)
        .unwrap_or_default();
    let mut enc = Builder::new()
        .ok_or("mp3: no encoder")?
        .with_num_channels(2)
        .map_err(|x| e(&x))?
        .with_sample_rate(dec.sample_rate())
        .map_err(|x| e(&x))?
        .with_brate(Bitrate::Kbps320)
        .map_err(|x| e(&x))?
        .with_quality(Quality::NearBest)
        .map_err(|x| e(&x))?
        .with_id3_tag(Id3Tag {
            title: tags.title.as_bytes(),
            artist: tags.artist.as_bytes(),
            album: tags.album.as_bytes(),
            album_art: art,
            year: b"",
            comment: b"",
        })
        .map_err(|x| e(&x))?
        .build()
        .map_err(|x| e(&x))?;
    let mut f = BufWriter::new(File::create(out).map_err(io)?);
    let mut buf = Vec::new();
    while let Some(p) = dec.next_packet()? {
        if p.len() < 2 {
            continue;
        }
        buf.clear();
        buf.reserve(mp3lame_encoder::max_required_buffer_size(p.len() / 2));
        enc.encode_to_vec(InterleavedPcm(p), &mut buf)
            .map_err(|x| e(&x))?;
        f.write_all(&buf).map_err(io)?;
    }
    buf.clear();
    buf.reserve(7200);
    enc.flush_to_vec::<FlushGap>(&mut buf).map_err(|x| e(&x))?;
    f.write_all(&buf).map_err(io)?;
    f.flush().map_err(io)
}

/// Gotowe PCM (stereo przeplatane) do MP3 bez tagów, dla wersji bez wokalu.
pub fn mp3_from_pcm(pcm: &[f32], sr: u32, out: &Path) -> Result<(), String> {
    use mp3lame_encoder::{Bitrate, Builder, FlushGap, InterleavedPcm, Quality};
    let e = |e: &dyn std::fmt::Debug| format!("mp3: {e:?}");
    let mut enc = Builder::new()
        .ok_or("mp3: no encoder")?
        .with_num_channels(2)
        .map_err(|x| e(&x))?
        .with_sample_rate(sr)
        .map_err(|x| e(&x))?
        .with_brate(Bitrate::Kbps256)
        .map_err(|x| e(&x))?
        .with_quality(Quality::NearBest)
        .map_err(|x| e(&x))?
        .build()
        .map_err(|x| e(&x))?;
    let mut f = BufWriter::new(File::create(out).map_err(io)?);
    let mut buf = Vec::new();
    for p in pcm.chunks(2 * 8192) {
        buf.clear();
        buf.reserve(mp3lame_encoder::max_required_buffer_size(p.len() / 2));
        enc.encode_to_vec(InterleavedPcm(p), &mut buf)
            .map_err(|x| e(&x))?;
        f.write_all(&buf).map_err(io)?;
    }
    buf.clear();
    buf.reserve(7200);
    enc.flush_to_vec::<FlushGap>(&mut buf).map_err(|x| e(&x))?;
    f.write_all(&buf).map_err(io)?;
    f.flush().map_err(io)
}

struct FlacSource<'a> {
    dec: &'a mut FileDecoder,
    pending: Vec<i32>,
    done: bool,
    err: Option<String>,
}

impl flacenc::source::Source for FlacSource<'_> {
    fn channels(&self) -> usize {
        2
    }
    fn bits_per_sample(&self) -> usize {
        16
    }
    fn sample_rate(&self) -> usize {
        self.dec.sample_rate() as usize
    }
    fn read_samples<F: flacenc::source::Fill>(
        &mut self,
        block: usize,
        dest: &mut F,
    ) -> Result<usize, flacenc::error::SourceError> {
        while !self.done && self.pending.len() < block * 2 {
            match self.dec.next_packet() {
                Ok(Some(p)) => self.pending.extend(p.iter().map(|&x| i32::from(pcm16(x)))),
                Ok(None) => self.done = true,
                // błąd kończy strumień, a zapis go zgłasza, zamiast zostawić urwany plik
                Err(e) => {
                    self.err = Some(e);
                    self.done = true;
                }
            }
        }
        let n = self.pending.len().min(block * 2) / 2;
        if n == 0 {
            return Ok(0);
        }
        dest.fill_interleaved(&self.pending[..n * 2])?;
        self.pending.drain(..n * 2);
        Ok(n)
    }
}

// shortcut: zakodowane ramki trzymamy w pamięci (~30 MB na 4 min); przy wielogodzinnych nagraniach pisać ramka po ramce
fn write_flac(dec: &mut FileDecoder, out: &Path, tags: &Tags) -> Result<(), String> {
    use flacenc::component::{BitRepr, MetadataBlockData};
    use flacenc::error::Verify;
    let cfg = flacenc::config::Encoder::default()
        .into_verified()
        .map_err(|(_, e)| format!("flac: {e:?}"))?;
    let mut src = FlacSource {
        dec,
        pending: Vec::new(),
        done: false,
        err: None,
    };
    let mut stream = flacenc::encode_with_fixed_block_size(&cfg, &mut src, cfg.block_size)
        .map_err(|e| format!("flac: {e:?}"))?;
    if let Some(e) = src.err {
        return Err(e);
    }
    // ostatnia, krótsza ramka obniża minimum, a min != max to dla dekoderów strumień o zmiennym bloku
    stream
        .stream_info_mut()
        .set_block_sizes(cfg.block_size, cfg.block_size)
        .map_err(|e| format!("flac: {e:?}"))?;
    let mut blocks = vec![(4, crate::opus_tags::vorbis_comment(tags, false))];
    if let Some(c) = tags.cover_jpeg {
        blocks.push((6, crate::opus_tags::picture(c)));
    }
    for (tag, data) in blocks {
        let b = MetadataBlockData::new_unknown(tag, &data).map_err(|e| format!("flac: {e:?}"))?;
        stream.add_metadata_block(b);
    }
    let mut sink = flacenc::bitsink::ByteSink::new();
    stream
        .write(&mut sink)
        .map_err(|e| format!("flac: {e:?}"))?;
    std::fs::write(out, sink.as_slice()).map_err(io)
}

/// Pierwsza wolna nazwa: „Wykonawca - Tytuł.mp3”, potem „… (2).mp3”.
fn free_path(dir: &Path, base: &str, ext: &str) -> PathBuf {
    let mut p = dir.join(format!("{base}.{ext}"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{base} ({n}).{ext}"));
        n += 1;
    }
    p
}

pub fn export(
    src: &Path,
    dir: &Path,
    base: &str,
    format: Format,
    tags: &Tags,
) -> Result<PathBuf, String> {
    let ext = match format {
        Format::Original => src.extension().and_then(|e| e.to_str()).unwrap_or("audio"),
        Format::Mp3 => "mp3",
        Format::Flac => "flac",
        Format::Wav => "wav",
    };
    let out = free_path(dir, base, ext);
    // zapis idzie do pliku tymczasowego, żeby przerwany eksport nie zostawił połowy utworu pod dobrą nazwą
    let part = out.with_extension(format!("{ext}.part"));
    let r = match format {
        Format::Original => std::fs::copy(src, &part).map(|_| ()).map_err(io),
        _ => FileDecoder::open(src).and_then(|mut dec| match format {
            Format::Mp3 => write_mp3(&mut dec, &part, tags),
            Format::Flac => write_flac(&mut dec, &part, tags),
            _ => write_wav(&mut dec, &part),
        }),
    };
    match r.and_then(|()| std::fs::rename(&part, &out).map_err(io)) {
        Ok(()) => Ok(out),
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

/// Kopia pobranego utworu w wybranym folderze i formacie, z tytułem, wykonawcą i okładką.
#[tauri::command]
pub async fn downloads_export(id: String, format: Format, dir: String) -> Result<String, String> {
    let meta = crate::downloads::meta_for(&id).ok_or("not downloaded")?;
    let src = crate::downloads::file_for(&id).ok_or("not downloaded")?;
    let dir = PathBuf::from(dir);
    if !dir.is_dir() {
        return Err("no such folder".into());
    }
    let cover = match meta.cover.as_str() {
        "" => None,
        url => crate::cover_cache::get(544, url.to_string()).await.ok(),
    };
    tauri::async_runtime::spawn_blocking(move || {
        let who = if meta.artist.is_empty() {
            meta.title.clone()
        } else {
            format!("{} - {}", meta.artist, meta.title)
        };
        let tags = Tags {
            title: &meta.title,
            artist: &meta.artist,
            album: &meta.album,
            cover_jpeg: cover.as_deref(),
        };
        export(
            &src,
            &dir,
            &crate::export_file::safe_name(&who),
            format,
            &tags,
        )
        .map(|p| p.display().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.webm")
    }

    fn tags() -> Tags<'static> {
        Tags {
            title: "Tone",
            artist: "Zenith",
            album: "",
            cover_jpeg: None,
        }
    }

    fn decoded_seconds(p: &Path) -> f64 {
        let mut d = FileDecoder::open(p).unwrap();
        let sr = f64::from(d.sample_rate());
        let mut n = 0usize;
        while let Some(x) = d.next_packet().unwrap() {
            n += x.len() / 2;
        }
        n as f64 / sr
    }

    #[test]
    fn exports_play_back_with_the_same_length() {
        let dir = std::env::temp_dir().join(format!("zenith-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in [Format::Wav, Format::Flac, Format::Mp3, Format::Original] {
            let out = export(&tone(), &dir, "Zenith - Tone", f, &tags()).unwrap();
            let secs = decoded_seconds(&out);
            assert!((secs - 3.0).abs() < 0.15, "{f:?} {secs}");
        }
        assert!(
            dir.join("Zenith - Tone (2).webm").exists() || dir.join("Zenith - Tone.webm").exists()
        );
        let head = std::fs::read(dir.join("Zenith - Tone.flac")).unwrap();
        assert_eq!(&head[..4], b"fLaC");
        assert!(head.windows(10).any(|w| w == b"TITLE=Tone"));
        let mp3 = std::fs::read(dir.join("Zenith - Tone.mp3")).unwrap();
        assert_eq!(&mp3[..3], b"ID3");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
