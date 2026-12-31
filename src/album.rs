//! The pictures of a folder, in the order Explorer shows names.
use std::{cmp::Ordering, ffi::OsStr, path::{Path, PathBuf}};

pub const EXTS: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "gif", "bmp", "dib", "tif", "tiff", "ico", "webp", "heic", "heif", "avif", "jxl", "jxr", "wdp", "dds",
    "arw", "cr2", "cr3", "dng", "nef", "nrw", "orf", "pef", "raf", "rw2", "srw",
];

pub fn is_picture(p: &Path) -> bool {
    p.extension().and_then(OsStr::to_str).is_some_and(|e| EXTS.iter().any(|k| e.eq_ignore_ascii_case(k)))
}

pub fn pictures(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<(String, PathBuf)> = std::fs::read_dir(dir).into_iter().flatten().flatten()
        .filter(|e| e.file_type().is_ok_and(|t| !t.is_dir()))
        .map(|e| (e.file_name().to_string_lossy().to_lowercase(), e.path()))
        .filter(|(_, p)| is_picture(p) || crate::video::is_video(p))
        .collect();
    found.sort_by(|a, b| natural(&a.0, &b.0).then_with(|| a.1.cmp(&b.1)));
    found.into_iter().map(|(_, p)| p).collect()
}

pub fn index_of(files: &[PathBuf], path: &Path) -> Option<usize> {
    files.iter().position(|p| p == path).or_else(|| files.iter().position(|p| p.as_os_str().eq_ignore_ascii_case(path)))
}

/// Numbers inside names compare by value: 2 before 10.
fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a, b);
    loop {
        let (Some(x), Some(y)) = (a.chars().next(), b.chars().next()) else { return a.len().cmp(&b.len()) };
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let run = |s: &str| s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
            let ((na, ra), (nb, rb)) = (a.split_at(run(a)), b.split_at(run(b)));
            let (va, vb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
            // the same number written with more zeros comes first, as in Explorer
            let o = va.len().cmp(&vb.len()).then_with(|| va.cmp(vb)).then_with(|| nb.len().cmp(&na.len()));
            if o != Ordering::Equal {
                return o;
            }
            (a, b) = (ra, rb);
        } else if x != y {
            // punctuation before letters and digits
            return x.is_alphanumeric().cmp(&y.is_alphanumeric()).then(x.cmp(&y));
        } else {
            (a, b) = (&a[x.len_utf8()..], &b[y.len_utf8()..]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_sort_by_value() {
        let mut v = ["img10.jpg", "img2.jpg", "img02.jpg", "a.jpg", "img1.jpg", "img99999999999999999999999.jpg"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["a.jpg", "img1.jpg", "img02.jpg", "img2.jpg", "img10.jpg", "img99999999999999999999999.jpg"]);
    }

    #[test]
    fn a_folder_of_1500_lists_only_pictures_in_order() {
        let dir = std::env::temp_dir().join(format!("rustview-album-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("folder.jpg")).unwrap();
        for i in 0..1500 { std::fs::write(dir.join(format!("p{i}.JPG")), []).unwrap(); }
        std::fs::write(dir.join("notes.txt"), []).unwrap();
        let files = pictures(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(files.len(), 1500);
        assert_eq!((index_of(&files, &dir.join("p2.JPG")), index_of(&files, &dir.join("P1499.jpg"))), (Some(2), Some(1499)));
        assert!(pictures(Path::new("Z:\\no such folder")).is_empty());
    }
}
