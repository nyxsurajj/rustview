//! Videos, played by Windows' own media engine: it decodes on the graphics card, keeps sound and picture together and gives each frame
//! as a texture, which is drawn like any other picture.
use crate::{gpu::{self, Picture}, trace, wide};
use std::{path::Path, sync::{Arc, Once}, time::{Duration, Instant}};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Direct3D11::ID3D11Texture2D, Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM},
        Media::MediaFoundation::*, System::{Com::*, Threading::SetEvent},
        UI::WindowsAndMessaging::{PostMessageW, WM_APP},
    },
    core::*,
};

pub const WM_VIDEO: u32 = WM_APP + 6; // wparam = the player's number, lparam = the event

/// Not .ts: on most computers that is a program's source and no recording.
pub const EXTS: &[&str] = &["mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "asf", "mpg", "mpeg", "m2ts", "mts", "3gp", "3g2"];

pub fn is_video(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTS.iter().any(|k| e.eq_ignore_ascii_case(k)))
}

#[implement(IMFMediaEngineNotify)]
struct Tell { hwnd: isize, number: u32 }

impl IMFMediaEngineNotify_Impl for Tell_Impl {
    fn EventNotify(&self, event: u32, param: usize, _: u32) -> Result<()> {
        unsafe {
            if event == MF_MEDIA_ENGINE_EVENT_NOTIFYSTABLESTATE.0 as u32 { return SetEvent(HANDLE(param as _)) }
            PostMessageW(Some(HWND(self.hwnd as _)), WM_VIDEO, WPARAM(self.number as usize), LPARAM(event as isize))
        }
    }
}

pub struct Player {
    engine: IMFMediaEngineEx,
    pub number: u32,
    frame: Option<(ID3D11Texture2D, Arc<Picture>)>,
    /// A frame is looked for until then also while the video stands still: after a jump it comes a moment later.
    until: Option<Instant>,
}
// SAFETY: the objects of Media Foundation may be used from any thread.
unsafe impl Send for Player {}

impl Player {
    /// Begins to play; everything further comes as WM_VIDEO. Takes a while: not for the window's thread.
    pub fn open(hwnd: isize, number: u32, path: &Path, volume: f64, muted: bool, looped: bool) -> Result<Player> {
        static START: Once = Once::new();
        trace::event("video opens");
        unsafe {
            START.call_once(|| { let _ = MFStartup(MF_VERSION, MFSTARTUP_FULL); });
            let none = || Error::from(E_FAIL);
            let (mut token, mut manager, mut a) = (0, None, None);
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager = manager.ok_or_else(none)?;
            manager.ResetDevice(&gpu::device()?, token)?;
            trace::event("video: device");
            MFCreateAttributes(&mut a, 3)?;
            let a = a.ok_or_else(none)?;
            let tell: IMFMediaEngineNotify = Tell { hwnd, number }.into();
            a.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &tell)?;
            a.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &manager)?;
            a.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
            let f: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
            let engine: IMFMediaEngineEx = f.CreateInstance(0, &a)?.cast()?;
            trace::event("video: engine");
            let p = Player { engine, number, frame: None, until: None }; // from here on it is shut down when something fails
            p.engine.SetVolume(volume)?;
            p.engine.SetMuted(muted)?;
            p.engine.SetLoop(looped)?;
            p.engine.SetAutoPlay(true)?;
            // opened as a file: in an address "#" and "%" would mean something
            let file = MFCreateFile(MF_ACCESSMODE_READ, MF_OPENMODE_FAIL_IF_NOT_EXIST, MF_FILEFLAGS_NONE, PCWSTR(wide(path).as_ptr()))?;
            trace::event("video: file");
            p.engine.SetSourceFromByteStream(&file, &BSTR::from(path.to_string_lossy().as_ref()))?;
            trace::event("video opened");
            Ok(p)
        }
    }

    /// Takes the next frame if its time has come. The picture is another one only when the size has changed.
    pub fn frame(&mut self) -> Option<Arc<Picture>> {
        unsafe {
            let mut at = 0;
            let e: &IMFMediaEngine = &self.engine;
            // S_FALSE: the frame on screen is still the right one
            if (Interface::vtable(e).OnVideoStreamTick)(Interface::as_raw(e), &mut at) != S_OK { return None }
            let (mut w, mut h, mut x, mut y) = (0, 0, 0, 0);
            e.GetNativeVideoSize(Some(&mut w), Some(&mut h)).ok()?;
            if w == 0 || h == 0 { return None }
            // pixels are not square in every video
            let full = if e.GetVideoAspectRatio(Some(&mut x), Some(&mut y)).is_ok() && x > 0 && y > 0 { (((h as u64 * x as u64 + y as u64 / 2) / y as u64) as u32, h) } else { (w, h) };
            if !self.frame.as_ref().is_some_and(|f| (f.1.w, f.1.h, f.1.full) == (w, h, full)) {
                self.frame = Some(Picture::moving(w, h, full).ok()?);
            }
            let (tex, pic) = self.frame.as_ref()?;
            e.TransferVideoFrame(tex, None, &RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 }, None).ok()?;
            Some(pic.clone())
        }
    }

    /// Frames follow each other: the window goes on drawing.
    pub fn moving(&self) -> bool { !self.paused() || self.until.is_some_and(|t| Instant::now() < t) }
    pub fn paused(&self) -> bool { unsafe { self.engine.IsPaused().as_bool() || self.ended() } }
    pub fn ended(&self) -> bool { unsafe { self.engine.IsEnded().as_bool() } }
    pub fn time(&self) -> f64 { unsafe { self.engine.GetCurrentTime() } }
    pub fn length(&self) -> f64 { Some(unsafe { self.engine.GetDuration() }).filter(|t| t.is_finite()).unwrap_or(0.0) }
    pub fn has_sound(&self) -> bool { unsafe { self.engine.HasAudio().as_bool() } }

    pub fn play_or_pause(&mut self) {
        unsafe {
            trace::event(&format!("video: play or pause, paused {} ended {} at {:.2}", self.engine.IsPaused().as_bool(), self.ended(), self.time()));
            if self.ended() {
                // at its end it does not count as paused, and playing something that is not paused does nothing
                let _ = (self.engine.Pause(), self.engine.SetCurrentTime(0.0), self.engine.Play());
            } else {
                let _ = if self.engine.IsPaused().as_bool() { self.engine.Play() } else { self.engine.Pause() };
            }
        }
    }
    /// `rough`: to the nearest frame that is quickly there, while the slider is being pulled.
    pub fn seek(&mut self, t: f64, rough: bool) {
        let t = t.clamp(0.0, self.length());
        let _ = unsafe { self.engine.SetCurrentTimeEx(t, if rough { MF_MEDIA_ENGINE_SEEK_MODE_APPROXIMATE } else { MF_MEDIA_ENGINE_SEEK_MODE_NORMAL }) };
        self.look();
    }
    pub fn step(&mut self, forward: bool) {
        unsafe {
            if !self.engine.IsPaused().as_bool() { let _ = self.engine.Pause(); }
            let _ = self.engine.FrameStep(forward);
        }
        self.look();
    }
    fn look(&mut self) { self.until = Some(Instant::now() + Duration::from_millis(700)) }
    pub fn sound(&self, volume: f64, muted: bool) { unsafe { let _ = (self.engine.SetVolume(volume), self.engine.SetMuted(muted)); } }
    pub fn again(&self, looped: bool) { unsafe { let _ = self.engine.SetLoop(looped); } }

    fn code(&self) -> i32 { unsafe { self.engine.GetError().map_or(0, |e| e.GetErrorCode() as i32) } }
    pub fn failed(&self) -> bool { self.code() != 0 }
    /// Why it does not play.
    pub fn error(&self) -> String {
        let code = self.code();
        if code == MF_MEDIA_ENGINE_ERR_SRC_NOT_SUPPORTED.0 { "Windows has no codec for it. HEVC, AV1 and some others are in the Microsoft Store.".into() }
        else if code == MF_MEDIA_ENGINE_ERR_ENCRYPTED.0 { "It is protected against copying.".into() }
        else { "The file is damaged.".into() }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        trace::event("video closes");
        let _ = unsafe { self.engine.Shutdown() };
        trace::event("video closed");
    }
}

/// "1:05", "2:03:04"
pub fn clock(t: f64) -> String {
    let t = t.max(0.0) as u64;
    if t >= 3600 { format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60) } else { format!("{}:{:02}", t / 60, t % 60) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_written_as_on_a_clock() {
        assert_eq!([0.0, 9.99, 65.0, 3599.0, 7384.0, -1.0].map(clock), ["0:00", "0:09", "1:05", "59:59", "2:03:04", "0:00"]);
    }

    #[test]
    fn videos_are_told_by_their_names() {
        assert!(is_video(Path::new("a.MP4")) && is_video(Path::new("b.mkv")) && !is_video(Path::new("main.ts")) && !is_video(Path::new("mp4")));
    }
}
