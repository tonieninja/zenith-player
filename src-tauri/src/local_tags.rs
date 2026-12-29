//! Edycja tagów plików z dysku: zmiana powstaje w kopii obok i dopiero sprawdzona zastępuje oryginał.
use std::path::{Path, PathBuf};

use lofty::config::WriteOptions;
use lofty::file::{AudioFile, TaggedFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::items::Timestamp;
use lofty::tag::{Accessor, ItemKey, Tag};
use serde::{Deserialize, Serialize};

use crate::local_files::{self, LocalTrack};

#[derive(Serialize, Deserialize, Debug, Default, Clone, PartialEq)]
pub struct Tags {
    title: String,
    artist: String,
    album: String,
    genre: String,
    year: Option<u16>,
    track: Option<u32>,
}

fn open(path: &Path) -> Result<TaggedFile, String> {
    // rozszerzenie bywa mylące (.ogg z Opusem), więc decyduje treść
    let probe = Probe::open(path).map_err(|e| e.to_string())?;
    let probe = probe.guess_file_type().map_err(|e| e.to_string())?;
    probe.read().map_err(|e| e.to_string())
}

fn tags_of(f: &TaggedFile) -> Tags {
    let Some(t) = f.primary_tag().or_else(|| f.first_tag()) else {
        return Tags::default();
    };
    let text = |v: Option<std::borrow::Cow<'_, str>>| v.map(|s| s.to_string()).unwrap_or_default();
    Tags {
        title: text(t.title()),
        artist: text(t.artist()),
        album: text(t.album()),
        genre: text(t.genre()),
        year: t.date().map(|d| d.year),
        track: t.track(),
    }
}

/// Tagi dla skanu takie, jakie pokazuje okno ich edycji.
pub(crate) fn scanned(path: &Path) -> Option<local_files::Tags> {
    let f = open(path).ok()?;
    let t = tags_of(&f);
    let some = |s: String| Some(s).filter(|s| !s.is_empty());
    let first = f.primary_tag().or_else(|| f.first_tag());
    Some(local_files::Tags {
        artist: some(t.artist),
        title: some(t.title),
        album: some(t.album),
        genre: some(t.genre),
        track: t.track,
        year: t.year.map(u32::from),
        disc: first.and_then(|t| t.disk()),
        album_artist: first
            .and_then(|t| t.get_string(ItemKey::AlbumArtist))
            .map(str::to_string),
        duration: None,
    })
}

/// Pierwszy obrazek z tagów formatów, których symphonia nie zna (APEv2 w WavPacku i APE).
pub(crate) fn picture(path: &Path) -> Option<Vec<u8>> {
    let f = open(path).ok()?;
    let first = f.tags().iter().flat_map(|t| t.pictures()).next()?;
    Some(first.data().to_vec())
}

/// Głośność zapisana w tagach pliku, względem -14 LUFS jak wartość od YouTube.
pub(crate) fn loudness(path: &Path) -> Option<f64> {
    let f = open(path).ok()?;
    let gain = |k: ItemKey| {
        let v = f.tags().iter().find_map(|t| t.get_string(k))?;
        let v = v.trim_end_matches(|c: char| c.is_alphabetic() || c.is_whitespace());
        v.trim().parse::<f64>().ok().filter(|g| g.is_finite())
    };
    // ReplayGain wyrównuje do -18 LUFS, a R128 do -23 LUFS i liczy w 1/256 dB
    let replay = gain(ItemKey::ReplayGainTrackGain).or_else(|| gain(ItemKey::ReplayGainAlbumGain));
    replay
        .map(|g| -4.0 - g)
        .or_else(|| gain(ItemKey::R128TrackGain).map(|g| -9.0 - g / 256.0))
}

fn set(t: &mut Tag, to: &Tags) {
    let text = |s: &str| Some(s.trim().to_string()).filter(|s| !s.is_empty());
    match text(&to.title) {
        Some(v) => t.set_title(v),
        None => t.remove_title(),
    }
    match text(&to.artist) {
        Some(v) => t.set_artist(v),
        None => t.remove_artist(),
    }
    match text(&to.album) {
        Some(v) => t.set_album(v),
        None => t.remove_album(),
    }
    match text(&to.genre) {
        Some(v) => t.set_genre(v),
        None => t.remove_genre(),
    }
    match to.track {
        Some(n) => t.set_track(n),
        None => t.remove_track(),
    }
    // pełna data wydania zostaje, gdy zmienia się coś innego niż rok
    if to.year != t.date().map(|d| d.year) {
        match to.year {
            Some(year) => t.set_date(Timestamp {
                year,
                ..Default::default()
            }),
            None => t.remove_date(),
        }
    }
}

struct Copy(PathBuf);

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn write(path: &Path, to: &Tags) -> Result<(), String> {
    let name = path.file_name().ok_or("no file name")?.to_string_lossy();
    let copy = Copy(path.with_file_name(format!(".{}.{name}", std::process::id())));
    std::fs::copy(path, &copy.0).map_err(|e| e.to_string())?;
    let mut f = open(&copy.0)?;
    let sound = |f: &TaggedFile| {
        let p = f.properties();
        (p.sample_rate(), p.channels())
    };
    let (before, length) = (sound(&f), f.properties().duration());
    let kind = f.primary_tag_type();
    if f.primary_tag().is_none() {
        let start = f.first_tag().cloned().map_or_else(
            || Tag::new(kind),
            |mut t| {
                t.re_map(kind);
                t
            },
        );
        f.insert_tag(start);
    }
    set(f.primary_tag_mut().ok_or("tags not supported")?, to);
    // WAV ma też RIFF INFO, a MP3 bywa z ID3v1; stary tytuł w drugim tagu wracałby po ponownym skanie
    let others: Vec<_> = f
        .tags()
        .iter()
        .map(Tag::tag_type)
        .filter(|k| *k != kind)
        .collect();
    for k in others {
        if let Some(t) = f.tag_mut(k) {
            set(t, to);
        }
    }
    f.save_to_path(&copy.0, WriteOptions::default())
        .map_err(|e| e.to_string())?;
    let after = open(&copy.0)?;
    // długość .aac bez nagłówka jest szacowana z rozmiaru, więc tagi ją trochę przesuwają
    let moved = after.properties().duration().abs_diff(length);
    if sound(&after) != before || moved.as_secs() > 0 || tags_of(&after) != tags_of(&f) {
        return Err("the copy did not read back, the file was left alone".into());
    }
    std::fs::File::options()
        .write(true)
        .open(&copy.0)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())?;
    std::fs::rename(&copy.0, path).map_err(|e| e.to_string())
}

/// Dopisuje tytuł, wykonawcę i album tam, gdzie plik ich nie ma; pełnych tagów nie rusza.
pub(crate) fn fill(path: &Path, title: &str, artist: &str, album: &str) -> Result<(), String> {
    let had = tags_of(&open(path)?);
    let or = |has: &str, new: &str| if has.trim().is_empty() { new } else { has }.to_string();
    let to = Tags {
        title: or(&had.title, title),
        artist: or(&had.artist, artist),
        album: or(&had.album, album),
        ..had.clone()
    };
    if to == had {
        return Ok(());
    }
    write(path, &to)
}

pub fn local_tags(id: String) -> Result<Tags, String> {
    let path = local_files::path_of(&id).ok_or("file not found")?;
    Ok(tags_of(&open(&path)?))
}

pub fn local_tags_save(id: String, tags: Tags) -> Result<LocalTrack, String> {
    let path = local_files::path_of(&id).ok_or("file not found")?;
    write(&path, &tags)?;
    let track = local_files::reread(&path).ok_or("file not found")?;
    crate::host::emit("local-scan", serde_json::json!({ "done": true }));
    Ok(track)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::picture::{MimeType, Picture, PictureType};
    use lofty::tag::{ItemValue, TagItem};

    fn tags() -> Tags {
        Tags {
            title: "Zażółć gęślą".into(),
            artist: "Jaźń".into(),
            album: "Próba".into(),
            genre: "Ambient".into(),
            year: Some(1999),
            track: Some(7),
        }
    }

    fn audio(path: &Path) -> Vec<f32> {
        let mut d = crate::native_audio::FileDecoder::open(path).unwrap();
        let mut out = Vec::new();
        while let Some(p) = d.next_packet().unwrap() {
            out.extend_from_slice(p);
        }
        out
    }

    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let d = std::env::temp_dir().join(format!("zenith-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Self(d)
        }

        fn fixture(&self, name: &str) -> PathBuf {
            let to = self.0.join(name);
            let from = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(name);
            std::fs::copy(from, &to).unwrap();
            to
        }

        fn count(&self) -> usize {
            std::fs::read_dir(&self.0).unwrap().count()
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn only_the_empty_tags_of_a_saved_file_are_filled() {
        let d = Dir::new("tags-fill");
        let p = d.fixture("surround51.flac");
        let before = audio(&p);
        write(&p, &Tags::default()).unwrap();
        fill(&p, "One", "Band", "Live").unwrap();
        fill(&p, "Two", "Other", "Else").unwrap();
        let got = tags_of(&open(&p).unwrap());
        assert_eq!([got.title, got.artist, got.album], ["One", "Band", "Live"]);
        assert_eq!(audio(&p), before);
        assert_eq!(d.count(), 1);
    }

    #[test]
    fn writes_every_kind_of_file_and_leaves_the_sound_alone() {
        let dir = Dir::new("tags-all");
        let files = [
            "tone.mp3",
            "surround51.flac",
            "tone.opus",
            "surround51.ogg",
            "tone.m4a",
            "tone.wav",
            "tone.aac",
        ];
        for ext in files {
            let path = dir.fixture(ext);
            let sound = audio(&path);
            write(&path, &tags()).unwrap_or_else(|e| panic!("{ext}: {e}"));
            assert_eq!(tags_of(&open(&path).unwrap()), tags(), "{ext}");
            assert_eq!(audio(&path), sound, "{ext}");
            // puste pola znikają z pliku, a reszta zostaje
            let cleared = Tags {
                genre: String::new(),
                year: None,
                track: None,
                ..tags()
            };
            write(&path, &cleared).unwrap();
            assert_eq!(tags_of(&open(&path).unwrap()), cleared, "{ext}");
        }
        // po kopiach nic nie zostaje
        assert_eq!(dir.count(), files.len());
    }

    #[test]
    fn a_wav_with_riff_info_gets_the_new_title_in_both_tags() {
        use lofty::tag::TagType;
        let dir = Dir::new("tags-riff");
        let path = dir.fixture("tone.wav");
        let mut f = open(&path).unwrap();
        let mut info = Tag::new(TagType::RiffInfo);
        info.set_title("Stary".into());
        f.insert_tag(info);
        f.save_to_path(&path, WriteOptions::default()).unwrap();
        write(&path, &tags()).unwrap();
        let f = open(&path).unwrap();
        let info = f.tag(TagType::RiffInfo).unwrap();
        assert_eq!(info.title().as_deref(), Some(tags().title.as_str()));
        let seen = crate::local_files::read_tags(&path, &dir.0);
        assert_eq!(seen.title.as_deref(), Some(tags().title.as_str()));
        write(
            &path,
            &Tags {
                title: "dwa\r\nwiersze".into(),
                ..tags()
            },
        )
        .unwrap();
        assert_eq!(
            crate::local_files::read_tags(&path, &dir.0)
                .title
                .as_deref(),
            Some("dwa wiersze")
        );
    }

    #[test]
    fn keeps_the_cover_the_full_date_and_the_tags_it_does_not_show() {
        let dir = Dir::new("tags-kept");
        for ext in ["tone.mp3", "surround51.flac", "tone.opus", "tone.m4a"] {
            let path = dir.fixture(ext);
            let mut f = open(&path).unwrap();
            let mut t = Tag::new(f.primary_tag_type());
            t.push_picture(
                Picture::unchecked(vec![0xff, 0xd8, 0xff, 0xe0, 1, 2, 3])
                    .pic_type(PictureType::CoverFront)
                    .mime_type(MimeType::Jpeg)
                    .build(),
            );
            t.push(TagItem::new(
                ItemKey::Composer,
                ItemValue::Text("Kompozytor".into()),
            ));
            t.push(TagItem::new(
                ItemKey::ReplayGainTrackGain,
                ItemValue::Text("-6.00 dB".into()),
            ));
            t.set_date(Timestamp {
                year: 1999,
                month: Some(5),
                day: Some(4),
                ..Default::default()
            });
            f.insert_tag(t);
            f.save_to_path(&path, WriteOptions::default()).unwrap();
            write(&path, &tags()).unwrap();
            let f = open(&path).unwrap();
            let t = f.primary_tag().unwrap();
            assert_eq!(t.pictures().len(), 1, "{ext}");
            assert_eq!(t.get_string(ItemKey::Composer), Some("Kompozytor"), "{ext}");
            assert_eq!(
                t.get_string(ItemKey::ReplayGainTrackGain),
                Some("-6.00 dB"),
                "{ext}"
            );
            assert_eq!(t.date().unwrap().day, Some(4), "{ext}");
            assert_eq!(loudness(&path), Some(2.0), "{ext}");
        }
    }

    #[test]
    fn a_broken_file_stays_as_it_was() {
        let dir = Dir::new("tags-broken");
        let path = dir.0.join("c.mp3");
        std::fs::write(&path, b"to nie jest muzyka").unwrap();
        assert!(write(&path, &tags()).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"to nie jest muzyka");
        assert_eq!(dir.count(), 1);
    }
}
