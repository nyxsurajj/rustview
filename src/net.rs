//! Fetching a file, with what Windows has for it. Used only for the AI model, after asking, and for updates.
use crate::{APP_NAME, wide};
use std::{ffi::c_void, io::Write, path::Path};
use windows::{Win32::{Networking::WinHttp::*, Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash}}, core::*};

/// Told the percentage; false: nobody waits any more.
pub type Said<'a> = &'a (dyn Fn(u32) -> bool + Sync);

struct Handle(*mut c_void);
impl Drop for Handle { fn drop(&mut self) { let _ = unsafe { WinHttpCloseHandle(self.0) }; } }
impl Handle {
    fn new(h: *mut c_void) -> Result<Handle> { if h.is_null() { Err(Error::from_thread()) } else { Ok(Handle(h)) } }
}

/// SHA-256, as it is usually written.
pub fn hash(b: &[u8]) -> String {
    let mut h = [0u8; 32];
    let _ = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, b, &mut h) };
    h.iter().map(|b| format!("{b:02x}")).collect()
}

/// Writes what is at `url` to `to`: no more than `most` bytes. An empty error: given up because nobody waits.
pub fn fetch(url: &str, to: &mut dyn Write, most: u64, said: Said) -> std::result::Result<(), String> {
    let (secure, rest) = match url.split_once("://") { Some(("https", r)) => (true, r), Some(("http", r)) => (false, r), _ => return Err("That is no address.".into()) };
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (name, port) = match host.split_once(':') { Some((n, p)) => (n, p.parse().map_err(|_| "That is no address.")?), None => (host, if secure { 443 } else { 80 }) };
    let mut run = || -> Result<Option<u32>> {
        unsafe {
            let s = Handle::new(WinHttpOpen(PCWSTR(wide(APP_NAME).as_ptr()), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
            let c = Handle::new(WinHttpConnect(s.0, PCWSTR(wide(name).as_ptr()), port, 0))?;
            let flags = if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
            let r = Handle::new(WinHttpOpenRequest(c.0, w!("GET"), PCWSTR(wide(format!("/{path}")).as_ptr()), None, None, std::ptr::null(), flags))?;
            WinHttpSendRequest(r.0, None, None, 0, 0, 0)?;
            WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
            let (mut status, mut n) = (0u32, 4u32);
            WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some((&raw mut status).cast()), &mut n, std::ptr::null_mut())?;
            if status != 200 { return Ok(Some(status)) }
            let (mut b, mut done) = (vec![0u8; 1 << 18], 0u64);
            loop {
                let mut n = 0;
                WinHttpReadData(r.0, b.as_mut_ptr().cast(), b.len() as u32, &mut n)?;
                if n == 0 { return Ok(None) }
                done += n as u64;
                if done > most { return Ok(Some(1)) }
                to.write_all(&b[..n as usize])?;
                if !said((done * 100 / most.max(1)) as u32) { return Ok(Some(0)) }
            }
        }
    };
    match run() {
        Ok(None) => Ok(()),
        Ok(Some(0)) => Err(String::new()),
        Ok(Some(1)) => Err(format!("{name} sent more than was expected.")),
        Ok(Some(n)) => Err(format!("{name} answered with {n}.")),
        Err(e) => Err(format!("{name} cannot be reached: {}", e.message())),
    }
}

/// Fetches a file whose size and hash are known. It is there, whole and right, or not at all.
pub fn fetch_file(url: &str, to: &Path, size: u64, sha256: &str, said: Said) -> std::result::Result<(), String> {
    let part = to.with_extension("part");
    let e = |e: std::io::Error| e.to_string();
    if let Some(d) = to.parent() { std::fs::create_dir_all(d).map_err(e)? }
    let r = std::fs::File::create(&part).map_err(e).and_then(|mut f| fetch(url, &mut f, size, said)).and_then(|()| {
        if !hash(&std::fs::read(&part).map_err(e)?).eq_ignore_ascii_case(sha256) { return Err("What was downloaded is not the expected file.".into()) }
        std::fs::rename(&part, to).map_err(e)
    });
    if r.is_err() { let _ = std::fs::remove_file(&part); }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    /// Answers one request.
    fn serve(answer: &'static [u8]) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}/a%20b?c", l.local_addr().unwrap());
        std::thread::spawn(move || { let (mut s, _) = l.accept().unwrap(); let _ = s.read(&mut [0; 2048]); let _ = s.write_all(answer); });
        at
    }

    #[test]
    fn hashes_are_those_of_sha_256() {
        assert_eq!(hash(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn a_file_is_kept_only_when_it_is_the_right_one() {
        let to = std::env::temp_dir().join(format!("rustview-net-{}.bin", std::process::id()));
        const OK: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nabc";
        let sum = hash(b"abc");
        fetch_file(&serve(OK), &to, 3, &sum.to_uppercase(), &|_| true).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"abc");
        std::fs::remove_file(&to).unwrap();
        for (answer, size, sum) in [(OK, 3, "00"), (OK, 2, sum.as_str()), (&b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"[..], 3, &sum)] {
            assert!(fetch_file(&serve(answer), &to, size, sum, &|_| true).is_err());
            assert!(!to.exists() && !to.with_extension("part").exists());
        }
        assert_eq!(fetch_file(&serve(OK), &to, 3, &sum, &|_| false), Err(String::new()));
        assert!(fetch("ftp://a", &mut Vec::new(), 1, &|_| true).is_err());
    }
}
