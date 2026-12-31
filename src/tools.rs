//! What Windows does for us: share, print, other programs, details of the file, text in pictures.
use crate::{APP_NAME, decode, early, edit::{self, Edit}, video, wide};
use std::path::{Path, PathBuf};
use windows::{
    ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager},
    Foundation::TypedEventHandler,
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::{IStorageItem, StorageFile, Streams::DataWriter},
    Win32::{
        Foundation::*,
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

/// Name and value of what the file says about itself, in the user's own formats.
pub fn details(path: &Path) -> Vec<(&'static str, String)> {
    const WANTED: &[(&str, PCWSTR)] = &[
        ("Name", w!("System.ItemNameDisplay")), ("Taken", w!("System.Photo.DateTaken")), ("Changed", w!("System.DateModified")), ("Type", w!("System.ItemTypeText")),
        ("Size", w!("System.Size")), ("Dimensions", w!("System.Image.Dimensions")), ("Resolution", w!("System.Image.HorizontalResolution")), ("Bit depth", w!("System.Image.BitDepth")),
        ("Length", w!("System.Media.Duration")), ("Frame width", w!("System.Video.FrameWidth")), ("Frame height", w!("System.Video.FrameHeight")), ("Frame rate", w!("System.Video.FrameRate")),
        ("Bit rate", w!("System.Video.TotalBitrate")), ("Camera", w!("System.Photo.CameraManufacturer")), ("Model", w!("System.Photo.CameraModel")), ("Lens", w!("System.Photo.LensModel")),
        ("Aperture", w!("System.Photo.FNumber")), ("Exposure", w!("System.Photo.ExposureTime")), ("ISO", w!("System.Photo.ISOSpeed")), ("Focal length", w!("System.Photo.FocalLength")),
        ("Flash", w!("System.Photo.Flash")), ("Folder", w!("System.ItemFolderPathDisplay")),
    ];
    let mut v = Vec::new();
    unsafe {
        let Ok(store) = SHGetPropertyStoreFromParsingName::<_, _, IPropertyStore>(PCWSTR(wide(path).as_ptr()), None, GPS_DEFAULT) else { return v };
        for (label, name) in WANTED {
            let mut key = PROPERTYKEY::default();
            if PSGetPropertyKeyFromName(*name, &mut key).is_err() { continue }
            let Ok(value) = store.GetValue(&key) else { continue };
            if value.is_empty() { continue }
            if let Ok(p) = PSFormatForDisplayAlloc(&key, &value, PDFF_DEFAULT) {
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
    let n = std::fs::metadata(path).map_or(0, |m| m.len());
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
