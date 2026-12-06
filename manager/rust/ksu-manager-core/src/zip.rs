//! A read-only ZIP reader over a [`Channel`].
//!
//! The manager only ever reads: `payload.bin` out of an OTA package, the boot image out of a
//! factory image, and the nested `image-*.zip`. This is a port of the subset of
//! Apache Commons Compress that `ExtractImage.kt` used (builder with
//! `setSeekableByteChannel` + `setIgnoreLocalFileHeader(true)`), including the guard rails the
//! Kotlin code applied to attacker-controlled sizes.
//!
//! `data_offset` is computed from the *local* file header that sits at the entry's local header
//! offset, not from the central directory's extra field: the two can disagree in a malformed
//! archive, and the local header is what any other reader would use.

use std::io::Read;

use flate2::read::DeflateDecoder;

use crate::source::Channel;
use crate::{Error, Result};

const EOCD_SIGNATURE: u32 = 0x0605_4b50;
const EOCD64_SIGNATURE: u32 = 0x0606_4b50;
const EOCD64_LOCATOR_SIGNATURE: u32 = 0x0706_4b50;
const CENTRAL_SIGNATURE: u32 = 0x0201_4b50;
const LOCAL_SIGNATURE: u32 = 0x0403_4b50;

/// Compression method 0: the bytes are stored as-is.
pub const METHOD_STORED: u16 = 0;
/// Compression method 8: raw DEFLATE.
pub const METHOD_DEFLATED: u16 = 8;

/// One central-directory entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZipEntry {
    /// Full path inside the archive.
    pub name: String,
    /// ZIP compression method.
    pub method: u16,
    /// Size after decompression, as the archive claims it.
    pub size: u64,
    /// Size in the file, as the archive claims it.
    pub compressed_size: u64,
    /// Absolute offset of the entry's payload.
    pub data_offset: u64,
}

/// A parsed archive: the entries plus the channel they live in.
pub struct ZipArchive {
    channel: Channel,
    entries: Vec<ZipEntry>,
}

impl ZipArchive {
    /// Parse the central directory.
    pub fn open(channel: &Channel) -> Result<ZipArchive> {
        let entries = parse_central_directory(channel)?;
        Ok(ZipArchive {
            channel: channel.share(),
            entries,
        })
    }

    pub fn entries(&self) -> &[ZipEntry] {
        &self.entries
    }

    /// The first entry with exactly this name, like `ZipFile.getEntry`.
    pub fn entry(&self, name: &str) -> Option<&ZipEntry> {
        self.entries.iter().find(|entry| entry.name == name)
    }

    /// The first entry whose last path segment matches, which is how factory images nest
    /// `boot.img` under a directory.
    pub fn entry_by_file_name(&self, file_name: &str) -> Option<&ZipEntry> {
        self.entries
            .iter()
            .find(|entry| last_segment(&entry.name) == file_name)
    }

    /// A reader over an entry's uncompressed bytes.
    pub fn reader(&self, entry: &ZipEntry) -> Result<Box<dyn Read + Send + '_>> {
        match entry.method {
            METHOD_STORED => Ok(Box::new(ExactLength {
                inner: self.channel.stream_read(entry.data_offset, entry.compressed_size)?,
                remaining: entry.size,
            })),
            METHOD_DEFLATED => Ok(Box::new(DeflateDecoder::new(
                self.channel
                    .stream_read(entry.data_offset, entry.compressed_size)?,
            ))),
            other => Err(Error::Invalid {
                detail: format!("unsupported method: {other}"),
            }),
        }
    }
}

/// The last `/`-separated segment of an archive path, like `substringAfterLast('/')`.
pub fn last_segment(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

/// Trim a stored entry to its declared size: the local header can claim more data than the
/// central directory says the entry holds.
struct ExactLength<R: Read> {
    inner: R,
    remaining: u64,
}

impl<R: Read> Read for ExactLength<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.remaining == 0 || buf.is_empty() {
            return Ok(0);
        }
        let want = buf.len().min(self.remaining.min(usize::MAX as u64) as usize);
        let read = self.inner.read(&mut buf[..want])?;
        self.remaining -= read as u64;
        Ok(read)
    }
}

fn parse_central_directory(channel: &Channel) -> Result<Vec<ZipEntry>> {
    let size = channel.size();
    if size < 22 {
        return Err(Error::Invalid {
            detail: "Invalid ZIP: file is too small".to_owned(),
        });
    }
    let tail_length = size.min(65_557);
    let tail_start = size - tail_length;
    let tail = channel
        .read_fully(tail_start, tail_length)?
        .ok_or_else(|| Error::Invalid {
            detail: "Invalid ZIP: could not read the end of the file".to_owned(),
        })?;

    let mut eocd = None;
    for offset in (0..tail.len().saturating_sub(3)).rev() {
        if u32le(&tail, offset) == EOCD_SIGNATURE
            && offset + 22 <= tail.len()
            && u16le(&tail, offset + 20) as usize == tail.len() - offset - 22
        {
            eocd = Some(offset);
            break;
        }
    }
    let eocd = eocd.ok_or_else(|| Error::Invalid {
        detail: "Invalid ZIP: end of central directory not found".to_owned(),
    })?;
    let eocd_absolute = tail_start + eocd as u64;

    let mut entry_count = u16le(&tail, eocd + 10) as u64;
    let mut directory_offset = u32le(&tail, eocd + 16) as u64;

    if entry_count == u16::MAX as u64
        || directory_offset == u32::MAX as u64
        || u16le(&tail, eocd + 8) == u16::MAX
    {
        // ZIP64: the locator sits immediately before the classic record.
        if eocd_absolute >= 20 {
            let locator = channel
                .read_fully(eocd_absolute - 20, 20)?
                .ok_or_else(|| Error::Invalid {
                    detail: "Invalid ZIP: truncated ZIP64 locator".to_owned(),
                })?;
            if u32le(&locator, 0) != EOCD64_LOCATOR_SIGNATURE {
                return Err(Error::Invalid {
                    detail: "Invalid ZIP: ZIP64 locator missing".to_owned(),
                });
            }
            let eocd64_offset = u64le(&locator, 8);
            let record = channel
                .read_fully(eocd64_offset, 56)?
                .ok_or_else(|| Error::Invalid {
                    detail: "Invalid ZIP: truncated ZIP64 record".to_owned(),
                })?;
            if u32le(&record, 0) != EOCD64_SIGNATURE {
                return Err(Error::Invalid {
                    detail: "Invalid ZIP: ZIP64 record missing".to_owned(),
                });
            }
            entry_count = u64le(&record, 32);
            directory_offset = u64le(&record, 48);
        }
    }

    let mut entries = Vec::with_capacity(entry_count.min(4096) as usize);
    let mut position = directory_offset;
    for _ in 0..entry_count {
        let header = channel
            .read_fully(position, 46)?
            .ok_or_else(|| Error::Invalid {
                detail: "Invalid ZIP: truncated central directory".to_owned(),
            })?;
        if u32le(&header, 0) != CENTRAL_SIGNATURE {
            return Err(Error::Invalid {
                detail: "Invalid ZIP: bad central directory signature".to_owned(),
            });
        }
        let method = u16le(&header, 10);
        let mut compressed_size = u32le(&header, 20) as u64;
        let mut size = u32le(&header, 24) as u64;
        let name_length = u16le(&header, 28) as usize;
        let extra_length = u16le(&header, 30) as usize;
        let comment_length = u16le(&header, 32) as usize;
        let mut local_offset = u32le(&header, 42) as u64;

        let name_bytes = channel
            .read_fully(position + 46, name_length as u64)?
            .ok_or_else(|| Error::Invalid {
                detail: "Invalid ZIP: truncated entry name".to_owned(),
            })?;
        let name = String::from_utf8_lossy(&name_bytes).into_owned();

        let extra = channel
            .read_fully(position + 46 + name_length as u64, extra_length as u64)?
            .ok_or_else(|| Error::Invalid {
                detail: "Invalid ZIP: truncated extra field".to_owned(),
            })?;
        apply_zip64_extra(&extra, &mut size, &mut compressed_size, &mut local_offset);

        // The local header is authoritative for where the payload starts.
        let local = channel
            .read_fully(local_offset, 30)?
            .ok_or_else(|| Error::Invalid {
                detail: "Invalid ZIP: truncated local header".to_owned(),
            })?;
        if u32le(&local, 0) != LOCAL_SIGNATURE {
            return Err(Error::Invalid {
                detail: "Invalid ZIP: bad local header signature".to_owned(),
            });
        }
        let data_offset =
            local_offset + 30 + u16le(&local, 26) as u64 + u16le(&local, 28) as u64;
        if data_offset > channel.size() {
            return Err(Error::Invalid {
                detail: "Invalid ZIP: entry data starts past the end".to_owned(),
            });
        }

        entries.push(ZipEntry {
            name,
            method,
            size,
            compressed_size,
            data_offset,
        });
        position += 46 + name_length as u64 + extra_length as u64 + comment_length as u64;
    }
    Ok(entries)
}

/// Read the values ZIP64 moved out of the fixed header into an extra field.
fn apply_zip64_extra(extra: &[u8], size: &mut u64, compressed_size: &mut u64, local_offset: &mut u64) {
    let mut position = 0usize;
    while position + 4 <= extra.len() {
        let id = u16le(extra, position);
        let length = u16le(extra, position + 2) as usize;
        let body_start = position + 4;
        if body_start + length > extra.len() {
            return;
        }
        if id == 0x0001 {
            let body = &extra[body_start..body_start + length];
            let mut cursor = 0usize;
            if *size == u32::MAX as u64 && cursor + 8 <= body.len() {
                *size = u64le(body, cursor);
                cursor += 8;
            }
            if *compressed_size == u32::MAX as u64 && cursor + 8 <= body.len() {
                *compressed_size = u64le(body, cursor);
                cursor += 8;
            }
            if *local_offset == u32::MAX as u64 && cursor + 8 <= body.len() {
                *local_offset = u64le(body, cursor);
            }
            return;
        }
        position = body_start + length;
    }
}

fn u16le(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([data[offset], data[offset + 1]])
}

fn u32le(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ])
}

fn u64le(data: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
        data[offset + 4],
        data[offset + 5],
        data[offset + 6],
        data[offset + 7],
    ])
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    /// Build a ZIP from `(name, uncompressed length, body, method)` tuples.
    fn build_zip_with(files: &[(&str, usize, &[u8], u16)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, size, body, method) in files {
            let offset = out.len() as u32;
            let name_bytes = name.as_bytes();
            out.extend_from_slice(&LOCAL_SIGNATURE.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&[0; 4]);
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(&(*size as u32).to_le_bytes());
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(body);

            central.extend_from_slice(&CENTRAL_SIGNATURE.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&method.to_le_bytes());
            central.extend_from_slice(&[0; 4]);
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&(body.len() as u32).to_le_bytes());
            central.extend_from_slice(&(*size as u32).to_le_bytes());
            central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name_bytes);
        }
        let directory_offset = out.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(&EOCD_SIGNATURE.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&directory_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    /// Build a ZIP whose entries are all stored.
    fn build_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let rows: Vec<(&str, usize, &[u8], u16)> = files
            .iter()
            .map(|(name, data)| (*name, data.len(), *data, METHOD_STORED))
            .collect();
        build_zip_with(&rows)
    }

    #[test]
    fn reads_stored_entries() {
        let bytes = build_zip(&[("payload.bin", b"hello"), ("dir/boot.img", b"world!")]);
        let channel = Channel::new(crate::MemorySource::new(bytes));
        let archive = ZipArchive::open(&channel).unwrap();
        assert_eq!(archive.entries().len(), 2);
        let payload = archive.entry("payload.bin").unwrap();
        assert_eq!(payload.size, 5);
        assert_eq!(payload.method, METHOD_STORED);
        let mut text = String::new();
        archive.reader(payload).unwrap().read_to_string(&mut text).unwrap();
        assert_eq!(text, "hello");
        assert!(archive.entry_by_file_name("boot.img").is_some());
        assert_eq!(last_segment("dir/boot.img"), "boot.img");
        assert_eq!(last_segment("boot.img"), "boot.img");
    }

    #[test]
    fn entry_data_offsets_are_absolute() {
        let bytes = build_zip(&[("a", b"1"), ("b", b"22")]);
        let channel = Channel::new(crate::MemorySource::new(bytes.clone()));
        let archive = ZipArchive::open(&channel).unwrap();
        assert_eq!(bytes[archive.entries()[0].data_offset as usize], b'1');
        assert_eq!(&bytes[archive.entries()[1].data_offset as usize..][..2], b"22");
    }

    #[test]
    fn rejects_a_file_without_an_end_record() {
        let channel = Channel::new(crate::MemorySource::new(b"not a zip at all".to_vec()));
        assert!(ZipArchive::open(&channel).is_err());
    }

    #[test]
    fn deflated_entries_are_inflated() {
        use flate2::Compression;
        use flate2::write::DeflateEncoder;

        let payload = b"deflate me ".repeat(50);
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&payload).unwrap();
        let compressed = encoder.finish().unwrap();

        let bytes = build_zip_with(&[
            ("stored.bin", 6, b"stored", METHOD_STORED),
            ("deflated.bin", payload.len(), &compressed, METHOD_DEFLATED),
        ]);
        let channel = Channel::new(crate::MemorySource::new(bytes));
        let archive = ZipArchive::open(&channel).unwrap();
        let entry = archive.entry("deflated.bin").unwrap();
        let mut text = Vec::new();
        archive.reader(entry).unwrap().read_to_end(&mut text).unwrap();
        assert_eq!(text, payload);
    }

    #[test]
    fn a_stored_entry_is_trimmed_to_its_declared_size() {
        // The local header's body is longer than the size the directory claims.
        let bytes = build_zip_with(&[("payload.bin", 3, b"abcdef", METHOD_STORED)]);
        let channel = Channel::new(crate::MemorySource::new(bytes));
        let archive = ZipArchive::open(&channel).unwrap();
        let mut text = Vec::new();
        archive
            .reader(archive.entry("payload.bin").unwrap())
            .unwrap()
            .read_to_end(&mut text)
            .unwrap();
        assert_eq!(text, b"abc");
    }
}
