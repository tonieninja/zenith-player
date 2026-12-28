//! Pliki, foldery i linki upuszczone na okno albo otwarte z systemu.
use crate::toast::{self, Tone};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::path::Path;
use std::time::Duration;
use zenith_player_lib as zp;

thread_local! {
    static GOT: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// winit oddaje upuszczone pliki po jednym, więc paczka czeka do końca obsługi zdarzenia.
pub fn file(path: &Path) {
    let n = GOT.with_borrow_mut(|g| {
        g.push(path.to_string_lossy().into_owned());
        g.len()
    });
    if n == 1 {
        slint::Timer::single_shot(Duration::ZERO, || open(GOT.take()));
    }
}

/// Pliki grają od razu, tekst (.lrc, .ttml) trafia do grającego utworu, a foldery do „Na tym komputerze”.
pub fn open(paths: Vec<String>) {
    if let [one] = &paths[..] {
        let is = |ext: &str| Path::new(one).extension().is_some_and(|e| e.eq_ignore_ascii_case(ext));
        if is("json") {
            return crate::settings::backup_dropped(one.into());
        }
        if is("lrc") || is("ttml") {
            return crate::studio::dropped(one.into());
        }
    }
    let task = zp::rt::spawn_blocking(move || zp::local_open_dropped(paths));
    let _ = slint::spawn_local(async move {
        let Ok(got) = task.await else { return };
        let tr = |key: &str| zp::i18n::current().get(key).to_string();
        let tracks: Vec<Value> = got.tracks.iter().map(|t| crate::library::local_track(&json!(t))).collect();
        if let Some(first) = tracks.first() {
            crate::play::tracks(first, &tracks, Some(&tr("libLocal")));
        }
        if got.folders.is_empty() {
            if tracks.is_empty() {
                toast::push(&tr("dropNothing"), Tone::Error);
            }
            return;
        }
        if crate::settings::add_folders(got.folders) {
            toast::push(&tr("dropFoldersAdded"), Tone::Info);
        }
        if tracks.is_empty() {
            crate::play::open_page("library:local".into(), None);
        }
    });
}

/// winit przyjmuje na Windows same pliki, a przeglądarka upuszcza link jako tekst, więc cel jest własny.
#[cfg(windows)]
pub mod target {
    use crate::suggest::{open_link, parse_link, Link};
    use std::cell::Cell;
    use windows::core::{implement, Ref, Result};
    use windows::Win32::Foundation::{HWND, POINTL};
    use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, STGMEDIUM, TYMED_HGLOBAL};
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::System::Ole::{
        IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop, CF_HDROP, CF_UNICODETEXT,
        CLIPBOARD_FORMAT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE,
    };
    use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

    enum Got {
        Files(Vec<String>),
        Link(Link),
    }

    /// Oddaje celowi okna też linki; do wywołania w wątku okna, gdy ma już uchwyt.
    pub fn install(h: HWND) {
        let target: IDropTarget = Target::default().into();
        // SAFETY: h to żywe okno tego wątku, w którym winit wywołał OleInitialize; rejestracja trzyma własną referencję
        unsafe {
            let _ = RevokeDragDrop(h);
            if let Err(e) = RegisterDragDrop(h, &target) {
                zenith_player_lib::diag::warn(format!("[app] drag and drop: {e}"));
            }
        }
    }

    fn medium<T>(data: &IDataObject, format: CLIPBOARD_FORMAT, read: impl FnOnce(&STGMEDIUM) -> T) -> Option<T> {
        let want = FORMATETC {
            cfFormat: format.0,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        // SAFETY: opis formatu żyje przez wywołanie, a zwrócony nośnik zwalniamy raz, po odczycie
        unsafe {
            let mut m = data.GetData(&want).ok()?;
            let out = read(&m);
            ReleaseStgMedium(&mut m);
            Some(out)
        }
    }

    fn files(m: &STGMEDIUM) -> Vec<String> {
        // SAFETY: prosiliśmy o CF_HDROP w HGLOBAL, więc uchwyt jest listą plików ważną do ReleaseStgMedium
        unsafe {
            let drop = HDROP(m.u.hGlobal.0);
            (0..DragQueryFileW(drop, u32::MAX, None))
                .map(|i| {
                    let mut name = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                    let n = DragQueryFileW(drop, i, Some(&mut name)) as usize;
                    String::from_utf16_lossy(&name[..n])
                })
                .collect()
        }
    }

    fn text(m: &STGMEDIUM) -> String {
        // SAFETY: prosiliśmy o CF_UNICODETEXT w HGLOBAL; czytamy najwyżej tyle, ile ma blok, pod jego blokadą
        unsafe {
            let h = m.u.hGlobal;
            let p = GlobalLock(h).cast::<u16>();
            if p.is_null() {
                return String::new();
            }
            let all = std::slice::from_raw_parts(p, GlobalSize(h) / 2);
            let end = all.iter().position(|c| *c == 0).unwrap_or(all.len());
            let out = String::from_utf16_lossy(&all[..end]);
            let _ = GlobalUnlock(h);
            out
        }
    }

    fn read(data: &IDataObject) -> Option<Got> {
        let paths = medium(data, CF_HDROP, files).unwrap_or_default();
        if !paths.is_empty() {
            return Some(Got::Files(paths));
        }
        medium(data, CF_UNICODETEXT, text).and_then(|t| parse_link(&t)).map(Got::Link)
    }

    #[implement(IDropTarget)]
    #[derive(Default)]
    struct Target {
        useful: Cell<bool>,
    }

    impl Target {
        /// Kursor mówi, czy okno przyjmie to, co nad nim wisi; źródło podaje, na co pozwala.
        fn answer(&self, effect: *mut DROPEFFECT) {
            // SAFETY: OLE podaje wskaźnik ważny przez całe wywołanie
            unsafe {
                *effect = match self.useful.get() {
                    false => DROPEFFECT_NONE,
                    true if (*effect).0 & DROPEFFECT_COPY.0 != 0 => DROPEFFECT_COPY,
                    true => DROPEFFECT(effect.read().0 & DROPEFFECT_LINK.0),
                };
            }
        }
    }

    impl IDropTarget_Impl for Target_Impl {
        fn DragEnter(
            &self,
            data: Ref<IDataObject>,
            _: MODIFIERKEYS_FLAGS,
            _: &POINTL,
            effect: *mut DROPEFFECT,
        ) -> Result<()> {
            self.useful.set(data.as_ref().and_then(read).is_some());
            self.answer(effect);
            Ok(())
        }

        fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
            self.answer(effect);
            Ok(())
        }

        fn DragLeave(&self) -> Result<()> {
            Ok(())
        }

        fn Drop(
            &self,
            data: Ref<IDataObject>,
            _: MODIFIERKEYS_FLAGS,
            _: &POINTL,
            effect: *mut DROPEFFECT,
        ) -> Result<()> {
            self.answer(effect);
            if let Some(got) = data.as_ref().and_then(read) {
                // przeciągający program czeka na powrót z tego wywołania
                let _ = slint::invoke_from_event_loop(move || match got {
                    Got::Files(paths) => super::open(paths),
                    Got::Link(l) => open_link(l),
                });
            }
            Ok(())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use windows::Win32::Foundation::HGLOBAL;
        use windows::Win32::System::Memory::{GlobalAlloc, GMEM_MOVEABLE};
        use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
        use windows::Win32::UI::Shell::SHCreateDataObject;

        fn global(bytes: &[u8]) -> HGLOBAL {
            // SAFETY: blok ma dokładnie tyle bajtów, ile kopiujemy, i jest zablokowany na czas kopii
            unsafe {
                let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).unwrap();
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), GlobalLock(h).cast(), bytes.len());
                let _ = GlobalUnlock(h);
                h
            }
        }

        fn wide(s: &str) -> Vec<u8> {
            s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
        }

        fn carrying(format: CLIPBOARD_FORMAT, bytes: &[u8]) -> Option<Got> {
            // SAFETY: OLE działa w tym wątku do końca funkcji, a obiekt danych przejmuje nośnik na własność
            unsafe {
                let data: IDataObject = SHCreateDataObject(None, None, None).unwrap();
                let f = FORMATETC {
                    cfFormat: format.0,
                    ptd: std::ptr::null_mut(),
                    dwAspect: DVASPECT_CONTENT.0,
                    lindex: -1,
                    tymed: TYMED_HGLOBAL.0 as u32,
                };
                let mut m = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, ..Default::default() };
                m.u.hGlobal = global(bytes);
                data.SetData(&f, &m, true).unwrap();
                read(&data)
            }
        }

        #[test]
        fn a_drop_gives_files_or_a_music_link_and_nothing_else() {
            // SAFETY: para OleInitialize i OleUninitialize w jednym wątku testu
            unsafe { OleInitialize(None).unwrap() };
            // DROPFILES: przesunięcie listy, punkt, fNC, fWide = 1
            let mut files: Vec<u8> = [20u32, 0, 0, 0, 1].iter().flat_map(|n| n.to_le_bytes()).collect();
            files.extend(wide(r"C:\Muzyka\Zażółć.flac"));
            files.extend(wide(r"C:\Muzyka\Album"));
            files.extend([0, 0]);
            let Some(Got::Files(got)) = carrying(CF_HDROP, &files) else { panic!("no files") };
            assert_eq!(got, [r"C:\Muzyka\Zażółć.flac", r"C:\Muzyka\Album"]);
            let link = carrying(CF_UNICODETEXT, &wide("https://music.youtube.com/watch?v=HyHNuVaZJ-k"));
            assert!(matches!(link, Some(Got::Link(Link::Track(id))) if id == "HyHNuVaZJ-k"));
            assert!(carrying(CF_UNICODETEXT, &wide("zwykły tekst")).is_none());
            // SAFETY: jak wyżej
            unsafe { OleUninitialize() };
        }
    }
}
