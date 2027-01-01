//! What Windows is told about the program, whether it is the one that opens pictures, what the installer (Velopack) asks of it, and updates.
use crate::{APP_NAME, album, data_dir, net, trace, ui, video, wide};
use std::{path::{Path, PathBuf}, process::Command, sync::Mutex, time::Duration};
use windows::{
    Win32::{
        Foundation::HWND, System::{Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree}, Registry::*},
        UI::{Shell::*, WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId, SW_SHOWNORMAL}},
    },
    core::{PCWSTR, PWSTR, w},
};

/// Where new versions are, a folder with the files tools/make_installer.sh makes: RUSTVIEW_UPDATES when the program is built. For GitHub
/// that is https://github.com/<name>/<repository>/releases/latest/download. Without it nothing is ever looked for.
const UPDATES: Option<&str> = option_env!("RUSTVIEW_UPDATES");

/// True: the program was started only for this.
pub fn asked(arg: Option<&str>) -> bool {
    match arg {
        Some("--register" | "--veloapp-install") => register(),
        Some("--veloapp-updated") => {
            register();
            if let Some(root) = installed() { tidy(&root.join("packages"), env!("CARGO_PKG_VERSION")) }
        }
        Some("--unregister") => unregister(),
        Some("--veloapp-obsolete") => {}
        Some("--veloapp-uninstall") => {
            unregister();
            // settings and models: nothing of the program stays
            if let Some(d) = data_dir() { let _ = std::fs::remove_dir_all(d); }
        }
        _ => return false,
    }
    true
}

fn keys() -> [String; 4] {
    [format!("Software\\Classes\\Applications\\{APP_NAME}.exe"), format!("Software\\Classes\\{APP_NAME}.picture"), format!("Software\\Classes\\{APP_NAME}.video"), format!("Software\\{APP_NAME}")]
}
const LIST: &str = "Software\\RegisteredApplications";

/// Where "Open with rustview" is written for the menu of the right mouse button: one key for each kind of file, and one for folders.
/// Windows 11 shows it under "Show more options"; what stands above that is only for programs with a signed package.
fn verbs() -> Vec<String> {
    let kinds = album::EXTS.iter().chain(video::EXTS).map(|e| format!("SystemFileAssociations\\.{e}"));
    kinds.chain(["Directory".into()]).map(|k| format!("Software\\Classes\\{k}\\shell\\{APP_NAME}")).collect()
}

/// Adds the program to "Open with" and to the menu of the right mouse button, and to those that can be chosen in Settings, Default apps.
/// It does not become the default by itself: Windows lets only the user do that.
fn register() {
    let Ok(exe) = std::env::current_exe() else { return };
    let set = |key: &str, name: &str, value: &str| unsafe {
        let v = wide(value);
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, PCWSTR(wide(key).as_ptr()), PCWSTR(wide(name).as_ptr()), REG_SZ.0, Some(v.as_ptr().cast()), v.len() as u32 * 2);
    };
    let [app, picture, film, own] = keys();
    let command = format!("\"{}\" \"%1\"", exe.display());
    set(&app, "FriendlyAppName", APP_NAME);
    for (key, name) in [(&app, ""), (&picture, "Picture"), (&film, "Video")] {
        set(&format!("{key}\\shell\\open\\command"), "", &command);
        if !name.is_empty() { set(key, "", name); set(&format!("{key}\\DefaultIcon"), "", &format!("\"{}\",0", exe.display())) }
    }
    set(&format!("{own}\\Capabilities"), "ApplicationName", APP_NAME);
    set(&format!("{own}\\Capabilities"), "ApplicationDescription", "A fast viewer for pictures and videos");
    for (all, kind) in [(album::EXTS, &picture), (video::EXTS, &film)] {
        for e in all {
            set(&format!("{app}\\SupportedTypes"), &format!(".{e}"), "");
            set(&format!("{own}\\Capabilities\\FileAssociations"), &format!(".{e}"), kind.rsplit('\\').next().unwrap_or_default());
        }
    }
    set(LIST, APP_NAME, &format!("{own}\\Capabilities"));
    for v in verbs() {
        // for one file at a time, or ten of them would open ten windows; and never what a double click does
        for (name, value) in [("", &*format!("Open with {APP_NAME}")), ("Icon", &format!("\"{}\",0", exe.display())), ("MultiSelectModel", "Single"), ("NeverDefault", "")] { set(&v, name, value) }
        set(&format!("{v}\\command"), "", &command);
    }
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

fn unregister() {
    unsafe {
        for k in keys() { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(wide(k).as_ptr())); }
        for v in verbs() {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(wide(&v).as_ptr()));
            // the keys above it, as far as nobody else has anything in them
            let mut at = &*v;
            while let Some((above, _)) = at.rsplit_once('\\') && above.ends_with("shell") | above.contains("SystemFileAssociations\\.") && empty(above) {
                let _ = RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(wide(above).as_ptr()));
                at = above;
            }
        }
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(wide(LIST).as_ptr()), PCWSTR(wide(APP_NAME).as_ptr()));
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
}

/// Nothing is in this key, and no value.
fn empty(key: &str) -> bool {
    let (mut k, mut keys, mut values) = (HKEY::default(), 1, 1);
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(wide(key).as_ptr()), None, KEY_READ, &mut k).is_err() { return false }
        let r = RegQueryInfoKeyW(k, None, None, None, Some(&mut keys), None, None, Some(&mut values), None, None, None, None);
        let _ = RegCloseKey(k);
        r.is_ok() && keys == 0 && values == 0
    }
}

/// The program Windows was told about: this one, or another copy of it.
fn registered() -> Option<PathBuf> {
    let (key, mut b, mut n) = (wide(format!("{}\\shell\\open\\command", keys()[0])), [0u16; 1024], 2048);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), None, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&mut n)) }.ok().ok()?;
    let line = String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)]);
    Some(line.strip_prefix('"')?.split_once('"')?.0.into())
}

/// The kinds of files the question is about. The others can be chosen in Settings too.
pub const KINDS: [&str; 6] = ["jpg", "png", "webp", "heic", "gif", "mp4"];

/// Who opens each of KINDS now. None: this program. An empty name: nobody has been chosen.
pub fn owners() -> Vec<Option<String>> {
    let [app, picture, film, _] = keys().map(|k| k.trim_start_matches("Software\\Classes\\").to_lowercase());
    let all: Option<IApplicationAssociationRegistration> = unsafe { CoCreateInstance(&ApplicationAssociationRegistration, None, CLSCTX_INPROC_SERVER) }.ok();
    KINDS.iter().map(|k| unsafe {
        let ext = wide(format!(".{k}"));
        let Some(Ok(p)) = all.as_ref().map(|a| a.QueryCurrentDefault(PCWSTR(ext.as_ptr()), AT_FILEEXTENSION, AL_EFFECTIVE)) else { return Some(String::new()) };
        let id = p.to_string().unwrap_or_default().to_lowercase();
        CoTaskMemFree(Some(p.0.cast()));
        if [&app, &picture, &film].contains(&&id) { return None }
        let (mut b, mut n) = ([0u16; 128], 128);
        let r = AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_FRIENDLYAPPNAME, PCWSTR(ext.as_ptr()), None, Some(PWSTR(b.as_mut_ptr())), &mut n);
        Some(if r.is_ok() { String::from_utf16_lossy(&b[..(n as usize).saturating_sub(1)]) } else { String::new() })
    }).collect()
}

/// Opens Settings where the user can choose this program for each kind of file. Windows 10 shows the page of all programs.
pub fn choose_default() {
    // run from a folder, or the copy that was registered is gone: Settings would not know it
    if !registered().is_some_and(|p| p.is_file()) { register() }
    unsafe { ShellExecuteW(None, w!("open"), PCWSTR(wide(format!("ms-settings:defaultapps?registeredAppUser={APP_NAME}")).as_ptr()), None, None, SW_SHOWNORMAL) };
}

/// Asks once whether this should be the program for pictures: at the third start, when it has shown what it can do, and a while after the
/// picture. Not when it is the default already, and not from a folder nobody has registered.
pub fn ask_default(hwnd: isize) {
    if trace::on() { return } // the checks ask for it themselves
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(3));
        let Some(file) = data_dir().map(|d| d.join("starts.txt")) else { return };
        let was = std::fs::read_to_string(&file).unwrap_or_default();
        let Some(now) = asks(&was) else { return };
        let _ = file.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(&file, &now);
        if now == ASKED && registered().is_some() {
            crate::decode::com_init();
            let who = owners();
            if who[0].is_some() { ui::offer(hwnd, who) }
        }
    });
}

const ASKED: &str = "asked";
/// What is noted after one more start; None: it was asked before.
fn asks(was: &str) -> Option<String> {
    let n = if was.trim() == ASKED { return None } else { was.trim().parse::<u32>().unwrap_or(0) + 1 };
    Some(if n < 3 { n.to_string() } else { ASKED.into() })
}

/// The folder of the installer, when the program was installed by it: this exe is in "current" there.
fn installed() -> Option<PathBuf> {
    let root = std::env::current_exe().ok()?.parent()?.parent()?.to_path_buf();
    root.join("Update.exe").is_file().then_some(root)
}

/// The new version that is ready to be put in place of this one.
static READY: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Once a day, when the window has been open for a while.
pub fn look_for_updates(hwnd: isize) {
    let (Some(from), Some(root), Some(data)) = (UPDATES, installed(), data_dir()) else { return };
    std::thread::spawn(move || {
        let soon = std::env::var_os("RUSTVIEW_TRACE").is_some(); // the checks do not wait
        if !soon { std::thread::sleep(Duration::from_secs(20)) }
        let last = data.join("looked.txt");
        if !soon && std::fs::metadata(&last).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|t| t < Duration::from_secs(20 * 3600))) { return }
        let _ = std::fs::create_dir_all(&data).and_then(|()| std::fs::write(&last, ""));
        // without a word when it does not work: there is another day
        if let Some((version, package)) = newer(from, &root) {
            *READY.lock().unwrap_or_else(|e| e.into_inner()) = Some(package);
            ui::say(hwnd, format!("{APP_NAME} {version} is ready. It is put in place when you close this window."));
        }
    });
}

fn newer(from: &str, root: &Path) -> Option<(String, PathBuf)> {
    let mut list = Vec::new();
    net::fetch(&format!("{from}/releases.win.json"), &mut list, 1 << 20, &|_| true).ok()?;
    let best = newest(&String::from_utf8_lossy(&list), env!("CARGO_PKG_VERSION"))?;
    let to = root.join("packages").join(&best.file);
    if !to.is_file() { net::fetch_file(&format!("{from}/{}", best.file), &to, best.size, &best.sha256, &|_| true).ok()? }
    Some((best.version, to))
}

/// Removes the packages of other versions, which the installer leaves behind. Only when the one of this version is there.
fn tidy(packages: &Path, mine: &str) {
    let Ok(all) = std::fs::read_dir(packages) else { return };
    let own = format!("-{mine}-full.nupkg");
    let (own, other): (Vec<_>, Vec<_>) = all.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "nupkg")).partition(|p| p.to_string_lossy().ends_with(&own));
    if !own.is_empty() { for p in other { let _ = std::fs::remove_file(p); } }
}

#[derive(Debug, PartialEq)]
struct Release { version: String, file: String, sha256: String, size: u64 }

/// The newest whole package in a list of Velopack, if it is newer than `mine`.
fn newest(list: &str, mine: &str) -> Option<Release> {
    let number = |v: &str| -> Option<[u32; 3]> { let mut p = v.split('.').map(|n| n.parse().ok()); Some([p.next()??, p.next()??, p.next()??]) };
    let mut best: Option<Release> = None;
    for o in objects(list) {
        let r = (|| Some(Release { version: field(o, "Version")?, file: field(o, "FileName")?, sha256: field(o, "SHA256")?, size: field(o, "Size")?.parse().ok()? }))();
        let Some(r) = r.filter(|r| field(o, "Type").as_deref() == Some("Full") && r.sha256.len() == 64 && r.size < 300 << 20) else { continue };
        // a name and nothing else: it is put into a folder
        if !r.file.ends_with(".nupkg") || !r.file.chars().all(|c| c.is_ascii_alphanumeric() || "-_.+".contains(c)) { continue }
        let than = best.as_ref().map_or(mine, |b| &b.version);
        if number(&r.version)? > number(than)? { best = Some(r) }
    }
    best
}

/// The innermost {...} of a JSON text.
fn objects(s: &str) -> Vec<&str> {
    let (mut found, mut open, mut text, mut escaped) = (Vec::new(), None, false, false);
    for (i, c) in s.char_indices() {
        if text { match c { _ if escaped => escaped = false, '\\' => escaped = true, '"' => text = false, _ => {} } continue }
        match c { '"' => text = true, '{' => open = Some(i), '}' => if let Some(o) = open.take() { found.push(&s[o..=i]) }, _ => {} }
    }
    found
}

/// A text or a number of a flat JSON object. Texts with escapes are not needed here.
fn field(o: &str, name: &str) -> Option<String> {
    let rest = o[o.find(&format!("\"{name}\""))? + name.len() + 2..].trim_start().strip_prefix(':')?.trim_start();
    Some(match rest.strip_prefix('"') {
        Some(t) => t[..t.find('"')?].to_string(),
        None => rest[..rest.find(|c: char| !c.is_ascii_digit())?].to_string(),
    })
}

/// The window was closed: a new version takes the place of this one, unless another window is still open.
pub fn finish() {
    let Some(package) = READY.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    let Some(root) = installed() else { return };
    let (class, mut at) = (wide(APP_NAME), HWND::default());
    while let Ok(h) = unsafe { FindWindowExW(None, Some(at), PCWSTR(class.as_ptr()), None) } {
        let mut p = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut p)) };
        if p != std::process::id() { return }
        at = h;
    }
    let _ = Command::new(root.join("Update.exe")).args(["--silent", "apply", "--norestart", "--waitPid", &std::process::id().to_string(), "--package"]).arg(package).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_asks_once_at_the_third_start() {
        let (mut file, mut said) = (String::new(), Vec::new());
        for _ in 0..5 { if let Some(f) = asks(&file) { file = f; said.push(file.clone()) } }
        assert_eq!(said, ["1", "2", ASKED]);
        assert_eq!(asks("what is this"), Some("1".into()));
    }

    #[test]
    fn the_menu_entry_is_for_every_kind_and_for_folders() {
        let v = verbs();
        assert_eq!(v.len(), album::EXTS.len() + video::EXTS.len() + 1);
        assert!(v.iter().all(|k| k.starts_with("Software\\Classes\\") && k.ends_with("\\shell\\rustview")));
        assert!(v.contains(&"Software\\Classes\\SystemFileAssociations\\.jxl\\shell\\rustview".into()) && v.contains(&"Software\\Classes\\Directory\\shell\\rustview".into()));
    }

    #[test]
    fn the_newest_whole_package_is_taken() {
        let one = |v: &str, t: &str, f: &str| format!(r#"{{"PackageId":"rustview-app","Version":"{v}","Type":"{t}","FileName":"{f}","SHA1":"x","SHA256":"{}","Size":123,"NotesMarkdown":"a }} \" {{ b"}}"#, "a".repeat(64));
        let list = format!(r#"{{"Assets":[{},{},{},{}]}}"#, one("0.9.0", "Full", "a-0.9.0-full.nupkg"), one("0.10.0", "Full", "a-0.10.0-full.nupkg"), one("0.11.0", "Delta", "a-0.11.0-delta.nupkg"), one("0.12.0", "Full", "..\\\\evil.nupkg"));
        let r = newest(&list, "0.1.0").unwrap();
        assert_eq!((r.version.as_str(), r.file.as_str(), r.size), ("0.10.0", "a-0.10.0-full.nupkg", 123));
        assert!(newest(&list, "0.10.0").is_none() && newest(&list, "1.0.0").is_none());
        assert!(newest("", "0.1.0").is_none() && newest("{\"Assets\":[{}]}", "0.1.0").is_none() && newest("{{{\"", "0.1.0").is_none());
    }

    #[test]
    fn only_packages_of_other_versions_are_removed() {
        let d = std::env::temp_dir().join(format!("rustview-packages-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for f in ["a-0.1.0-full.nupkg", "a-0.1.1-full.nupkg", "a-10.1.1-full.nupkg", "a-0.1.1-delta.nupkg", "notes.txt"] { std::fs::write(d.join(f), "").unwrap() }
        let left = || { let mut l: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect(); l.sort(); l };
        tidy(&d, "0.2.0");
        assert_eq!(left().len(), 5); // its own is not there: hands off
        tidy(&d, "0.1.1");
        assert_eq!(left(), ["a-0.1.1-full.nupkg", "notes.txt"]);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
