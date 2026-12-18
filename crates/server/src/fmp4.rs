use crate::error::Result;
use std::{ops::Range, path::Path};
use tokio::{fs, io::AsyncReadExt};

type BoxRange = ([u8; 4], Range<usize>);

fn boxes(data: &[u8], mut body: Range<usize>) -> Option<Vec<BoxRange>> {
    let mut result = Vec::new();
    while body.start < body.end {
        let start = body.start;
        let header = data.get(start..body.end)?.get(..8)?;
        let size = u32::from_be_bytes(header[..4].try_into().ok()?) as usize;
        let end = start.checked_add(size)?;
        if size < 8 || end > body.end {
            return None;
        }
        result.push((header[4..].try_into().ok()?, start + 8..end));
        body.start = end;
    }
    Some(result)
}

fn leading_edit(data: &[u8], track: Range<usize>) -> Option<Option<Range<usize>>> {
    for (tag, edits) in boxes(data, track)? {
        if &tag != b"edts" {
            continue;
        }
        for (tag, edit) in boxes(data, edits)? {
            if &tag != b"elst" {
                continue;
            }
            let header = data.get(edit.clone())?.get(..8)?;
            let width = match header[0] {
                0 => 4,
                1 => 8,
                _ => return None,
            };
            let records = data.get(edit.start + 8..edit.end)?;
            let record_size = 2 * width + 4;
            let entries = u32::from_be_bytes(header[4..].try_into().ok()?) as usize;
            if header[1..4] != [0; 3]
                || !(1..=2).contains(&entries)
                || records.len() != entries * record_size
                || records
                    .chunks_exact(record_size)
                    .any(|r| r[2 * width..] != [0, 1, 0, 0])
            {
                return None;
            }
            // A nonnegative media_time identifies the content edit.
            if records[(entries - 1) * record_size + width] & 0x80 != 0 {
                return None;
            }
            if entries == 1 {
                return Some(None);
            }
            // An empty edit is indicated by signed media_time == -1.
            if records[width..2 * width].iter().all(|&byte| byte == 0xff) {
                return Some(Some(edit.start + 8..edit.start + 8 + width));
            }
            return None;
        }
    }
    Some(None)
}

fn normalize(data: &mut [u8]) -> Option<bool> {
    let movie = boxes(data, 0..data.len())?
        .into_iter()
        .find(|(tag, _)| tag == b"moov")?
        .1;
    let mut offsets = Vec::new();
    for (tag, track) in boxes(data, movie)? {
        if &tag != b"trak" {
            continue;
        }
        let Some(field) = leading_edit(data, track)? else {
            // One track already starts at zero. Preserve relative offsets.
            return Some(false);
        };
        let mut value = [0; 8];
        value[8 - field.len()..].copy_from_slice(&data[field.clone()]);
        offsets.push((field, u64::from_be_bytes(value)));
    }
    let common = offsets.iter().map(|(_, duration)| *duration).min()?;
    if common == 0 {
        return Some(false);
    }
    for (field, duration) in offsets {
        let width = field.len();
        data[field].copy_from_slice(&(duration - common).to_be_bytes()[8 - width..]);
    }
    Some(true)
}

/// FFmpeg uses an empty edit to place each copied track on the original
/// source timeline. Subtract the shared delay so MSE can play the new session
/// from zero. Leave differences between track start times intact.
///
/// An oversized or unrecognized initialization section is served unchanged,
/// as before normalization existed: playback may then stall after a seek in
/// some browsers, but it is not refused outright. Read and write failures
/// are errors.
pub(crate) async fn normalize_remux_init(dir: &Path) -> Result<()> {
    const LIMIT: u64 = 256 << 10;
    let path = dir.join("v0-init.mp4");
    let mut bytes = Vec::new();
    fs::File::open(&path)
        .await?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .await?;
    if bytes.len() as u64 > LIMIT {
        tracing::warn!(
            limit = LIMIT,
            "fMP4 initialization exceeds limit; serving it unnormalized"
        );
        return Ok(());
    }
    match normalize(&mut bytes) {
        Some(true) => {}
        Some(false) => return Ok(()),
        None => {
            tracing::warn!("unrecognized fMP4 edit list; serving it unnormalized");
            return Ok(());
        }
    }
    let temporary = dir.join("v0-init-normalized.tmp");
    fs::write(&temporary, bytes).await?;
    fs::rename(&temporary, &path).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn atom(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut result = ((8 + data.len()) as u32).to_be_bytes().to_vec();
        result.extend(tag);
        result.extend(data);
        result
    }

    fn track(version: u8, delay: u64) -> Vec<u8> {
        let width = if version == 0 { 4 } else { 8 };
        let mut edit = vec![version, 0, 0, 0, 0, 0, 0, 2];
        edit.extend(&delay.to_be_bytes()[8 - width..]);
        edit.extend(vec![0xff; width]);
        edit.extend([0, 1, 0, 0]);
        edit.extend(vec![0; 2 * width]);
        edit.extend([0, 1, 0, 0]);
        atom(b"trak", &atom(b"edts", &atom(b"elst", &edit)))
    }

    #[test]
    fn removes_only_common_delay_in_both_edit_versions() {
        let mut init = atom(b"moov", &[track(0, 4024), track(1, 4000)].concat());
        assert_eq!(normalize(&mut init), Some(true));
        assert_eq!(init, atom(b"moov", &[track(0, 24), track(1, 0)].concat()));
        assert_eq!(normalize(&mut init), Some(false));
    }

    #[test]
    fn malformed_edit_is_rejected_without_mutation() {
        let original = atom(b"moov", &[track(0, 4024), track(1, 4000)].concat());
        let mut invalid_rate = original.clone();
        *invalid_rate.last_mut().unwrap() = 1;
        let before = invalid_rate.clone();
        assert_eq!(normalize(&mut invalid_rate), None);
        assert_eq!(invalid_rate, before);
        let full = track(0, 4000);
        let truncated_edit = &full[24..full.len() - 12];
        let incomplete = atom(b"trak", &atom(b"edts", &atom(b"elst", truncated_edit)));
        let mut truncated = atom(b"moov", &[track(0, 4024), incomplete].concat());
        let before = truncated.clone();
        assert_eq!(normalize(&mut truncated), None);
        assert_eq!(truncated, before);
    }

    fn content_only(media_time: u32) -> Vec<u8> {
        let mut edit = vec![0, 0, 0, 0, 0, 0, 0, 1];
        edit.extend(0u32.to_be_bytes());
        edit.extend(media_time.to_be_bytes());
        edit.extend([0, 1, 0, 0]);
        atom(b"trak", &atom(b"edts", &atom(b"elst", &edit)))
    }

    #[test]
    fn track_already_at_zero_keeps_every_offset() {
        // A track with no edit list or only a content edit starts at zero;
        // shifting the others would change the relative A/V offset.
        for zero in [atom(b"trak", &atom(b"tkhd", &[0; 4])), content_only(1024)] {
            let mut init = atom(b"moov", &[track(0, 4000), zero].concat());
            let before = init.clone();
            assert_eq!(normalize(&mut init), Some(false));
            assert_eq!(init, before);
        }
        let mut same = atom(b"moov", &[track(0, 0), track(1, 0)].concat());
        let before = same.clone();
        assert_eq!(normalize(&mut same), Some(false));
        assert_eq!(same, before);
    }

    #[test]
    fn three_tracks_lose_only_the_smallest_delay() {
        let mut init = atom(
            b"moov",
            &[track(0, 9000), track(1, 4000), track(0, 4500)].concat(),
        );
        assert_eq!(normalize(&mut init), Some(true));
        assert_eq!(
            init,
            atom(
                b"moov",
                &[track(0, 5000), track(1, 0), track(0, 500)].concat()
            )
        );
    }

    #[test]
    fn unsupported_box_sizes_and_layouts_are_rejected() {
        let valid = atom(b"moov", &[track(0, 4024), track(1, 4000)].concat());
        // Size 1 (64-bit largesize) and size 0 (to end of file) are not
        // produced for FFmpeg init sections and are refused, not guessed.
        for size in [0u32, 1] {
            let mut odd = valid.clone();
            odd[..4].copy_from_slice(&size.to_be_bytes());
            let before = odd.clone();
            assert_eq!(normalize(&mut odd), None, "size {size}");
            assert_eq!(odd, before);
        }
        // A box that claims more bytes than its parent holds.
        let mut oversized = valid.clone();
        oversized[..4].copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(normalize(&mut oversized), None);
        // No movie box, no tracks, a trailing partial header, or an edit list
        // whose content edit is itself empty.
        assert_eq!(normalize(&mut atom(b"ftyp", b"isom")), None);
        assert_eq!(normalize(&mut atom(b"moov", &[])), None);
        let mut trailing = valid.clone();
        trailing.extend([0, 0, 0]);
        assert_eq!(normalize(&mut trailing), None);
        let mut empty_content = track(0, 4000);
        let content = empty_content.len() - 8;
        empty_content[content..content + 4].fill(0xff);
        assert_eq!(
            normalize(&mut atom(
                b"moov",
                &[track(0, 4000), empty_content].concat()
            )),
            None
        );
        // An unknown edit list version.
        let mut version = track(0, 4000);
        version[24] = 2;
        assert_eq!(
            normalize(&mut atom(b"moov", &[track(0, 4000), version].concat())),
            None
        );
    }

    #[tokio::test]
    async fn init_file_is_bounded_and_replaced_only_when_changed() {
        let temporary = tempfile::tempdir().unwrap();
        let dir = temporary.path();
        let path = dir.join("v0-init.mp4");
        let original = atom(b"moov", &[track(0, 4024), track(1, 4000)].concat());
        fs::write(&path, &original).await.unwrap();
        normalize_remux_init(dir).await.unwrap();
        assert_eq!(
            fs::read(&path).await.unwrap(),
            atom(b"moov", &[track(0, 24), track(1, 0)].concat())
        );
        assert!(!dir.join("v0-init-normalized.tmp").exists());
        // Oversized or unrecognized sections degrade to the original bytes.
        for unchanged in [vec![0; (256 << 10) + 1], atom(b"ftyp", b"isom")] {
            fs::write(&path, &unchanged).await.unwrap();
            normalize_remux_init(dir).await.unwrap();
            assert_eq!(fs::read(&path).await.unwrap(), unchanged);
        }
        fs::remove_file(&path).await.unwrap();
        assert!(normalize_remux_init(dir).await.is_err());
    }
}
