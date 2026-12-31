//! Time from starting a viewer until the picture's magenta centre is on screen, for any viewer:
//! bench_open <runs> <picture> photos | <exe>
//! Resolution: one screen capture (printed). Prints the median, the fastest and slowest run, and the memory afterwards.
use std::{os::windows::ffi::OsStrExt, path::Path, process::Command, thread::sleep, time::{Duration, Instant}};
use windows::{Win32::{Foundation::*, Graphics::Gdi::*, System::{ProcessStatus::*, Threading::*}, UI::{HiDpi::*, Shell::*, WindowsAndMessaging::*}}, core::*};

struct Screen { dc: HDC, mem: HDC, px: *mut u32, w: i32, h: i32 }
impl Screen {
    unsafe fn new() -> Screen { unsafe {
        let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let dc = GetDC(None);
        let mem = CreateCompatibleDC(Some(dc));
        let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut px = std::ptr::null_mut();
        let b = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut px, None, 0).unwrap();
        SelectObject(mem, b.into());
        Screen { dc, mem, px: px.cast(), w, h }
    } }
    /// How many of a grid of points are magenta.
    fn magenta(&self) -> usize { unsafe {
        let _ = BitBlt(self.mem, 0, 0, self.w, self.h, Some(self.dc), 0, 0, SRCCOPY);
        let near = |p: u32| (p >> 16 & 255) > 225 && (p >> 8 & 255) < 40 && (p & 255) > 225;
        (0..self.h).step_by(16).flat_map(|y| (0..self.w).step_by(16).map(move |x| (x, y))).filter(|&(x, y)| near(*self.px.add((y * self.w + x) as usize))).count()
    } }
}

fn pids(exe: &str) -> Vec<u32> { unsafe {
    let mut ids = [0u32; 4096]; let mut n = 0;
    let _ = EnumProcesses(ids.as_mut_ptr(), size_of_val(&ids) as u32, &mut n);
    ids[..n as usize / 4].iter().copied().filter(|&p| {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, p) else { return false };
        let mut b = [0u16; 1024]; let mut len = 1024;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        ok && String::from_utf16_lossy(&b[..len as usize]).to_lowercase().ends_with(&exe.to_lowercase())
    }).collect()
} }

fn memory(pid: u32) -> usize { unsafe {
    let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return 0 };
    let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
    let _ = GetProcessMemoryInfo(h, (&raw mut m).cast(), size_of_val(&m) as u32);
    let _ = CloseHandle(h);
    m.PrivateUsage
} }

/// Above whatever else is open, or it could not be seen.
unsafe extern "system" fn raise(h: HWND, l: LPARAM) -> BOOL { unsafe {
    let ids = &*(l.0 as *const Vec<u32>);
    let mut p = 0; GetWindowThreadProcessId(h, Some(&mut p));
    if ids.contains(&p) && IsWindowVisible(h).as_bool() && GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0 {
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    }
    true.into()
} }

fn main() { unsafe {
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let a: Vec<String> = std::env::args().collect();
    let (runs, pic, app) = (a[1].parse::<usize>().unwrap(), std::path::absolute(&a[2]).unwrap(), a[3].clone());
    let photos = app == "photos";
    let name = if photos { "\\Photos.exe".to_string() } else { format!("\\{}", Path::new(&app).file_name().unwrap().to_string_lossy()) };
    let screen = Screen::new();
    let t = Instant::now();
    assert!(screen.magenta() < 20, "something magenta is on screen already");
    let capture = t.elapsed().as_secs_f64() * 1000.0;
    let before = pids(&name);
    assert!(before.is_empty() || photos, "{name} is running already");
    if !before.is_empty() { println!("note: Photos was already running (background process): these are warm starts") }
    let (mut times, mut mem) = (Vec::new(), 0);
    for _ in 0..runs {
        let t = Instant::now();
        if photos {
            let uri: Vec<u16> = format!("ms-photos:viewer?fileName={}", pic.display()).encode_utf16().chain([0]).collect();
            ShellExecuteW(None, w!("open"), PCWSTR(uri.as_ptr()), None, None, SW_SHOWNORMAL);
        } else {
            Command::new(&app).arg(&pic).spawn().unwrap();
        }
        let mut seen = true;
        while screen.magenta() < 60 {
            let mine: Vec<u32> = pids(&name).into_iter().filter(|p| !before.contains(p)).collect();
            let _ = EnumWindows(Some(raise), LPARAM(&raw const mine as isize));
            if t.elapsed() > Duration::from_secs(8) { seen = false; break }
        }
        if seen { times.push(t.elapsed().as_secs_f64() * 1000.0) } else { println!("one run was not seen") }
        sleep(Duration::from_millis(700));
        let mine: Vec<u32> = pids(&name).into_iter().filter(|p| !before.contains(p)).collect();
        mem = mine.iter().map(|&p| memory(p)).sum::<usize>();
        // close it as a user would; only processes that were not there before are ended
        unsafe extern "system" fn close(h: HWND, l: LPARAM) -> BOOL { unsafe {
            let ids = &*(l.0 as *const (Vec<u32>, String));
            let mut p = 0; GetWindowThreadProcessId(h, Some(&mut p));
            let mut b = [0u16; 512]; let n = GetWindowTextW(h, &mut b) as usize;
            let titled = !ids.1.is_empty() && String::from_utf16_lossy(&b[..n]).contains(&ids.1);
            if IsWindowVisible(h).as_bool() && (ids.0.contains(&p) || titled) { let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)); }
            true.into()
        } }
        let who = (mine.clone(), if photos { pic.file_name().unwrap().to_string_lossy().into_owned() } else { String::new() });
        let _ = EnumWindows(Some(close), LPARAM(&raw const who as isize));
        sleep(Duration::from_millis(400));
        for p in mine { if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, p) { let _ = TerminateProcess(h, 0); let _ = CloseHandle(h); } }
        let t = Instant::now();
        while screen.magenta() >= 20 { assert!(t.elapsed() < Duration::from_secs(10), "the window did not close"); sleep(Duration::from_millis(50)) }
        sleep(Duration::from_millis(300));
    }
    let Some(&first) = times.first() else { println!("{name}: never seen"); return };
    times.sort_by(f64::total_cmp);
    println!("{:<14} {:<18} median {:>6.0} ms   min {:>6.0}   max {:>6.0}   first {:>6.0}   memory {:>4} MB   (capture {capture:.0} ms)",
        name.trim_matches('\\'), pic.file_name().unwrap().to_string_lossy(), times[times.len() / 2], times[0], times[times.len() - 1], first, mem >> 20);
    let _ = pic.as_os_str().encode_wide();
} }
