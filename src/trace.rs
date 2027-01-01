//! Timings for the benchmark: with RUSTVIEW_TRACE=<file>, each event is appended with the milliseconds since the process began.
use std::{io::Write, path::PathBuf, sync::OnceLock};
use windows::Win32::{Foundation::FILETIME, System::Threading::{GetCurrentProcess, GetProcessTimes}};

fn target() -> Option<&'static PathBuf> {
    static T: OnceLock<Option<PathBuf>> = OnceLock::new();
    T.get_or_init(|| std::env::var_os("RUSTVIEW_TRACE").map(Into::into)).as_ref()
}

pub fn on() -> bool {
    target().is_some()
}

pub fn event(what: &str) {
    let Some(path) = target() else { return };
    let (mut born, mut a, mut b, mut c) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    let _ = unsafe { GetProcessTimes(GetCurrentProcess(), &mut born, &mut a, &mut b, &mut c) };
    let born = (born.dwHighDateTime as u64) << 32 | born.dwLowDateTime as u64;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos() as u64 / 100 + 116_444_736_000_000_000;
    if let Ok(mut f) = std::fs::File::options().create(true).append(true).open(path) {
        // in one piece: other threads write too
        let _ = f.write_all(format!("{:.1} {what}\n", now.saturating_sub(born) as f64 / 10_000.0).as_bytes());
    }
}
