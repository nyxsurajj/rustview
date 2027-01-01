//! How loud it is what one program gives to the loudspeakers, after its own volume: listen <its process> <seconds>. Prints the loudest point of each
//! quarter of a second, 0 to 1. Nothing of any other program is heard. Needs Windows 11, or 10 from build 20348 on.
use std::time::{Duration, Instant};
use windows::{Win32::{Foundation::*, Media::Audio::*, System::{Com::{StructuredStorage::*, *}, Threading::*, Variant::VT_BLOB}}, core::*};

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Done(HANDLE);
impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> { unsafe { SetEvent(self.0) } }
}

fn main() -> Result<()> { unsafe {
    let a: Vec<String> = std::env::args().collect();
    let (process, seconds) = (a[1].parse().unwrap(), a[2].parse::<f64>().unwrap());
    CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    let only = AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: process, ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE };
    let mut p = AUDIOCLIENT_ACTIVATION_PARAMS { ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 { ProcessLoopbackParams: only } };
    let mut v = std::mem::ManuallyDrop::new(PROPVARIANT::default()); // it only points to what is here
    let inner = &mut *v.Anonymous.Anonymous;
    inner.vt = VT_BLOB;
    inner.Anonymous.blob = BLOB { cbSize: size_of_val(&p) as u32, pBlobData: (&raw mut p).cast() };
    let ready = CreateEventW(None, false, false, None)?;
    let done: IActivateAudioInterfaceCompletionHandler = Done(ready).into();
    let o = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*v), &done)?;
    WaitForSingleObject(ready, 5000);
    let (mut r, mut made) = (HRESULT(0), None);
    o.GetActivateResult(&mut r, &mut made)?;
    r.ok()?;
    let c: IAudioClient = made.ok_or(Error::from(E_FAIL))?.cast()?;
    let f = WAVEFORMATEX { wFormatTag: 1, nChannels: 2, nSamplesPerSec: 48000, nAvgBytesPerSec: 192_000, nBlockAlign: 4, wBitsPerSample: 16, cbSize: 0 };
    c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, &f, None)?;
    let heard: IAudioCaptureClient = c.GetService()?;
    c.Start()?;
    let (begun, mut most, mut next) = (Instant::now(), 0, 0.25);
    while begun.elapsed().as_secs_f64() < seconds {
        while heard.GetNextPacketSize()? > 0 {
            let (mut data, mut n, mut flags) = (std::ptr::null_mut(), 0, 0);
            heard.GetBuffer(&mut data, &mut n, &mut flags, None, None)?;
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 { most = std::slice::from_raw_parts(data as *const i16, n as usize * 2).iter().fold(most, |m, s| (*s as i32).abs().max(m)) }
            heard.ReleaseBuffer(n)?;
        }
        if begun.elapsed().as_secs_f64() >= next { println!("{:.5}", most as f64 / 32768.0); (most, next) = (0, next + 0.25) }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
} }
