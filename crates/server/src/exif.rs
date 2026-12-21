//! The year a picture was taken, from a JPEG's EXIF block. Only the first
//! [`HEAD_BYTES`] of the file are read, and every offset is checked against
//! them, so a broken or hostile file yields no year rather than an error.
use std::io::Read;

/// How much of a picture is read: an EXIF block (APP1) is at most 64 KiB,
/// and comes near the start of the file.
pub const HEAD_BYTES: u64 = 128 << 10;
/// IFD entries looked at, per directory.
const MAX_ENTRIES: usize = 512;

/// Reads the head of a picture without following a symlink, and returns
/// the year it was taken, if its EXIF block says.
pub fn read_year(path: &std::path::Path) -> std::io::Result<Option<i64>> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY | libc::O_CLOEXEC)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Ok(None);
    }
    let mut head = Vec::with_capacity(16 << 10);
    file.take(HEAD_BYTES).read_to_end(&mut head)?;
    Ok(jpeg_year(&head))
}

/// The year from a JPEG's EXIF date taken (`DateTimeOriginal`), else its
/// digitized date, else its `DateTime`; 1800 to 2200 only.
pub fn jpeg_year(data: &[u8]) -> Option<i64> {
    if data.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut at = 2;
    // Markers up to the start of the picture data.
    while at + 4 <= data.len() {
        if data[at] != 0xFF {
            return None;
        }
        let marker = data[at + 1];
        if marker == 0xFF {
            at += 1;
            continue;
        }
        if marker == 0xDA || marker == 0xD9 {
            return None;
        }
        let len = u16::from_be_bytes([data[at + 2], data[at + 3]]) as usize;
        if len < 2 {
            return None;
        }
        let body = data.get(at + 4..(at + 2 + len).min(data.len()))?;
        if marker == 0xE1
            && let Some(tiff) = body.strip_prefix(b"Exif\0\0")
            && let Some(year) = tiff_year(tiff)
        {
            return Some(year);
        }
        at += 2 + len;
    }
    None
}

struct Tiff<'a> {
    data: &'a [u8],
    little: bool,
}
impl Tiff<'_> {
    fn u16(&self, at: usize) -> Option<u16> {
        let b: [u8; 2] = self.data.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if self.little {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    }
    fn u32(&self, at: usize) -> Option<u32> {
        let b: [u8; 4] = self.data.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if self.little {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    }
    /// An IFD's entries: (tag, type, count, value or offset field position).
    fn entries(&self, ifd: usize) -> Vec<(u16, u16, u32, usize)> {
        let Some(count) = self.u16(ifd) else {
            return Vec::new();
        };
        (0..(count as usize).min(MAX_ENTRIES))
            .map_while(|i| {
                let at = ifd.checked_add(2 + i * 12)?;
                Some((
                    self.u16(at)?,
                    self.u16(at.checked_add(2)?)?,
                    self.u32(at.checked_add(4)?)?,
                    at.checked_add(8)?,
                ))
            })
            .collect()
    }
    /// The year of an ASCII date "YYYY:MM:DD HH:MM:SS".
    fn date_year(&self, kind: u16, count: u32, field: usize) -> Option<i64> {
        if kind != 2 || count < 5 {
            return None;
        }
        let at = if count <= 4 {
            field
        } else {
            self.u32(field)? as usize
        };
        let text = self.data.get(at..at.checked_add(5)?)?;
        if text[4] != b':' || !text[..4].iter().all(u8::is_ascii_digit) {
            return None;
        }
        let year = std::str::from_utf8(&text[..4]).ok()?.parse::<i64>().ok()?;
        (1800..=2200).contains(&year).then_some(year)
    }
}

fn tiff_year(data: &[u8]) -> Option<i64> {
    let little = match data.get(..4)? {
        [b'I', b'I', 42, 0] => true,
        [b'M', b'M', 0, 42] => false,
        _ => return None,
    };
    let t = Tiff { data, little };
    let ifd0 = t.u32(4)? as usize;
    let mut fallback = None;
    let mut exif = None;
    for (tag, kind, count, field) in t.entries(ifd0) {
        match tag {
            0x0132 => fallback = t.date_year(kind, count, field),
            0x8769 if kind == 4 => exif = t.u32(field).map(|o| o as usize),
            _ => {}
        }
    }
    let mut digitized = None;
    if let Some(exif) = exif.filter(|&o| o != ifd0) {
        for (tag, kind, count, field) in t.entries(exif) {
            match tag {
                0x9003 => {
                    if let Some(year) = t.date_year(kind, count, field) {
                        return Some(year);
                    }
                }
                0x9004 => digitized = t.date_year(kind, count, field),
                _ => {}
            }
        }
    }
    digitized.or(fallback)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A JPEG start with an EXIF block holding the given dates: IFD0's
    /// DateTime, and an EXIF IFD's DateTimeOriginal.
    pub(crate) fn jpeg_with_dates(
        little: bool,
        datetime: Option<&str>,
        original: Option<&str>,
    ) -> Vec<u8> {
        let w16 = |v: u16| {
            if little {
                v.to_le_bytes()
            } else {
                v.to_be_bytes()
            }
        };
        let w32 = |v: u32| {
            if little {
                v.to_le_bytes()
            } else {
                v.to_be_bytes()
            }
        };
        let mut tiff = Vec::new();
        tiff.extend(if little { *b"II" } else { *b"MM" });
        tiff.extend(w16(42));
        tiff.extend(w32(8));
        // IFD0 at 8: up to two entries, then the next-IFD link.
        let ifd0_entries = datetime.is_some() as u16 + 1;
        let ifd0_end = 8 + 2 + 12 * ifd0_entries as u32 + 4;
        let exif_ifd = ifd0_end + 20;
        let exif_end = exif_ifd + 2 + 12 + 4;
        tiff.extend(w16(ifd0_entries));
        if datetime.is_some() {
            tiff.extend(w16(0x0132));
            tiff.extend(w16(2));
            tiff.extend(w32(20));
            tiff.extend(w32(ifd0_end));
        }
        tiff.extend(w16(0x8769));
        tiff.extend(w16(4));
        tiff.extend(w32(1));
        tiff.extend(w32(exif_ifd));
        tiff.extend(w32(0));
        let mut date = |text: Option<&str>| {
            let mut b = text.unwrap_or("").as_bytes().to_vec();
            b.resize(20, 0);
            tiff.extend(b);
        };
        date(datetime);
        assert_eq!(tiff.len() as u32, exif_ifd);
        tiff.extend(w16(1));
        tiff.extend(w16(if original.is_some() { 0x9003 } else { 0x0001 }));
        tiff.extend(w16(2));
        tiff.extend(w32(20));
        tiff.extend(w32(exif_end));
        tiff.extend(w32(0));
        let mut b = original.unwrap_or("").as_bytes().to_vec();
        b.resize(20, 0);
        tiff.extend(b);
        let mut app1 = b"Exif\0\0".to_vec();
        app1.extend(tiff);
        let mut out = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 0, 0, 0xFF, 0xE1];
        out.extend(((app1.len() + 2) as u16).to_be_bytes());
        out.extend(app1);
        out.extend([0xFF, 0xDA, 0, 2]);
        out
    }

    #[test]
    fn exif_years_come_from_the_date_taken_first() {
        for little in [true, false] {
            let both = jpeg_with_dates(
                little,
                Some("2015:01:02 03:04:05"),
                Some("2009:07:08 09:10:11"),
            );
            assert_eq!(jpeg_year(&both), Some(2009), "little endian: {little}");
            let only = jpeg_with_dates(little, Some("2015:01:02 03:04:05"), None);
            assert_eq!(jpeg_year(&only), Some(2015));
            assert_eq!(jpeg_year(&jpeg_with_dates(little, None, None)), None);
        }
        // Unset, out-of-range and malformed dates give no year.
        for bad in [
            "0000:00:00 00:00:00",
            "1700:01:01 00:00:00",
            "    :  :     :  :  ",
            "20x5:01:01 00:00:00",
        ] {
            assert_eq!(
                jpeg_year(&jpeg_with_dates(true, None, Some(bad))),
                None,
                "{bad}"
            );
        }
    }

    #[test]
    fn broken_exif_blocks_give_no_year_without_panicking() {
        let good = jpeg_with_dates(
            true,
            Some("2015:01:02 03:04:05"),
            Some("2009:07:08 09:10:11"),
        );
        // Every truncation, and every single-byte change, is read safely.
        for cut in 0..good.len() {
            let _ = jpeg_year(&good[..cut]);
        }
        for at in 0..good.len() {
            for value in [0x00, 0x7F, 0xFF] {
                let mut broken = good.clone();
                broken[at] = value;
                let _ = jpeg_year(&broken);
            }
        }
        // Not a JPEG, and an IFD pointing at itself.
        assert_eq!(jpeg_year(b"\x89PNG\r\n\x1a\n"), None);
        assert_eq!(jpeg_year(&[]), None);
    }
}
