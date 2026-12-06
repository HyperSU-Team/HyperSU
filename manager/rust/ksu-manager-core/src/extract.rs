//! `ExtractImage`: turn an OTA package, a factory image or a raw `payload.bin` into one boot
//! image, and probe a package for its partitions and KMI.
//!
//! Port of `core/tasks/ExtractImage.kt`. The flow, the console lines and every guard are the
//! same; only the archive reader and the payload parser are ours.

use std::fs::File;
use std::io::{Read, Write};
use std::path::PathBuf;

use crate::boot_version;
use crate::model::ProbeResult;
use crate::payload::Payload;
use crate::source::Channel;
use crate::zip::{last_segment, ZipArchive, ZipEntry, METHOD_DEFLATED, METHOD_STORED};
use crate::{Error, Result};

// A boot/init_boot/vendor_boot image is tens of megabytes; this cap keeps a hostile central
// directory from asking for an extraction that cannot fit.
const MAX_IMAGE_SIZE: u64 = 512 * 1024 * 1024;
// A factory image is one wrapper around one image zip; anything deeper is a crafted archive.
const MAX_NESTING: usize = 2;
/// Partition key → file name inside the archive.
const BOOT_IMAGE_NAMES: [(&str, &str); 3] = [
    ("boot", "boot.img"),
    ("init_boot", "init_boot.img"),
    ("vendor_boot", "vendor_boot.img"),
];
/// Only `boot.img` carries the kernel; `init_boot` is the ramdisk.
const KERNEL_IMAGE_NAMES: [&str; 1] = ["boot.img"];

fn invalid(detail: impl Into<String>) -> Error {
    Error::Invalid {
        detail: detail.into(),
    }
}

/// Extract one boot image, reporting progress through a console callback.
pub struct ExtractImage<'a> {
    out_file: PathBuf,
    on_console: Box<dyn FnMut(&str) + 'a>,
}

impl<'a> ExtractImage<'a> {
    pub fn new(out_file: impl Into<PathBuf>, on_console: impl FnMut(&str) + 'a) -> Self {
        Self {
            out_file: out_file.into(),
            on_console: Box::new(on_console),
        }
    }

    fn console(&mut self, line: &str) {
        (self.on_console)(line);
    }

    /// Extract `target` (`boot`, `init_boot`, `vendor_boot`) out of `channel`.
    pub fn consume(&mut self, channel: &Channel, target: &str) -> Result<()> {
        let archive = ZipArchive::open(channel)?;
        if let Some(payload) = archive.entry("payload.bin") {
            self.console("- Processing as OTA package");

            if let Some(entry) = archive.entry("META-INF/com/android/metadata") {
                let mut reader = archive.reader(entry)?.take(1024 * 1024);
                let mut metadata = String::new();
                let _ = reader.read_to_string(&mut metadata);

                self.console("- OTA metadata:");
                for line in metadata.lines() {
                    if let Some(rest) = line.strip_prefix("post-") {
                        let value = line.split_once('-').map(|(_, value)| value).unwrap_or(rest);
                        self.console(&format!("  {value}"));
                    }
                }
            }
            return self.extract_from_ota_package(payload, channel, target);
        }
        self.extract_from_factory_image(&archive, channel, target, 0)
    }

    /// Extract `target` from a raw `payload.bin`.
    pub fn consume_payload(&mut self, channel: &Channel, target: &str) -> Result<()> {
        self.console("- Processing as raw payload.bin");
        let payload = Payload::open(channel)?;
        let out_file = self.out_file.clone();
        let console = &mut *self.on_console;
        payload.extract(&out_file, target, &mut |line: &str| console(line))
    }

    fn extract_from_ota_package(
        &mut self,
        payload: &ZipEntry,
        channel: &Channel,
        target: &str,
    ) -> Result<()> {
        if payload.method != METHOD_STORED {
            return Err(invalid("payload.bin is compressed, expected STORED method"));
        }
        let payload_channel = channel.slice(payload.data_offset, payload.size)?;
        let parsed = Payload::open(&payload_channel)?;
        let out_file = self.out_file.clone();
        let console = &mut *self.on_console;
        parsed.extract(&out_file, target, &mut |line: &str| console(line))
    }

    fn extract_from_factory_image(
        &mut self,
        archive: &ZipArchive,
        channel: &Channel,
        target: &str,
        depth: usize,
    ) -> Result<()> {
        self.console("- Processing as factory image package");

        if let Some(entry) = find_boot_image_entry(archive, target) {
            return self.extract_image_file(archive, entry);
        }

        if depth >= MAX_NESTING {
            return Err(invalid("Factory image package is nested too deeply"));
        }

        if let Some(entry) = archive.entries().iter().find(|entry| {
            let file_name = last_segment(&entry.name);
            file_name.starts_with("image-") && file_name.ends_with(".zip")
        }) {
            return self.extract_from_inner_image_zip(entry, channel, target, depth + 1);
        }

        Err(invalid("inner image ZIP not found in factory image package"))
    }

    fn extract_from_inner_image_zip(
        &mut self,
        entry: &ZipEntry,
        channel: &Channel,
        target: &str,
        _depth: usize,
    ) -> Result<()> {
        self.console(&format!("Found inner image ZIP: {}", entry.name));

        if entry.method != METHOD_STORED {
            return Err(invalid("image ZIP is compressed, expected STORED method"));
        }
        if entry.size == 0 || entry.size > MAX_IMAGE_SIZE {
            return Err(invalid(format!("Invalid image ZIP size: {}", entry.size)));
        }

        let inner_channel = channel.slice(entry.data_offset, entry.size)?;
        let inner_archive = ZipArchive::open(&inner_channel)?;
        let target_entry = find_boot_image_entry(&inner_archive, target)
            .ok_or_else(|| invalid("boot image not found in inner image ZIP"))?;
        self.extract_image_file(&inner_archive, target_entry)
    }

    fn extract_image_file(&mut self, archive: &ZipArchive, entry: &ZipEntry) -> Result<()> {
        self.console(&format!(
            "- Found boot image entry: {} ({} bytes)",
            entry.name, entry.size
        ));
        self.console("- Downloading");

        // The size comes from the archive's central directory, so it is attacker-controlled.
        if entry.size == 0 || entry.size > MAX_IMAGE_SIZE {
            return Err(invalid(format!("Invalid boot image size: {}", entry.size)));
        }

        match entry.method {
            METHOD_STORED => {
                let mut reader = archive.reader(entry)?;
                let mut out = File::create(&self.out_file)?;
                // A single read may return short (a remote range read often does); the image has
                // to be copied completely or it boots as garbage.
                let mut remaining = entry.size;
                let mut buffer = vec![0u8; 64 * 1024];
                while remaining > 0 {
                    let want = buffer.len().min(remaining as usize);
                    let read = reader.read(&mut buffer[..want])?;
                    if read == 0 {
                        return Err(invalid("Truncated boot image entry"));
                    }
                    out.write_all(&buffer[..read])?;
                    remaining -= read as u64;
                }
            }
            METHOD_DEFLATED => {
                let mut reader = archive.reader(entry)?;
                let mut out = File::create(&self.out_file)?;
                let mut buffer = vec![0u8; 64 * 1024];
                let mut written = 0u64;
                loop {
                    let read = reader.read(&mut buffer)?;
                    if read == 0 {
                        break;
                    }
                    written += read as u64;
                    // A deflated entry can claim one size and expand to another.
                    if written > MAX_IMAGE_SIZE {
                        return Err(invalid("Boot image entry expands past the size limit"));
                    }
                    out.write_all(&buffer[..read])?;
                }
            }
            other => {
                return Err(invalid(format!("unsupported method: {other}")));
            }
        }
        Ok(())
    }
}

fn find_boot_image_entry<'a>(archive: &'a ZipArchive, target: &str) -> Option<&'a ZipEntry> {
    let image_name = BOOT_IMAGE_NAMES
        .iter()
        .find(|(key, _)| *key == target)
        .map(|(_, name)| *name)?;
    archive.entry_by_file_name(image_name)
}

/// The first four bytes of a payload, decoded as ISO-8859-1 so `CrAU` can be compared.
///
/// The Kotlin helper rewound the channel afterwards; here every read is positional, so there is
/// nothing to rewind.
pub fn read_magic(channel: &Channel) -> String {
    let mut buffer = [0u8; 4];
    let mut filled = 0usize;
    while filled < buffer.len() {
        match channel.read_at(filled as u64, &mut buffer[filled..]) {
            Ok(0) | Err(_) => break,
            Ok(count) => filled += count,
        }
    }
    buffer[..filled].iter().map(|byte| *byte as char).collect()
}

/// Probe a package without extracting anything.
pub fn probe(
    channel: &Channel,
    with_kmi: bool,
    on_progress: &mut dyn FnMut(&str),
) -> Result<ProbeResult> {
    probe_entries(channel, with_kmi, on_progress, 0)
}

/// Probe a raw `payload.bin`.
pub fn probe_payload(
    channel: &Channel,
    with_kmi: bool,
    on_progress: &mut dyn FnMut(&str),
) -> Result<ProbeResult> {
    let payload = Payload::open(channel)?;
    Ok(ProbeResult {
        partitions: filter_boot_partitions(&payload.partition_names()),
        kmi: if with_kmi {
            payload.kernel_kmi(on_progress)
        } else {
            None
        },
    })
}

fn probe_entries(
    channel: &Channel,
    with_kmi: bool,
    on_progress: &mut dyn FnMut(&str),
    depth: usize,
) -> Result<ProbeResult> {
    let archive = ZipArchive::open(channel)?;
    if let Some(entry) = archive.entry("payload.bin") {
        if entry.method != METHOD_STORED {
            return Err(invalid("payload.bin is compressed, expected STORED method"));
        }
        let payload_channel = channel.slice(entry.data_offset, entry.size)?;
        let payload = Payload::open(&payload_channel)?;
        return Ok(ProbeResult {
            partitions: filter_boot_partitions(&payload.partition_names()),
            kmi: if with_kmi {
                payload.kernel_kmi(on_progress)
            } else {
                None
            },
        });
    }

    let boot_partitions: Vec<String> = BOOT_IMAGE_NAMES
        .iter()
        .filter(|(_, image_name)| archive.entry_by_file_name(image_name).is_some())
        .map(|(key, _)| (*key).to_owned())
        .collect();
    if !boot_partitions.is_empty() {
        let kmi = if with_kmi {
            KERNEL_IMAGE_NAMES.iter().find_map(|image_name| {
                let entry = archive.entry_by_file_name(image_name)?;
                read_boot_image_kmi(&archive, entry)
            })
        } else {
            None
        };
        return Ok(ProbeResult {
            partitions: boot_partitions,
            kmi,
        });
    }

    if let Some(entry) = archive.entries().iter().find(|entry| {
        let file_name = last_segment(&entry.name);
        file_name.starts_with("image-") && file_name.ends_with(".zip")
    }) {
        if entry.method != METHOD_STORED {
            return Err(invalid("image ZIP is compressed, expected STORED method"));
        }
        if depth >= MAX_NESTING {
            return Err(invalid("Factory image package is nested too deeply"));
        }
        if entry.size == 0 || entry.size > MAX_IMAGE_SIZE {
            return Err(invalid(format!("Invalid image ZIP size: {}", entry.size)));
        }
        let inner_channel = channel.slice(entry.data_offset, entry.size)?;
        return probe_entries(&inner_channel, with_kmi, on_progress, depth + 1);
    }

    Err(invalid("boot image not found in package"))
}

fn read_boot_image_kmi(archive: &ZipArchive, entry: &ZipEntry) -> Option<String> {
    if entry.method != METHOD_STORED && entry.method != METHOD_DEFLATED {
        return None;
    }
    let mut reader = archive.reader(entry).ok()?;
    boot_version::parse_kmi_from_boot_reader(&mut reader)
}

fn filter_boot_partitions(names: &[String]) -> Vec<String> {
    BOOT_IMAGE_NAMES
        .iter()
        .filter(|(key, _)| names.iter().any(|name| name == key))
        .map(|(key, _)| (*key).to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::MemorySource;

    const LOCAL_SIGNATURE: u32 = 0x0403_4b50;
    const CENTRAL_SIGNATURE: u32 = 0x0201_4b50;
    const EOCD_SIGNATURE: u32 = 0x0605_4b50;

    #[derive(Clone)]
    struct ZipFixture {
        name: &'static str,
        data: Vec<u8>,
    }

    fn zip(files: &[ZipFixture]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for file in files {
            let offset = out.len() as u32;
            let name = file.name.as_bytes();
            out.extend_from_slice(&LOCAL_SIGNATURE.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // stored
            out.extend_from_slice(&[0; 4]);
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&(file.data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(file.data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name);
            out.extend_from_slice(&file.data);

            central.extend_from_slice(&CENTRAL_SIGNATURE.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&[0; 4]);
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&(file.data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(file.data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name);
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

    fn boot_img(banner: &[u8]) -> Vec<u8> {
        let mut image = vec![0u8; 4096];
        image[..8].copy_from_slice(b"ANDROID!");
        image[8..12].copy_from_slice(&(banner.len() as u32).to_le_bytes());
        image[40..44].copy_from_slice(&3u32.to_le_bytes());
        image.extend_from_slice(banner);
        image
    }

    fn temp_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "ksu-extract-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn read_magic_tells_a_payload_from_a_zip() {
        let channel = Channel::new(MemorySource::new(b"CrAU\0\0\0\0".to_vec()));
        assert_eq!(read_magic(&channel), "CrAU");
        let channel = Channel::new(MemorySource::new(zip(&[ZipFixture {
            name: "boot.img",
            data: vec![0u8; 8],
        }])));
        assert_eq!(read_magic(&channel), "PK\u{3}\u{4}");
        // A short file reports only the bytes it has, like the Kotlin loop.
        let channel = Channel::new(MemorySource::new(b"PK".to_vec()));
        assert_eq!(read_magic(&channel), "PK");
    }

    #[test]
    fn extracts_boot_img_from_a_factory_image() {
        let image = boot_img(b"Linux version 6.6.30-android15-8-g");
        let package = zip(&[
            ZipFixture {
                name: "flash-all.sh",
                data: b"#!/bin/sh\n".to_vec(),
            },
            ZipFixture {
                name: "boot.img",
                data: image.clone(),
            },
        ]);
        let channel = Channel::new(MemorySource::new(package));
        let out = temp_path("factory");
        let mut lines = Vec::new();
        {
            let mut extractor = ExtractImage::new(&out, |line: &str| lines.push(line.to_owned()));
            extractor.consume(&channel, "boot").unwrap();
        }
        assert_eq!(std::fs::read(&out).unwrap(), image);
        assert!(lines.contains(&"- Processing as factory image package".to_owned()));
        assert!(lines.iter().any(|line| line.starts_with("- Found boot image entry: boot.img")));
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn drills_into_a_nested_image_zip() {
        let image = boot_img(b"6.1.25-android13-8-g0");
        let inner = zip(&[ZipFixture {
            name: "boot.img",
            data: image.clone(),
        }]);
        let outer = zip(&[ZipFixture {
            name: "image-device.zip",
            data: inner,
        }]);
        let channel = Channel::new(MemorySource::new(outer));
        let out = temp_path("nested");
        let mut lines = Vec::new();
        {
            let mut extractor = ExtractImage::new(&out, |line: &str| lines.push(line.to_owned()));
            extractor.consume(&channel, "boot").unwrap();
        }
        assert_eq!(std::fs::read(&out).unwrap(), image);
        assert!(lines.contains(&"Found inner image ZIP: image-device.zip".to_owned()));
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn an_init_boot_target_only_finds_init_boot() {
        let package = zip(&[ZipFixture {
            name: "vendor_boot.img",
            data: boot_img(b"6.1.1-android12-5-g"),
        }]);
        let channel = Channel::new(MemorySource::new(package));
        let out = temp_path("missing");
        let mut extractor = ExtractImage::new(&out, |_| {});
        let error = extractor.consume(&channel, "init_boot").unwrap_err();
        assert_eq!(
            error.to_string(),
            "inner image ZIP not found in factory image package"
        );
    }

    #[test]
    fn probes_a_factory_image_for_partitions_and_kmi() {
        let image = boot_img(b"Linux version 6.6.30-android15-8-g");
        let package = zip(&[
            ZipFixture {
                name: "init_boot.img",
                data: vec![0u8; 64],
            },
            ZipFixture {
                name: "boot.img",
                data: image,
            },
        ]);
        let channel = Channel::new(MemorySource::new(package));
        let result = probe(&channel, true, &mut |_| {}).unwrap();
        assert_eq!(result.partitions, vec!["boot".to_owned(), "init_boot".to_owned()]);
        assert_eq!(result.kmi.as_deref(), Some("android15-6.6"));

        let no_kmi = probe(&channel, false, &mut |_| {}).unwrap();
        assert_eq!(no_kmi.kmi, None);
    }

    #[test]
    fn a_package_without_a_boot_image_is_refused() {
        let package = zip(&[ZipFixture {
            name: "README.txt",
            data: b"hello".to_vec(),
        }]);
        let channel = Channel::new(MemorySource::new(package));
        assert_eq!(
            probe(&channel, false, &mut |_| {}).unwrap_err().to_string(),
            "boot image not found in package"
        );
        let out = temp_path("noboot");
        let mut extractor = ExtractImage::new(&out, |_| {});
        assert_eq!(
            extractor.consume(&channel, "boot").unwrap_err().to_string(),
            "inner image ZIP not found in factory image package"
        );
    }

    #[test]
    fn a_compressed_payload_entry_is_refused() {
        // `payload.bin` stored with method 8 is what a zipped OTA must never look like here.
        let mut package = zip(&[ZipFixture {
            name: "payload.bin",
            data: b"CrAU".to_vec(),
        }]);
        // Patch the local and central method fields to DEFLATED.
        for signature in [LOCAL_SIGNATURE, CENTRAL_SIGNATURE] {
            let bytes = signature.to_le_bytes();
            let mut index = 0;
            while index + 4 <= package.len() {
                if package[index..index + 4] == bytes {
                    let method_at = index + (if signature == LOCAL_SIGNATURE { 8 } else { 10 });
                    package[method_at..method_at + 2].copy_from_slice(&8u16.to_le_bytes());
                }
                index += 1;
            }
        }
        let channel = Channel::new(MemorySource::new(package));
        let out = temp_path("deflatedpayload");
        let mut extractor = ExtractImage::new(&out, |_| {});
        assert_eq!(
            extractor.consume(&channel, "boot").unwrap_err().to_string(),
            "payload.bin is compressed, expected STORED method"
        );
    }
}
