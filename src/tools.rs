//! What Windows does for us: share, print, other programs, details of the file, text in pictures.
use crate::{APP_NAME, album, decode, early, edit::{self, Edit}, video, wide};
use std::path::{Path, PathBuf};
use windows::{
    ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager},
    Foundation::TypedEventHandler,
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::{IStorageItem, StorageFile, Streams::DataWriter},
    Win32::{
        Foundation::*, Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW},
        System::{Com::{CoTaskMemFree, IDataObject}},
        UI::{Shell::{*, PropertiesSystem::*}, WindowsAndMessaging::*},
    },
    core::*,
};

/// A file as Windows' newer interfaces take it.
pub struct Shared(StorageFile);
// SAFETY: StorageFile is agile: Windows lets any thread use it.
unsafe impl Send for Shared {}
impl Shared { fn file(&self) -> &StorageFile { &self.0 } }

/// Opens Windows' share window for a file. `file` comes from `share_file`, made on another thread.
pub fn share(hwnd: HWND, file: Shared) -> Result<()> {
    unsafe {
        let i = factory::<DataTransferManager, IDataTransferManagerInterop>()?;
        let m: DataTransferManager = i.GetForWindow(hwnd)?;
        m.DataRequested(&TypedEventHandler::<DataTransferManager, DataRequestedEventArgs>::new(move |_, args| {
            let data = args.ok()?.Request()?.Data()?;
            data.Properties()?.SetTitle(&file.file().Name()?)?;
            let item: IStorageItem = file.file().cast()?;
            data.SetStorageItemsReadOnly(&windows_collections::IIterable::<IStorageItem>::from(vec![Some(item)]))?;
            Ok(())
        }))?;
        i.ShowShareUIForWindow(hwnd)
    }
}

pub fn share_file(path: &Path) -> Result<Shared> {
    StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join().map(Shared)
}

/// Windows' own print window. Turned pictures and formats it does not know are printed from a copy.
pub fn print(path: &Path, turns: u8) -> Result<()> {
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let known = ["jpg", "jpeg", "png", "bmp", "tif", "tiff", "gif"].contains(&ext.as_str());
    let file = if known && turns == 0 { path.to_path_buf() } else {
        let dir = std::env::temp_dir().join(APP_NAME);
        std::fs::create_dir_all(&dir)?;
        let to = dir.join(path.file_stem().unwrap_or_default()).with_extension("jpg");
        edit::save(path, &to, &Edit { turns, ..Default::default() }, None, None)?;
        to
    };
    let (file, class) = (wide(&file), wide("SystemFileAssociations\\image"));
    let mut i = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_CLASSNAME | SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC, lpVerb: w!("print"),
        lpFile: PCWSTR(file.as_ptr()), lpClass: PCWSTR(class.as_ptr()), nShow: SW_SHOWNORMAL.0, ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut i) }
}

/// Programs that open this kind of file, as Explorer suggests them; not this one.
pub fn programs(path: &Path) -> Vec<(String, IAssocHandler)> {
    let ext = format!(".{}", path.extension().unwrap_or_default().to_string_lossy());
    let mut v = Vec::new();
    unsafe {
        let Ok(all) = SHAssocEnumHandlers(PCWSTR(wide(ext).as_ptr()), ASSOC_FILTER_RECOMMENDED) else { return v };
        loop {
            let (mut one, mut n) = ([None], 0);
            if all.Next(&mut one, Some(&mut n)).is_err() || n == 0 { break }
            let [Some(h)] = one else { break };
            let text = |p: Result<PWSTR>| p.ok().map(|p| { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0.cast())); s });
            if let Some(name) = text(h.GetUIName()) && !text(h.GetName()).unwrap_or_default().to_lowercase().ends_with(&format!("{APP_NAME}.exe")) && v.len() < 20 { v.push((name, h)) }
        }
    }
    v
}

pub fn open_in(h: &IAssocHandler, path: &Path) -> Result<()> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide(path).as_ptr()), None)?;
        let data: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
        h.Invoke(&data)
    }
}

pub fn set_background(path: &Path) -> Result<()> {
    unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, Some(wide(path).as_mut_ptr().cast()), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) }
}

pub fn set_lock_screen(path: &Path) -> Result<()> {
    windows::System::UserProfile::LockScreen::SetImageFileAsync(share_file(path)?.file())?.join()
}

/// The question which file to open, beginning in `dir`. None: cancelled.
pub fn ask_what(hwnd: HWND, dir: Option<&Path>) -> Option<PathBuf> {
    use windows::Win32::{System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance}, UI::Shell::Common::COMDLG_FILTERSPEC};
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let all = wide(album::EXTS.iter().chain(video::EXTS).map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";"));
        d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Photos and videos"), pszSpec: PCWSTR(all.as_ptr()) }, COMDLG_FILTERSPEC { pszName: w!("All files"), pszSpec: w!("*.*") }]).ok()?;
        if let Some(Ok(dir)) = dir.map(|p| SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide(p).as_ptr()), None)) { let _ = d.SetFolder(&dir); }
        d.Show(Some(hwnd)).ok()?;
        let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = p.to_string().ok()?;
        CoTaskMemFree(Some(p.0.cast()));
        Some(path.into())
    }
}

/// A new name for a file, beside where it was. Never over another file.
pub fn rename(from: &Path, name: &str) -> std::result::Result<PathBuf, String> {
    let name = name.trim().trim_end_matches('.');
    if name.is_empty() { return Err("A file needs a name".into()) }
    if name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) || name.chars().any(char::is_control) { return Err("A name cannot have \\ / : * ? \" < > |".into()) }
    // without its ending Windows would not know what it is any more: "v1.2" means "v1.2.jpg". Another ending of a picture is meant as it is written
    let known = |e: &str| from.extension().is_some_and(|x| x.eq_ignore_ascii_case(e)) || album::EXTS.iter().chain(video::EXTS).any(|x| x.eq_ignore_ascii_case(e));
    let to = from.with_file_name(match from.extension() {
        Some(own) if !Path::new(name).extension().and_then(|e| e.to_str()).is_some_and(known) => format!("{name}.{}", own.to_string_lossy()),
        _ => name.into(),
    });
    if to == from { return Ok(to) }
    unsafe { MoveFileExW(PCWSTR(wide(from).as_ptr()), PCWSTR(wide(&to).as_ptr()), MOVE_FILE_FLAGS(0)) }
        .map_err(|e| if e.code() == ERROR_ALREADY_EXISTS.to_hresult() { format!("There is a {} already", to.file_name().unwrap_or_default().to_string_lossy()) } else { format!("Not renamed: {}", e.message().trim()) })?;
    Ok(to)
}

/// The question "where to?" for a picture. `added` goes behind its name; `same`: its own format is offered whatever it is. None: cancelled.
pub fn ask_where(hwnd: HWND, from: &Path, added: &str, same: bool) -> Option<PathBuf> {
    use windows::Win32::{System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance}, UI::Shell::Common::COMDLG_FILTERSPEC};
    unsafe {
        let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let own = from.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let (name, star) = (own.to_uppercase(), format!("*.{own}"));
        let mut kinds = vec![("JPEG", "*.jpg;*.jpeg", "jpg"), ("PNG", "*.png", "png"), ("TIFF", "*.tif;*.tiff", "tif"), ("BMP", "*.bmp", "bmp")];
        if same && !kinds.iter().any(|k| k.1.split(';').any(|e| e == star)) { kinds.insert(0, (&name, &star, &own)) }
        if video::is_video(from) { kinds.truncate(1) }
        let texts: Vec<_> = kinds.iter().map(|k| (wide(k.0), wide(k.1))).collect();
        let specs: Vec<_> = texts.iter().map(|t| COMDLG_FILTERSPEC { pszName: PCWSTR(t.0.as_ptr()), pszSpec: PCWSTR(t.1.as_ptr()) }).collect();
        d.SetFileTypes(&specs).ok()?;
        let ext = from.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let k = kinds.iter().position(|k| k.1.split(';').any(|e| e[2..] == ext)).unwrap_or(0);
        d.SetFileTypeIndex(k as u32 + 1).ok()?;
        d.SetDefaultExtension(PCWSTR(wide(kinds[k].2).as_ptr())).ok()?;
        d.SetFileName(PCWSTR(wide(format!("{}{added}.{}", from.file_stem().unwrap_or_default().to_string_lossy(), kinds[k].2)).as_ptr())).ok()?;
        if let Some(Ok(dir)) = from.parent().map(|p| SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide(p).as_ptr()), None)) { let _ = d.SetFolder(&dir); }
        d.Show(Some(hwnd)).ok()?;
        let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = p.to_string().ok()?;
        CoTaskMemFree(Some(p.0.cast()));
        Some(path.into())
    }
}

/// What a file says about itself, for the card beside it: when it was made, what goes with its size, the camera, and how it was taken.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Facts { pub when: String, pub more: String, pub camera: String, pub how: String }

pub fn facts(path: &Path) -> Facts { gathered(&details(path)) }

fn gathered(all: &[(&'static str, String)]) -> Facts {
    let get = |k: &str| all.iter().find(|d| d.0 == k).map(|d| d.1.trim().trim_end_matches('.').to_string()).unwrap_or_default();
    let row = |v: &[String]| v.iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" · ");
    // "NIKON CORPORATION" and "NIKON D750" are one camera
    let (maker, model) = (get("Camera"), get("Model"));
    let first = maker.split_whitespace().next().unwrap_or_default().to_lowercase();
    let camera = if model.to_lowercase().starts_with(&first) { model } else { format!("{maker} {model}").trim().into() };
    let bits = get("Bit depth");
    Facts {
        when: if get("Taken").is_empty() { get("Changed") } else { get("Taken") },
        more: row(&[get("Size"), get("Resolution"), if bits.is_empty() { bits } else { format!("{bits} bit") }, get("Length"), get("Frame rate"), get("Bit rate")]),
        camera, how: row(&[get("Lens"), get("Focal length"), get("Aperture"), get("Exposure").replace(" sec", " s"), get("ISO").replace("ISO-", "ISO "), get("Flash")]),
    }
}

/// Name and value, in the user's own formats.
pub fn details(path: &Path) -> Vec<(&'static str, String)> {
    const WANTED: &[(&str, PCWSTR)] = &[
        ("Taken", w!("System.Photo.DateTaken")), ("Changed", w!("System.DateModified")), ("Size", w!("System.Size")), ("Resolution", w!("System.Image.HorizontalResolution")), ("Bit depth", w!("System.Image.BitDepth")),
        ("Length", w!("System.Media.Duration")), ("Frame rate", w!("System.Video.FrameRate")), ("Bit rate", w!("System.Video.TotalBitrate")),
        ("Camera", w!("System.Photo.CameraManufacturer")), ("Model", w!("System.Photo.CameraModel")), ("Lens", w!("System.Photo.LensModel")), ("Focal length", w!("System.Photo.FocalLength")),
        ("Aperture", w!("System.Photo.FNumber")), ("Exposure", w!("System.Photo.ExposureTime")), ("ISO", w!("System.Photo.ISOSpeed")), ("Flash", w!("System.Photo.Flash")),
    ];
    let mut v = Vec::new();
    unsafe {
        let Ok(store) = SHGetPropertyStoreFromParsingName::<_, _, IPropertyStore>(PCWSTR(wide(path).as_ptr()), None, GPS_DEFAULT) else { return v };
        for (label, name) in WANTED {
            let mut key = PROPERTYKEY::default();
            if PSGetPropertyKeyFromName(*name, &mut key).is_err() { continue }
            let Ok(value) = store.GetValue(&key) else { continue };
            if value.is_empty() { continue }
            if let Ok(p) = PSFormatForDisplayAlloc(&key, &value, if matches!(*label, "Taken" | "Changed") { PDFF_LONGDATE } else { PDFF_DEFAULT }) {
                // Windows puts invisible direction marks into dates and sizes
                let s: String = p.to_string().unwrap_or_default().chars().filter(|c| !matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}')).collect();
                CoTaskMemFree(Some(p.0.cast()));
                if !s.trim().is_empty() { v.push((*label, s)) }
            }
        }
    }
    v
}

/// "JPG", "2.7 MB"
pub fn kind_and_size(path: &Path) -> (String, String) {
    let Ok(n) = std::fs::metadata(path).map(|m| m.len()) else { return Default::default() };
    let size = match n { 0..1024 => format!("{n} B"), 1024..1_048_576 => format!("{:.0} KB", n as f64 / 1024.0), _ => format!("{:.1} MB", n as f64 / 1_048_576.0) };
    (path.extension().unwrap_or_default().to_string_lossy().to_uppercase(), size)
}

#[derive(Clone, Debug)]
pub struct Line { pub text: String, /** Left, top, right, bottom as parts of the picture as it is seen. */ pub at: [f64; 4] }

/// Reads the text in a picture with Windows' own recognition, in the languages of this user. Nothing leaves the computer.
pub fn text(path: &Path, turns: u8) -> std::result::Result<Vec<Line>, String> {
    let err = |e: Error| e.message();
    let engine = OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| "Windows has no text recognition for your languages. Add one in Settings, Time & language.".to_string())?;
    let img = decode::whole(path, decode::MAX_PIXELS).map_err(err)?;
    // large letters are read as well from a smaller copy, and faster
    let most = OcrEngine::MaxImageDimension().unwrap_or(2600).min(4000);
    let mut small = early::boxed(&img, (most, most));
    small.orientation = img.orientation;
    let i = edit::render(&small, &Edit { turns, ..Default::default() });
    if i.w.max(i.h) > OcrEngine::MaxImageDimension().unwrap_or(2600) { return Err("This picture is too long for text recognition.".into()) }
    let run = || -> Result<Vec<Line>> {
        let w = DataWriter::new()?;
        w.WriteBytes(&i.bgra)?;
        let b = SoftwareBitmap::CreateCopyFromBuffer(&w.DetachBuffer()?, BitmapPixelFormat::Bgra8, i.w as i32, i.h as i32)?;
        let found = engine.RecognizeAsync(&b)?.join()?;
        let mut lines = Vec::new();
        for l in found.Lines()? {
            let mut at = [f64::MAX, f64::MAX, 0.0, 0.0];
            for word in l.Words()? {
                let r = word.BoundingRect()?;
                at = [at[0].min(r.X as f64), at[1].min(r.Y as f64), at[2].max((r.X + r.Width) as f64), at[3].max((r.Y + r.Height) as f64)];
            }
            let (w, h) = (i.w as f64, i.h as f64);
            lines.push(Line { text: l.Text()?.to_string(), at: [at[0] / w, at[1] / h, at[2] / w, at[3] / h] });
        }
        Ok(lines)
    };
    run().map_err(err)
}

/// Can be saved over or beside: everything that can be opened, except animations.
pub fn editable(path: &Path) -> bool {
    !video::is_video(path) && !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facts_are_put_together() {
        let d = |v: &[(&'static str, &str)]| gathered(&v.iter().map(|(k, v)| (*k, v.to_string())).collect::<Vec<_>>());
        let f = d(&[("Taken", "14 August 2026 11:42"), ("Changed", "1 January 2027"), ("Size", "8.4 MB"), ("Resolution", "72 dpi"), ("Bit depth", "24"), ("Camera", "NIKON CORPORATION"), ("Model", "NIKON D750"), ("Focal length", "50 mm"), ("Aperture", "f/5.6"), ("Exposure", "1/640 sec."), ("ISO", "ISO-100")]);
        assert_eq!(f, Facts { when: "14 August 2026 11:42".into(), more: "8.4 MB · 72 dpi · 24 bit".into(), camera: "NIKON D750".into(), how: "50 mm · f/5.6 · 1/640 s · ISO 100".into() });
        assert_eq!(d(&[("Camera", "Apple"), ("Model", "iPhone 15")]).camera, "Apple iPhone 15");
        assert_eq!(d(&[("Changed", "today")]), Facts { when: "today".into(), ..Default::default() });
    }

    #[test]
    fn a_new_name_never_lands_on_another_file() {
        let d = std::env::temp_dir().join(format!("rustview-rename-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (a, b) = (d.join("a.jpg"), d.join("b.jpg"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        assert!(rename(&a, "b.jpg").unwrap_err().contains("already") && rename(&a, "x/y.jpg").is_err() && rename(&a, " . ").is_err());
        assert_eq!(rename(&a, " c d.jpg ").unwrap(), d.join("c d.jpg"));
        assert!(!a.exists() && std::fs::read(&b).unwrap() == b"b" && std::fs::read(d.join("c d.jpg")).unwrap() == b"a");
        // what it is stays at its end, unless it is changed on purpose
        assert_eq!(rename(&d.join("c d.jpg"), "v1.2").unwrap(), d.join("v1.2.jpg"));
        assert!(rename(&d.join("v1.2.jpg"), "b").unwrap_err().contains("b.jpg already"));
        assert_eq!(rename(&d.join("v1.2.jpg"), "e.JPEG").unwrap(), d.join("e.JPEG"));
        // only the letters' size changes
        assert!(rename(&b, "B.jpg").is_ok());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
