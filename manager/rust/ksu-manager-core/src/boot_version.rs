//! KMI detection from a boot image, a port of `core/tasks/BootKernelVersion.kt`.
//!
//! This mirrors `ksud`'s `parse_kmi_from_boot`: only the boot header and a bounded kernel prefix
//! are touched, and a compressed kernel is expanded just far enough to find the banner. Every
//! probe is capped, because every length involved comes from an untrusted file.

use std::io::{Cursor, Read, Write};

use crate::source::Channel;

const BOOT_MAGIC: &[u8] = b"ANDROID!";
const HEADER_READ_SIZE: usize = 64;
/// First kernel probe for a local file: 1 MiB.
const INITIAL_KERNEL_PROBE: u64 = 1 << 20;
/// First probe for a remote range read: 256 KiB.
const INITIAL_REMOTE_PROBE: u64 = 256 * 1024;
const REMOTE_PROBE_GROWTH: u64 = 4;
/// Overlap kept between prefix scans so a banner on the boundary is still found.
const KMI_SCAN_OVERLAP: usize = 64;
/// Sanity window for the page size in the boot header.
const MIN_PAGE_SIZE: u64 = 512;
const MAX_PAGE_SIZE: u64 = 64 * 1024;
/// A compressed kernel is expanded only this far while looking for the banner.
pub(crate) const MAX_DECOMPRESSED_SIZE: usize = 32 * 1024 * 1024;
/// The banner is always in the first few megabytes; a header cannot ask for more.
pub(crate) const MAX_KERNEL_PROBE: u64 = 32 * 1024 * 1024;

/// Total header size per boot header version (android_bootimg layouts).
fn header_total_size(version: u32) -> Option<u64> {
    match version {
        0 => Some(1632),
        1 => Some(1648),
        2 => Some(1660),
        3 => Some(1580),
        4 => Some(1584),
        _ => None,
    }
}

const GZIP_MAGIC: &[u8] = &[0x1f, 0x8b];
const XZ_MAGIC: &[u8] = &[0xfd, 0x37, 0x7a, 0x58, 0x5a, 0x00];
const LZ4_FRAME_MAGIC: &[u8] = &[0x04, 0x22, 0x4d, 0x18];
const BZIP2_MAGIC: &[u8] = b"BZh";

/// `(kernel block offset, kernel size)` from a boot header, or `None` when it is not one.
pub fn boot_kernel_block(data: &[u8]) -> Option<(usize, usize)> {
    if data.len() < HEADER_READ_SIZE || !data.starts_with(BOOT_MAGIC) {
        return None;
    }
    let kernel_size = u32le(data, 8);
    let header_version = u32le(data, 40);
    if kernel_size == 0 {
        return None;
    }
    let header_total = header_total_size(header_version)?;
    let page_size = if header_version >= 3 {
        4096
    } else {
        u32le(data, 36) as u64
    };
    if !(MIN_PAGE_SIZE..=MAX_PAGE_SIZE).contains(&page_size) {
        return None;
    }
    let kernel_offset = align(header_total, page_size);
    if kernel_offset > i32::MAX as u64 || kernel_size > i32::MAX as u32 {
        return None;
    }
    Some((kernel_offset as usize, kernel_size as usize))
}

/// Scan `[from, to)` of `buffer` for the first KMI banner.
pub fn parse_kmi(buffer: &[u8], from: usize, to: usize) -> Option<String> {
    let end = to.min(buffer.len());
    if end < 4 {
        return None;
    }
    let mut index = from;
    while index + 3 < end {
        let b0 = buffer[index];
        let b1 = buffer[index + 1];
        let b2 = buffer[index + 2];
        if b1 != b'.' || !b2.is_ascii_digit() || !(b'5'..=b'9').contains(&b0) {
            index += 1;
            continue;
        }
        // The banner is NUL-terminated in the kernel; the regex only sees this window.
        let window_end = (index + 100).min(buffer.len());
        let nul = (index..window_end)
            .find(|&position| buffer[position] == 0)
            .unwrap_or(window_end);
        if let Some(kmi) = match_kmi(&buffer[index..nul]) {
            return Some(kmi);
        }
        index += 1;
    }
    None
}

/// Scan arbitrary bytes, e.g. one operation's decompressed chunk.
pub fn scan_kmi(buffer: &[u8]) -> Option<String> {
    parse_kmi(buffer, 0, buffer.len())
}

/// Extract the KMI from a boot image prefix that starts at offset 0.
///
/// `from_prefix_offset` is how much of the prefix was already scanned, so the operation-walking
/// probe stays cheap when the banner sits deep.
pub fn parse_kmi_from_boot_data(data: &[u8], from_prefix_offset: usize) -> Option<String> {
    let (kernel_offset, kernel_size) = boot_kernel_block(data)?;
    if (data.len() as u64) <= kernel_offset as u64 + 4 {
        return None;
    }
    let kernel_end = (data.len() as u64).min(kernel_offset as u64 + kernel_size as u64) as usize;
    if kernel_end <= kernel_offset {
        return None;
    }

    let scan_from = kernel_offset.max(from_prefix_offset.saturating_sub(KMI_SCAN_OVERLAP));
    if scan_from < kernel_end {
        if let Some(kmi) = parse_kmi(data, scan_from, kernel_end) {
            return Some(kmi);
        }
    }

    if is_compressed_kernel(data, kernel_offset) {
        let kernel = &data[kernel_offset..kernel_end];
        if let Some(expanded) = decompress_prefix(kernel, MAX_DECOMPRESSED_SIZE) {
            if let Some(kmi) = parse_kmi(&expanded, 0, expanded.len()) {
                return Some(kmi);
            }
        }
    }
    None
}

/// Read a boot image through a stream, including a decompressed ZIP entry.
pub fn parse_kmi_from_boot_reader(reader: &mut dyn Read) -> Option<String> {
    let mut header = [0u8; HEADER_READ_SIZE];
    let mut filled = 0;
    while filled < header.len() {
        let read = reader.read(&mut header[filled..]).ok()?;
        if read == 0 {
            return None;
        }
        filled += read;
    }
    let (kernel_offset, kernel_size) = boot_kernel_block(&header)?;

    let skip = kernel_offset as u64 - header.len() as u64;
    if skip > 0 {
        let mut remaining = skip;
        let mut scratch = [0u8; 8192];
        while remaining > 0 {
            let want = remaining.min(scratch.len() as u64) as usize;
            let read = reader.read(&mut scratch[..want]).ok()?;
            if read == 0 {
                return None;
            }
            remaining -= read as u64;
        }
    }

    let mut size = INITIAL_KERNEL_PROBE.min(kernel_size as u64) as usize;
    let mut data = vec![0u8; size];
    let mut previous = 0usize;
    loop {
        let mut filled = previous;
        while filled < data.len() {
            let read = reader.read(&mut data[filled..]).ok()?;
            if read == 0 {
                return None;
            }
            filled += read;
        }
        if let Some(kmi) = parse_kmi(&data, 0, data.len()) {
            return Some(kmi);
        }
        if let Some(kmi) = decompress_prefix(&data, MAX_DECOMPRESSED_SIZE)
            .and_then(|expanded| parse_kmi(&expanded, 0, expanded.len()))
        {
            return Some(kmi);
        }
        if data.len() as u64 >= kernel_size as u64 || data.len() as u64 >= MAX_KERNEL_PROBE {
            return None;
        }
        previous = data.len();
        size = ((data.len() as u64 * 4).min(kernel_size as u64).min(MAX_KERNEL_PROBE)) as usize;
        data.resize(size, 0);
    }
}

/// Probe a range-readable channel, growing the window only as far as needed.
pub fn parse_kmi_from_boot_channel(channel: &Channel) -> Option<String> {
    let max_size = channel.size();
    let mut probe_size = INITIAL_REMOTE_PROBE.min(max_size);
    loop {
        let data = channel.read_fully(0, probe_size).ok()??;
        if let Some(kmi) = parse_kmi_from_boot_data(&data, 0) {
            return Some(kmi);
        }
        if probe_size >= max_size || probe_size >= MAX_KERNEL_PROBE {
            return None;
        }
        let grown = (probe_size * REMOTE_PROBE_GROWTH)
            .min(max_size)
            .min(MAX_KERNEL_PROBE);
        if grown <= probe_size {
            return None;
        }
        probe_size = grown;
    }
}

fn is_compressed_kernel(data: &[u8], offset: usize) -> bool {
    starts_with_at(data, offset, GZIP_MAGIC)
        || starts_with_at(data, offset, XZ_MAGIC)
        || starts_with_at(data, offset, LZ4_FRAME_MAGIC)
}

fn starts_with_at(data: &[u8], offset: usize, magic: &[u8]) -> bool {
    data.len() >= offset + magic.len() && &data[offset..offset + magic.len()] == magic
}

fn align(value: u64, alignment: u64) -> u64 {
    value.div_ceil(alignment) * alignment
}

fn u32le(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ])
}

/// `(\d+\.\d+)(?:\S+)?(android\d+)`, matched by hand so the crate needs no regex engine.
fn match_kmi(text: &[u8]) -> Option<String> {
    let mut index = 0;
    while index < text.len() {
        let start = index;
        while index < text.len() && text[index].is_ascii_digit() {
            index += 1;
        }
        if index == start || index >= text.len() || text[index] != b'.' {
            index = start + 1;
            continue;
        }
        let major = &text[start..index];
        index += 1;
        let minor_start = index;
        while index < text.len() && text[index].is_ascii_digit() {
            index += 1;
        }
        if index == minor_start {
            index = start + 1;
            continue;
        }
        let minor = &text[minor_start..index];

        // `(?:\S+)?` is greedy: the last `android<digits>` in the run wins.
        let mut found: Option<&[u8]> = None;
        let mut cursor = index;
        while cursor < text.len() && !text[cursor].is_ascii_whitespace() {
            if text[cursor..].starts_with(b"android") {
                let mut end = cursor + b"android".len();
                let digits_start = end;
                while end < text.len() && text[end].is_ascii_digit() {
                    end += 1;
                }
                if end > digits_start {
                    found = Some(&text[cursor..end]);
                }
            }
            cursor += 1;
        }
        if let Some(android) = found {
            return Some(format!(
                "{}-{}.{}",
                String::from_utf8_lossy(android),
                String::from_utf8_lossy(major),
                String::from_utf8_lossy(minor)
            ));
        }
        index = start + 1;
    }
    None
}

/// A writer that stops at a cap, so a decompression bomb cannot exhaust the heap.
struct LimitedVec {
    data: Vec<u8>,
    limit: usize,
}

impl LimitedVec {
    fn new(limit: usize) -> Self {
        Self {
            data: Vec::new(),
            limit,
        }
    }
}

impl Write for LimitedVec {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.data.len() >= self.limit {
            return Err(std::io::Error::other("decompressed data exceeds the limit"));
        }
        let room = self.limit - self.data.len();
        let take = room.min(buf.len());
        self.data.extend_from_slice(&buf[..take]);
        if take < buf.len() {
            return Err(std::io::Error::other("decompressed data exceeds the limit"));
        }
        Ok(take)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Expand a gzip/xz/bzip2/LZ4-frame prefix, keeping what was decoded before a truncation.
pub(crate) fn decompress_prefix(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    if data.is_empty() {
        return None;
    }
    let output = if data.starts_with(GZIP_MAGIC) {
        read_limited(flate2::read::GzDecoder::new(data), limit)
    } else if data.starts_with(XZ_MAGIC) {
        let mut output = LimitedVec::new(limit);
        let _ = lzma_rs::xz_decompress(&mut Cursor::new(data), &mut output);
        output.data
    } else if data.starts_with(BZIP2_MAGIC) {
        let mut output = LimitedVec::new(limit);
        let _ = std::io::copy(&mut bzip2_rs::DecoderReader::new(Cursor::new(data)), &mut output);
        output.data
    } else if data.starts_with(LZ4_FRAME_MAGIC) {
        read_limited(lz4_flex::frame::FrameDecoder::new(Cursor::new(data)), limit)
    } else {
        return None;
    };
    if output.is_empty() { None } else { Some(output) }
}

fn read_limited(mut reader: impl Read, limit: usize) -> Vec<u8> {
    let mut output = LimitedVec::new(limit);
    let mut buffer = vec![0u8; 8192];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                if output.write_all(&buffer[..read]).is_err() {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    output.data
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::MemorySource;
    use crate::Channel;

    /// Build the first 64 bytes of a v3 boot header with a `size`-byte kernel.
    fn header(page_size: u32, header_version: u32, kernel_size: u32) -> [u8; 64] {
        let mut data = [0u8; 64];
        data[..8].copy_from_slice(BOOT_MAGIC);
        data[8..12].copy_from_slice(&kernel_size.to_le_bytes());
        data[36..40].copy_from_slice(&page_size.to_le_bytes());
        data[40..44].copy_from_slice(&header_version.to_le_bytes());
        data
    }

    fn boot_image(banner: &[u8]) -> Vec<u8> {
        let kernel_size = banner.len() as u32;
        let mut image = header(4096, 3, kernel_size).to_vec();
        // v3 header occupies 1580 bytes, then the kernel starts page-aligned at 4096.
        image.resize(4096, 0);
        image.extend_from_slice(banner);
        image
    }

    #[test]
    fn reads_the_kernel_block_from_a_v3_header() {
        let image = boot_image(b"6.6.30-android15-8-g1234");
        assert_eq!(
            boot_kernel_block(&image),
            Some((4096, b"6.6.30-android15-8-g1234".len()))
        );
    }

    #[test]
    fn rejects_a_non_boot_file() {
        assert_eq!(boot_kernel_block(b"NOTBOOT!"), None);
        let mut image = boot_image(b"x");
        image[8..12].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(boot_kernel_block(&image), None);
    }

    #[test]
    fn finds_the_banner_and_reverses_it() {
        let image = boot_image(b"Linux version 6.6.30-android15-8-gabc (builder@host)");
        assert_eq!(
            parse_kmi_from_boot_data(&image, 0).as_deref(),
            Some("android15-6.6")
        );
    }

    #[test]
    fn a_five_dot_ten_kernel_is_recognised() {
        let image = boot_image(b"\x005.10.101-android12-9-00001-g1234");
        assert_eq!(
            parse_kmi_from_boot_data(&image, 0).as_deref(),
            Some("android12-5.10")
        );
    }

    #[test]
    fn the_last_android_token_wins_like_a_greedy_regex() {
        assert_eq!(
            match_kmi(b"6.6.30-android13-4-android15-6.6").as_deref(),
            Some("android15-6.6")
        );
        assert_eq!(match_kmi(b"nothing here"), None);
    }

    #[test]
    fn scanning_skips_already_read_bytes_but_keeps_an_overlap() {
        let image = boot_image(b"Linux version 6.1.99-android14-11-g");
        // Scanning from further in still finds a banner that overlaps the boundary.
        assert_eq!(
            parse_kmi_from_boot_data(&image, 4096 + 20).as_deref(),
            Some("android14-6.1")
        );
        // Scanning past the end abstains.
        assert_eq!(parse_kmi_from_boot_data(&image, usize::MAX), None);
    }

    #[test]
    fn a_prefix_shorter_than_the_kernel_still_yields_the_kmi() {
        let image = boot_image(b"Linux version 6.1.75-android14-12-g");
        let prefix = &image[..4096 + 30];
        assert_eq!(parse_kmi_from_boot_data(prefix, 0).as_deref(), Some("android14-6.1"));
    }

    #[test]
    fn channel_probe_walks_a_large_image() {
        let mut image = boot_image(b"6.1.25-android13-8-g0");
        image.resize(2 * 1024 * 1024, 0);
        let channel = Channel::new(MemorySource::new(image));
        assert_eq!(
            parse_kmi_from_boot_channel(&channel).as_deref(),
            Some("android13-6.1")
        );
    }

    #[test]
    fn reader_probe_matches_the_byte_probe() {
        let image = boot_image(b"6.6.50-android15-8-g0");
        let mut cursor = Cursor::new(image);
        assert_eq!(
            parse_kmi_from_boot_reader(&mut cursor).as_deref(),
            Some("android15-6.6")
        );
    }

    #[test]
    fn a_gzipped_kernel_is_inflated_just_enough() {
        use flate2::Compression;
        use flate2::write::GzEncoder;

        let banner = b"Linux version 6.1.1-android14-12-gzzzz";
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(b"padding padding padding ").unwrap();
        encoder.write_all(banner).unwrap();
        let compressed = encoder.finish().unwrap();

        let mut image = header(4096, 3, compressed.len() as u32).to_vec();
        image.resize(4096, 0);
        image.extend_from_slice(&compressed);
        assert_eq!(
            parse_kmi_from_boot_data(&image, 0).as_deref(),
            Some("android14-6.1")
        );
    }

    #[test]
    fn decompression_is_capped() {
        use flate2::Compression;
        use flate2::write::GzEncoder;

        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&vec![b'a'; 4096]).unwrap();
        let compressed = encoder.finish().unwrap();
        let expanded = decompress_prefix(&compressed, 100).unwrap();
        assert_eq!(expanded.len(), 100);
    }
}
