//! The JPEG preview a camera put inside a picture file: shown while the whole picture is being decoded.
//! The parser is taken from rustyfiles' embedded_thumb.rs (MIT, (c) 2026 Özer Güzel).
use std::{fs::File, io::{Read, Seek, SeekFrom}, path::Path};

/// How much of the file's beginning is read to find the directories.
const HEAD: usize = 256 * 1024;
const MAX_BYTES: usize = 64 << 20;

pub struct Preview {
    pub jpeg: Vec<u8>,
    pub orientation: u8,
    /// The picture's own stored size, when the head says it (a JPEG).
    pub main: Option<(u32, u32)>,
    /// The picture's colour profile, for a preview that does not name its own.
    pub icc: Option<Vec<u8>>,
}

pub fn is_raw(path: &Path) -> bool {
    const RAW: &[&str] = &["arw", "cr2", "cr3", "dng", "nef", "nrw", "orf", "pef", "raf", "rw2", "srw"];
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| RAW.iter().any(|k| e.eq_ignore_ascii_case(k)))
}

/// The smallest preview whose long side is at least `side`; with `side` = u32::MAX the largest there is.
pub fn read(path: &Path, side: u32) -> Option<Preview> {
    let mut file = File::open(path).ok()?;
    let total = file.metadata().ok()?.len();
    let mut head = vec![0u8; HEAD.min(total as usize)];
    file.read_exact(&mut head).ok()?;
    let found = previews(&head)?;
    let mut best: Option<(u32, u64, usize)> = None;
    for (at, len) in found.jpegs {
        if !(1024..=MAX_BYTES).contains(&len) || at.checked_add(len as u64).is_none_or(|end| end > total) {
            continue;
        }
        let mut start = vec![0u8; len.min(64 * 1024)];
        if file.seek(SeekFrom::Start(at)).is_err() || file.read_exact(&mut start).is_err() {
            continue;
        }
        let Some((w, h)) = jpeg_info(&start).size else { continue };
        if found.main.is_some_and(|main| !same_shape(main, (w, h))) {
            continue;
        }
        let s = w.max(h);
        let better = |b: u32| if side == u32::MAX { s > b } else { s < b };
        if (side == u32::MAX || s >= side) && best.is_none_or(|(b, ..)| better(b)) {
            best = Some((s, at, len));
        }
    }
    let (_, at, len) = best?;
    let mut jpeg = vec![0u8; len];
    file.seek(SeekFrom::Start(at)).ok()?;
    file.read_exact(&mut jpeg).ok()?;
    Some(Preview { jpeg, orientation: found.orientation, main: found.main, icc: jpeg_icc(&head) })
}

/// The colour profile in a JPEG's head, whole or not at all.
pub fn jpeg_icc(b: &[u8]) -> Option<Vec<u8>> {
    let (mut icc, mut parts, mut i) = (Vec::new(), 0u8, 2);
    while b.starts_with(&[0xFF, 0xD8]) && i + 4 <= b.len() && b[i] == 0xFF && b[i + 1] != 0xDA {
        let end = i + 2 + u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        if b[i + 1] == 0xE2 && b.get(i + 4..i + 16) == Some(b"ICC_PROFILE\0") {
            let part = b.get(i + 16..end).filter(|p| p.len() > 2)?;
            parts += 1;
            if part[0] != parts { return None }
            icc.extend(&part[2..]);
            if parts == part[1] { return Some(icc) }
        }
        i = end;
    }
    None
}

pub struct JpegInfo { pub size: Option<(u32, u32)>, pub orientation: u8, pub components: u8 }

/// Size, EXIF orientation and number of colour channels from a JPEG's head.
pub fn jpeg_info(b: &[u8]) -> JpegInfo {
    let mut info = JpegInfo { size: None, orientation: 1, components: 0 };
    let mut i = 2;
    while b.starts_with(&[0xFF, 0xD8]) && i + 4 <= b.len() && b[i] == 0xFF {
        let marker = b[i + 1];
        if marker == 0xFF { i += 1; continue } // a fill byte
        if marker == 0xDA { break }
        let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        if is_frame(marker) && i + 10 <= b.len() {
            info.size = Some((u16::from_be_bytes([b[i + 7], b[i + 8]]) as u32, u16::from_be_bytes([b[i + 5], b[i + 6]]) as u32));
            info.components = b[i + 9];
        }
        if marker == 0xE1 && b.get(i + 4..i + 10) == Some(b"Exif\0\0") && let Some(t) = b.get(i + 10..(i + 2 + len).min(b.len())) {
            info.orientation = tiff_orientation(t).unwrap_or(info.orientation);
        }
        i += 2 + len;
    }
    info
}

/// A start-of-frame segment: all of 0xC0..0xCF but the three that are tables.
fn is_frame(marker: u8) -> bool {
    (0xC0..=0xCF).contains(&marker) && ![0xC4, 0xC8, 0xCC].contains(&marker)
}

/// What a file's head names: where its JPEG previews are (offset in the file, length) and the picture's orientation (1 to 8).
struct Previews {
    jpegs: Vec<(u64, usize)>,
    orientation: u8,
    /// A JPEG's own width and height: its previews are checked against them. `None` for a RAW file.
    main: Option<(u32, u32)>,
}

/// Whether a preview has the proportions of the picture it stands for (within 2 %).
///
/// WHY. A JPEG can be edited by a program that writes the new picture and leaves the old preview in place: a cropped or turned
/// photo would then show its old self as the thumbnail. A preview of another shape than the picture is such a leftover (or a
/// thumbnail with bars) and is not used; the shell then decodes the picture itself. It does not catch an edit that keeps the
/// shape (a colour change): programs that keep a Multi-Picture block while rewriting the picture are rare, and the block's
/// offsets would be wrong after it, which fails the read. A RAW file is not edited in place, so it is not checked.
fn same_shape(main: (u32, u32), preview: (u32, u32)) -> bool {
    if main.0 == 0 || main.1 == 0 || preview.0 == 0 || preview.1 == 0 {
        return false;
    }
    let (a, b) = (main.0 as f64 / main.1 as f64, preview.0 as f64 / preview.1 as f64);
    ((a - b).abs() / a) < 0.02
}

/// Reads the directories in a file's head. `None` when it is neither a JPEG with an EXIF or MPF block nor a TIFF-based file.
fn previews(head: &[u8]) -> Option<Previews> {
    if head.starts_with(&[0xFF, 0xD8]) {
        // a JPEG: the EXIF block (APP1 "Exif\0\0", then a TIFF header) and the Multi-Picture block (APP2 "MPF\0"), both before the
        // picture's own data begins
        let mut jpegs = Vec::new();
        let mut orientation = 1;
        let mut main = None;
        let mut i = 2;
        while i + 4 <= head.len() && head[i] == 0xFF {
            let marker = head[i + 1];
            if marker == 0xDA {
                break;
            }
            let len = u16::from_be_bytes([head[i + 2], head[i + 3]]) as usize;
            let end = (i + 2 + len).min(head.len());
            // the picture's own size: a start-of-frame segment (all of 0xC0..0xCF but the three that are tables)
            if (0xC0..=0xCF).contains(&marker) && ![0xC4, 0xC8, 0xCC].contains(&marker) && i + 9 <= head.len() {
                let (h, w) = (u16::from_be_bytes([head[i + 5], head[i + 6]]), u16::from_be_bytes([head[i + 7], head[i + 8]]));
                main = Some((w as u32, h as u32));
            }
            if marker == 0xE1 && head.get(i + 4..i + 10) == Some(b"Exif\0\0") {
                let base = i + 10;
                if let Some(t) = head.get(base..end) {
                    orientation = tiff_orientation(t).unwrap_or(1);
                    jpegs.extend(tiff_jpegs(t).into_iter().map(|(o, l)| ((base + o) as u64, l)));
                }
            }
            if marker == 0xE2 && head.get(i + 4..i + 8) == Some(b"MPF\0") {
                let base = i + 8;
                if let Some(t) = head.get(base..end) {
                    jpegs.extend(mp_entries(t).into_iter().map(|(o, l)| ((base + o) as u64, l)));
                }
            }
            i += 2 + len;
        }
        // (a picture whose size was not found in the head cannot be checked against its previews: left to the shell)
        return (!jpegs.is_empty() && main.is_some()).then_some(Previews { jpegs, orientation, main });
    }
    if head.starts_with(b"II\x2a\0") || head.starts_with(b"MM\0\x2a") {
        let mut jpegs: Vec<(u64, usize)> = tiff_jpegs(head).into_iter().map(|(o, l)| (o as u64, l)).collect();
        jpegs.extend(cr2_preview(head));
        return (!jpegs.is_empty()).then(|| Previews { jpegs, orientation: tiff_orientation(head).unwrap_or(1), main: None });
    }
    if head.get(4..12) == Some(b"ftypcrx ") {
        return cr3_previews(head);
    }
    None
}

/// Canon's box inside a CR3's `moov` that holds the file's TIFF directories (CMT1 is the first, with the orientation).
const CR3_CANON_UUID: [u8; 16] = [0x85, 0xc0, 0xb6, 0x87, 0x82, 0x0f, 0x11, 0xe0, 0x81, 0x11, 0xf4, 0xce, 0x46, 0x2b, 0x6a, 0x48];
/// The box of a CR3 that holds its PRVW preview.
const CR3_PREVIEW_UUID: [u8; 16] = [0xea, 0xf4, 0x2b, 0x5e, 0x1c, 0x98, 0x4b, 0x88, 0xb9, 0xfb, 0xb7, 0xdc, 0x40, 0x6e, 0x4d, 0x16];

// A Canon CR3 is not a TIFF but an ISO media file (the boxes of an MP4), so the TIFF reading above never matched it and every CR3
// was left to the shell. Its 1620 x 1080 JPEG preview is in a `uuid` box of its own between `moov` and the picture data, and the
// orientation is in the first TIFF directory (CMT1) of Canon's `uuid` box inside `moov`. In an EOS R5's files the preview begins
// about 95 KB into the file, inside `HEAD`. The layout is the one https://github.com/lclevy/canon_cr3 describes.
fn cr3_previews(head: &[u8]) -> Option<Previews> {
    let to = |b: &IsoBox| b.end.min(head.len() as u64) as usize;
    let (mut jpegs, mut orientation) = (Vec::new(), 1);
    for top in iso_boxes(head, 0, head.len()) {
        let uuid = head.get(top.body..top.body + 16);
        match &top.kind {
            b"moov" => {
                for canon in iso_boxes(head, top.body, to(&top)) {
                    if &canon.kind == b"uuid"
                        && head.get(canon.body..canon.body + 16) == Some(&CR3_CANON_UUID[..])
                        && let Some(cmt1) = iso_boxes(head, canon.body + 16, to(&canon)).into_iter().find(|b| &b.kind == b"CMT1")
                    {
                        orientation = tiff_orientation(&head[cmt1.body..to(&cmt1)]).unwrap_or(1);
                    }
                }
            }
            // 8 bytes of Canon's own, then the PRVW box: 12 bytes (the width and height among them), the JPEG's length, the JPEG
            b"uuid" if uuid == Some(&CR3_PREVIEW_UUID[..]) => {
                let Some(prvw) = iso_boxes(head, top.body + 24, to(&top)).into_iter().next().filter(|b| &b.kind == b"PRVW") else {
                    continue;
                };
                let Some(len) = head.get(prvw.body + 12..prvw.body + 16) else { continue };
                let (at, len) = (prvw.body + 16, u32::from_be_bytes([len[0], len[1], len[2], len[3]]) as usize);
                // (the JPEG has to begin where it should and end inside its box)
                if head.get(at..).is_some_and(|j| j.starts_with(&[0xFF, 0xD8])) && at as u64 + len as u64 <= prvw.end.min(top.end) {
                    jpegs.push((at as u64, len));
                }
            }
            // (the picture data: nothing that names a preview comes after it)
            b"mdat" => break,
            _ => {}
        }
    }
    (!jpegs.is_empty()).then_some(Previews { jpegs, orientation, main: None })
}

/// One box of an ISO media file: its type, where its contents begin and where it ends as its size says (which may be past what was
/// read of the file).
struct IsoBox {
    kind: [u8; 4],
    body: usize,
    end: u64,
}

/// The boxes of an ISO media file whose headers lie between `from` and `to` in `b`, a bounded number of them. A box whose size
/// cannot be right ends the list.
fn iso_boxes(b: &[u8], from: usize, to: usize) -> Vec<IsoBox> {
    let to = to.min(b.len());
    let mut out = Vec::new();
    let mut at = from;
    while out.len() < 64 && at.checked_add(8).is_some_and(|e| e <= to) {
        let size = u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as u64;
        let kind = [b[at + 4], b[at + 5], b[at + 6], b[at + 7]];
        let (header, size) = match size {
            // (size 0: the box goes on to the end of the file)
            0 => (8, u64::MAX - at as u64),
            1 => match b.get(at + 8..at + 16).filter(|_| at + 16 <= to) {
                Some(l) => (16, u64::from_be_bytes([l[0], l[1], l[2], l[3], l[4], l[5], l[6], l[7]])),
                None => break,
            },
            n => (8, n),
        };
        if size < header {
            break;
        }
        let end = (at as u64).saturating_add(size);
        out.push(IsoBox { kind, body: at + header as usize, end });
        if end >= to as u64 {
            break;
        }
        at = end as usize;
    }
    out
}

// Canon CR2 stores its full JPEG in a single strip in IFD0. Later directories
// can describe the sensor data with the same compression tag (see also #598).
fn cr2_preview(head: &[u8]) -> Option<(u64, usize)> {
    if !head.starts_with(b"II*\0\x10\0\0\0CR\x02\0") {
        return None;
    }
    let tiff = Tiff::new(head)?;
    let entries = tiff.entries(16);
    let scalar = |tag, kind| {
        let (_, at) = entries.iter().find(|(id, _)| *id == tag)?;
        if tiff.u16(at + 2)? != kind || tiff.u32(at + 4)? != 1 {
            return None;
        }
        if kind == 3 { tiff.u16(at + 8).map(u32::from) } else { tiff.u32(at + 8) }
    };
    if scalar(259, 3)? != 6 {
        return None;
    }
    Some((u64::from(scalar(273, 4)?), scalar(279, 4)? as usize))
}

/// Reads numbers of a TIFF block in its own byte order. `None` for a block that does not begin as one.
struct Tiff<'a> {
    bytes: &'a [u8],
    little: bool,
}

impl<'a> Tiff<'a> {
    fn new(bytes: &'a [u8]) -> Option<Self> {
        match bytes.get(0..2)? {
            b"II" => Some(Self { bytes, little: true }),
            b"MM" => Some(Self { bytes, little: false }),
            _ => None,
        }
    }

    fn u16(&self, at: usize) -> Option<u16> {
        let b = self.bytes.get(at..at.checked_add(2)?)?;
        Some(if self.little { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) })
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let b = self.bytes.get(at..at.checked_add(4)?)?;
        Some(if self.little { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) })
    }

    /// The entries of the directory at `ifd`: (tag, where its 12 bytes begin). Empty for a place that holds none.
    fn entries(&self, ifd: usize) -> Vec<(u16, usize)> {
        let Some(n) = self.u16(ifd) else { return Vec::new() };
        (0..n as usize).filter_map(|e| Some((self.u16(ifd + 2 + e * 12)?, ifd + 2 + e * 12))).collect()
    }

    /// The directory after the one at `ifd` (0: none).
    fn next(&self, ifd: usize) -> usize {
        self.u16(ifd).and_then(|n| self.u32(ifd + 2 + n as usize * 12)).unwrap_or(0) as usize
    }
}

/// The orientation (tag 0x0112) the first directory of a TIFF block states, when it is one of the eight.
fn tiff_orientation(t: &[u8]) -> Option<u8> {
    let tiff = Tiff::new(t)?;
    let ifd = tiff.u32(4)? as usize;
    let (_, at) = tiff.entries(ifd).into_iter().find(|(tag, _)| *tag == 0x0112)?;
    tiff.u16(at + 8).map(|v| v as u8).filter(|v| (1..=8).contains(v))
}

/// A DNG can use JPEG compression for both a rendered preview and the raw sensor data.
/// Only accept a reduced YCbCr picture in one strip, with the default (sRGB) or explicit
/// sRGB preview colour space. Leave raw planes, masks and other profiles to the shell.
fn dng_strip(tiff: &Tiff<'_>, entries: &[(u16, usize)]) -> Option<(usize, usize)> {
    let entry = |id: u16| entries.iter().find(|(tag, _)| *tag == id).map(|&(_, at)| at);
    let scalar = |id: u16| {
        let at = entry(id)?;
        if tiff.u32(at + 4)? != 1 {
            return None;
        }
        match tiff.u16(at + 2)? {
            3 => Some(u32::from(tiff.u16(at + 8)?)),
            4 => tiff.u32(at + 8),
            _ => None,
        }
    };
    if scalar(254)? != 1 || scalar(259)? != 7 || scalar(262)? != 6 || scalar(277)? != 3
        || (entry(284).is_some() && scalar(284)? != 1)
        || (entry(278).is_some() && scalar(278)? < scalar(257)?)
        || (entry(50970).is_some() && scalar(50970)? != 2)
        || entry(34675).is_some() || entry(347).is_some()
    {
        return None;
    }
    let bits = entry(258)?;
    if tiff.u16(bits + 2)? != 3 || tiff.u32(bits + 4)? != 3 {
        return None;
    }
    let at = tiff.u32(bits + 8)? as usize;
    if (0..3).any(|i| tiff.u16(at + i * 2) != Some(8)) {
        return None;
    }
    Some((scalar(273)? as usize, scalar(279)? as usize))
}

/// (offset, length) of each JPEG a TIFF block names (tags 0x201 and 0x202 or a DNG strip), offsets from the block's beginning: through the chain
/// of directories and the sub-directories they list (tag 0x14A, where some cameras keep their previews), a bounded number of them.
fn tiff_jpegs(t: &[u8]) -> Vec<(usize, usize)> {
    let Some(tiff) = Tiff::new(t) else { return Vec::new() };
    let mut out = Vec::new();
    let mut todo = vec![tiff.u32(4).unwrap_or(0) as usize];
    let mut seen = 0;
    let mut dng = false;
    while let Some(ifd) = todo.pop() {
        if ifd == 0 || seen >= 16 {
            continue;
        }
        seen += 1;
        let (mut off, mut len) = (None, None);
        let entries = tiff.entries(ifd);
        if seen == 1 {
            // DNGVersion lives in IFD0 even when the preview is in a SubIFD.
            dng = entries.iter().any(|&(tag, at)| tag == 50706 && tiff.u16(at + 2) == Some(1)
                && tiff.u32(at + 4) == Some(4) && t.get(at + 8) == Some(&1));
        }
        for &(tag, at) in &entries {
            match tag {
                0x201 => off = tiff.u32(at + 8),
                0x202 => len = tiff.u32(at + 8),
                0x14A => {
                    // one sub-directory is written in the entry itself, several at the place it points to
                    let count = tiff.u32(at + 4).unwrap_or(0) as usize;
                    if count == 1 {
                        todo.extend(tiff.u32(at + 8).map(|v| v as usize));
                    } else if let Some(list) = tiff.u32(at + 8) {
                        todo.extend((0..count.min(8)).filter_map(|k| tiff.u32(list as usize + k * 4)).map(|v| v as usize));
                    }
                }
                _ => {}
            }
        }
        if let (Some(o), Some(l)) = (off, len) {
            out.push((o as usize, l as usize));
        } else if dng {
            out.extend(dng_strip(&tiff, &entries));
        }
        todo.push(tiff.next(ifd));
    }
    out
}

/// (offset, length) of each preview in a Multi-Picture block's entry list (tag 0xB002), offsets from the block's own TIFF header.
/// The first entry is the picture itself (offset 0).
///
/// Only entries whose type is a large thumbnail (CIPA DC-007: 0x010001, 0x010002) are previews. An Ultra HDR photo has a second
/// entry of an undefined type (0) that is its gain map: a grey picture of the same shape, which was taken as the thumbnail. Other
/// types (a panorama's frames, a 3D picture's other view) are not previews either.
fn mp_entries(t: &[u8]) -> Vec<(usize, usize)> {
    let Some(tiff) = Tiff::new(t) else { return Vec::new() };
    let ifd = tiff.u32(4).unwrap_or(0) as usize;
    let mut out = Vec::new();
    for (tag, at) in tiff.entries(ifd) {
        if tag != 0xB002 {
            continue;
        }
        let (count, list) = (tiff.u32(at + 4).unwrap_or(0) as usize, tiff.u32(at + 8).unwrap_or(0) as usize);
        for k in 0..(count / 16).min(16) {
            let kind = tiff.u32(list + k * 16).unwrap_or(0) & 0x00FF_FFFF;
            let (size, offset) = (tiff.u32(list + k * 16 + 4).unwrap_or(0) as usize, tiff.u32(list + k * 16 + 8).unwrap_or(0) as usize);
            if matches!(kind, 0x01_0001 | 0x01_0002) && offset != 0 && size != 0 {
                out.push((offset, size));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sof(w: u16, h: u16) -> Vec<u8> {
        [&[0xFF, 0xC0, 0, 17, 8][..], &h.to_be_bytes(), &w.to_be_bytes(), &[3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]].concat()
    }

    fn entry(tag: u16, kind: u16, count: u32, value: u32) -> Vec<u8> {
        [&tag.to_le_bytes()[..], &kind.to_le_bytes(), &count.to_le_bytes(), &value.to_le_bytes()].concat()
    }

    /// A camera JPEG: EXIF orientation, a Multi-Picture block naming a second JPEG after the first.
    fn camera(main: (u16, u16), second: (u16, u16), orientation: u32) -> Vec<u8> {
        let mut exif = b"Exif\0\0II\x2a\0\x08\0\0\0\x01\0".to_vec();
        exif.extend(entry(0x112, 3, 1, orientation));
        exif.extend([0; 4]);
        let small = [vec![0xFF, 0xD8], sof(second.0, second.1), vec![0; 2000]].concat();
        let big = [sof(main.0, main.1), vec![0xFF, 0xDA, 0, 2], vec![7; 5000]].concat();
        let list_at = 8 + 2 + 12 + 4;
        let before = 2 + 4 + exif.len(); // where the MPF segment begins
        let mpf_len = 4 + list_at + 32;
        let tiff_at = before + 4 + 4;
        let second_at = before + 4 + mpf_len + big.len();
        let mut mpf = b"MPF\0II\x2a\0\x08\0\0\0\x01\0".to_vec();
        mpf.extend(entry(0xB002, 7, 32, list_at as u32));
        mpf.extend([0; 4]);
        mpf.extend([0; 16]);
        for v in [0x01_0002u32, small.len() as u32, (second_at - tiff_at) as u32, 0] { mpf.extend(v.to_le_bytes()) }
        assert_eq!(mpf.len(), mpf_len);
        let seg = |m: u8, b: &[u8]| [&[0xFF, m][..], &((b.len() + 2) as u16).to_be_bytes(), b].concat();
        [vec![0xFF, 0xD8], seg(0xE1, &exif), seg(0xE2, &mpf), big, small].concat()
    }

    fn with_file<T>(name: &str, bytes: &[u8], f: impl FnOnce(&Path) -> T) -> T {
        let p = std::env::temp_dir().join(format!("rustview-{}-{name}", std::process::id()));
        std::fs::write(&p, bytes).unwrap();
        let r = f(&p);
        std::fs::remove_file(p).unwrap();
        r
    }

    #[test]
    fn a_camera_jpegs_preview_is_found_with_its_orientation() {
        let file = camera((6000, 4000), (1620, 1080), 6);
        let info = jpeg_info(&file);
        assert_eq!((info.size, info.orientation, info.components), (Some((6000, 4000)), 6, 3));
        with_file("mpf.jpg", &file, |p| {
            let f = read(p, 1000).unwrap();
            assert_eq!((f.orientation, f.main, jpeg_info(&f.jpeg).size), (6, Some((6000, 4000)), Some((1620, 1080))));
            assert!(read(p, 1700).is_none(), "too small for what is asked");
            assert!(read(p, u32::MAX).is_some());
        });
    }

    #[test]
    fn a_leftover_preview_of_another_shape_is_not_used() {
        with_file("shape.jpg", &camera((4000, 4000), (1620, 1080), 1), |p| assert!(read(p, 320).is_none()));
    }

    #[test]
    fn cut_or_broken_files_give_nothing_and_do_not_panic() {
        let file = camera((6000, 4000), (1620, 1080), 1);
        with_file("cut.jpg", &file[..file.len() - 100], |p| assert!(read(p, 320).is_none()));
        for n in 0..400 { let _ = (jpeg_info(&file[..n]).size, previews(&file[..n])); }
        for at in 0..200 {
            let mut f = file.clone();
            f[at] ^= 0xFF;
            let _ = (jpeg_info(&f).size, previews(&f));
        }
    }
}
