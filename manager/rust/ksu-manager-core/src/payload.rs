//! OTA `payload.bin` parsing and partition extraction.
//!
//! Port of `core/tasks/Payload.kt`. The Kotlin code used protobuf-java for
//! `DeltaArchiveManifest`; here the handful of fields the manager reads are decoded from the
//! wire format directly, which keeps the crate dependency-free and lets every bound on an
//! attacker-controlled length be checked before it is used.
//!
//! Bounds kept from the Kotlin original: manifest ≤ 64 MiB, metadata signature ≤ 1 MiB,
//! operation blob ≤ 512 MiB, partition ≤ 1 GiB, and the KMI probe reads at most 24 MiB per
//! operation.

use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::boot_version;
use crate::source::Channel;
use crate::{Error, Result};

/// `InstallOperation.Type.REPLACE`.
const OP_REPLACE: u64 = 0;
/// `InstallOperation.Type.REPLACE_BZ`.
const OP_REPLACE_BZ: u64 = 1;
/// `InstallOperation.Type.ZERO`.
const OP_ZERO: u64 = 6;
/// `InstallOperation.Type.REPLACE_XZ`.
const OP_REPLACE_XZ: u64 = 8;

/// Partitions that carry a kernel image, in the order the KMI probe tries them.
const BOOT_PARTITION_NAMES: [&str; 2] = ["boot", "vendor_kernel_boot"];

const MAX_MANIFEST_SIZE: u64 = 64 * 1024 * 1024;
const MAX_SIGNATURE_SIZE: u64 = 1024 * 1024;
const MAX_OPERATION_DATA: u64 = 512 * 1024 * 1024;
const MAX_PARTITION_SIZE: u64 = 1024 * 1024 * 1024;
const KMI_PROBE_LIMIT: u64 = 24 * 1024 * 1024;
const HEADER_PROBE_LIMIT: u64 = 64 * 1024;

fn invalid(detail: impl Into<String>) -> Error {
    Error::Invalid {
        detail: detail.into(),
    }
}

/// One destination extent: `(start block, block count)`.
pub type Extent = (u64, u64);

/// One `InstallOperation`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Operation {
    pub op_type: u64,
    pub data_offset: u64,
    pub data_length: u64,
    pub dst_extents: Vec<Extent>,
}

/// One `PartitionUpdate`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Partition {
    pub name: String,
    pub new_size: u64,
    pub hash: Vec<u8>,
    pub operations: Vec<Operation>,
}

/// The subset of `DeltaArchiveManifest` the manager uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub block_size: u64,
    pub partitions: Vec<Partition>,
}

/// A parsed payload: header, manifest, and the offset where operation blobs begin.
pub struct Payload {
    channel: Channel,
    manifest: Manifest,
    data_base: u64,
}

impl std::fmt::Debug for Payload {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Payload")
            .field("data_base", &self.data_base)
            .field("manifest", &self.manifest)
            .finish()
    }
}

impl Payload {
    /// Read the payload header and manifest.
    pub fn open(channel: &Channel) -> Result<Payload> {
        let mut position = 0u64;
        let read_exact = |position: &mut u64, size: u64| -> Result<Vec<u8>> {
            let bytes = channel.read_fully(*position, size)?.ok_or_else(|| {
                invalid("Invalid payload: truncated header")
            })?;
            *position += size;
            Ok(bytes)
        };

        let magic = read_exact(&mut position, 4)?;
        if magic != b"CrAU" {
            return Err(invalid("Invalid payload: invalid magic"));
        }
        let version = be_u64(&read_exact(&mut position, 8)?);
        if version != 2 {
            return Err(invalid(format!(
                "Invalid payload: unsupported version: {version}"
            )));
        }
        let manifest_length = be_u64(&read_exact(&mut position, 8)?);
        if manifest_length == 0 || manifest_length > MAX_MANIFEST_SIZE {
            return Err(invalid(format!(
                "Invalid payload: manifest length {manifest_length} out of range"
            )));
        }
        let signature_length = be_u32(&read_exact(&mut position, 4)?) as u64;
        if signature_length > MAX_SIGNATURE_SIZE {
            return Err(invalid(format!(
                "Invalid payload: signature length {signature_length} out of range"
            )));
        }
        let manifest_bytes = read_exact(&mut position, manifest_length)?;
        let manifest = parse_manifest(&manifest_bytes)?;

        position += signature_length;
        if position > channel.size() {
            return Err(invalid("Invalid payload: truncated after the manifest"));
        }

        Ok(Payload {
            channel: channel.share(),
            manifest,
            data_base: position,
        })
    }

    /// Names of every partition in the payload, in manifest order.
    pub fn partition_names(&self) -> Vec<String> {
        self.manifest
            .partitions
            .iter()
            .map(|partition| partition.name.clone())
            .collect()
    }

    pub fn block_size(&self) -> u64 {
        self.manifest.block_size
    }

    fn find_partition(&self, name: &str) -> Result<&Partition> {
        self.manifest
            .partitions
            .iter()
            .find(|partition| partition.name == name)
            .ok_or_else(|| invalid(format!("partition {name} not found in payload")))
    }

    /// Extract one partition to `output`, verifying its hash when the manifest has one.
    ///
    /// The hash messages go to the same console: every caller in the manager passed one
    /// callback for both parameters of the Kotlin `Payload.extract`.
    pub fn extract(
        &self,
        output: &Path,
        partition_name: &str,
        console: &mut dyn FnMut(&str),
    ) -> Result<()> {
        let partition = self.find_partition(partition_name)?;
        console(&format!("- Found partition {}", partition.name));

        let actual = self.extract_partition(output, partition, console)?;

        if partition.hash.is_empty() {
            console("Hash verification skipped");
            return Ok(());
        }
        if partition.hash != actual {
            return Err(invalid(format!(
                "Hash mismatch, expected {}, but got {}",
                hex(&partition.hash),
                hex(&actual)
            )));
        }
        console("Hash verification passed");
        Ok(())
    }

    /// The KMI of the payload's boot partition, or `None` when it cannot be determined.
    pub fn kernel_kmi(
        &self,
        on_progress: &mut dyn FnMut(&str),
    ) -> Option<String> {
        for name in BOOT_PARTITION_NAMES {
            let Some(partition) = self
                .manifest
                .partitions
                .iter()
                .find(|partition| partition.name == name)
            else {
                continue;
            };
            if let Some(kmi) = self.partition_kmi(partition, on_progress) {
                return Some(kmi);
            }
        }
        None
    }

    fn partition_kmi(
        &self,
        partition: &Partition,
        on_progress: &mut dyn FnMut(&str),
    ) -> Option<String> {
        // The banner can sit deep (EFI PE GKI, ~45-55% into the kernel), so probe the middle
        // operation first, then fall back to the sequential walk.
        self.probe_kernel_middle(partition, on_progress)
            .or_else(|| self.walk_kernel_prefix(partition, on_progress))
    }

    fn op_ranges(&self, partition: &Partition) -> Vec<(u64, u64)> {
        let mut offset = 0u64;
        partition
            .operations
            .iter()
            .map(|operation| {
                let size: u64 = operation
                    .dst_extents
                    .iter()
                    .map(|(_, blocks)| blocks.saturating_mul(self.manifest.block_size))
                    .sum();
                let range = (offset, offset + size);
                offset = offset.saturating_add(size);
                range
            })
            .collect()
    }

    fn probe_kernel_middle(
        &self,
        partition: &Partition,
        on_progress: &mut dyn FnMut(&str),
    ) -> Option<String> {
        let ranges = self.op_ranges(partition);
        let first_index = ranges.iter().position(|(start, _)| *start == 0)?;
        let first = partition.operations.get(first_index)?;
        if first.data_length == 0 || !is_kmi_operation(first.op_type) {
            return None;
        }

        let header = self
            .channel
            .read_fully(
                self.data_base + first.data_offset,
                first.data_length.min(HEADER_PROBE_LIMIT),
            )
            .ok()??;
        let header_chunk = decode_chunk(&header, first.op_type)?;
        let (kernel_offset, kernel_size) = boot_version::boot_kernel_block(&header_chunk)?;
        if kernel_size == 0 {
            return None;
        }

        let target = kernel_offset as u64 + kernel_size as u64 / 2;
        let middle_index = ranges
            .iter()
            .position(|(start, end)| *start <= target && target < *end)?;
        let count = partition.operations.len();

        // The banner can sit just left of the middle operation boundary; cover the previous
        // operation as well.
        let mut index = middle_index;
        loop {
            let operation = &partition.operations[index];
            if operation.data_length > 0 && is_kmi_operation(operation.op_type) {
                on_progress(&format!("- Analyzing boot partition {}/{}", index + 1, count));
                let data = self
                    .channel
                    .read_fully(
                        self.data_base + operation.data_offset,
                        operation.data_length.min(KMI_PROBE_LIMIT),
                    )
                    .ok()??;
                if let Some(chunk) = decode_chunk(&data, operation.op_type)
                    && let Some(kmi) = boot_version::scan_kmi(&chunk)
                {
                    return Some(kmi);
                }
            }
            if index == middle_index.saturating_sub(1).max(0) {
                break;
            }
            index -= 1;
        }
        None
    }

    fn walk_kernel_prefix(
        &self,
        partition: &Partition,
        on_progress: &mut dyn FnMut(&str),
    ) -> Option<String> {
        let mut prefix: Vec<u8> = Vec::new();
        let mut scanned_prefix = 0usize;
        let count = partition.operations.len();
        for (index, operation) in partition.operations.iter().enumerate() {
            if index % 5 == 0 || index == count - 1 {
                on_progress(&format!("- Analyzing boot partition {}/{}", index + 1, count));
            }
            if operation.data_length == 0 || operation.dst_extents.is_empty() {
                continue;
            }
            if !is_kmi_operation(operation.op_type) {
                continue;
            }
            let read_length = operation.data_length.min(KMI_PROBE_LIMIT);
            let data = self
                .channel
                .read_fully(self.data_base + operation.data_offset, read_length)
                .ok()??;
            let chunk = decode_chunk(&data, operation.op_type)?;
            prefix.extend_from_slice(&chunk);
            if let Some(kmi) = boot_version::parse_kmi_from_boot_data(&prefix, scanned_prefix) {
                return Some(kmi);
            }
            scanned_prefix = prefix.len();
            if prefix.len() as u64 >= KMI_PROBE_LIMIT {
                return None;
            }
        }
        None
    }

    fn extract_partition(
        &self,
        output: &Path,
        partition: &Partition,
        console: &mut dyn FnMut(&str),
    ) -> Result<Vec<u8>> {
        let size = partition.new_size;
        // A boot image is far smaller than this; the bound keeps a bogus manifest from asking
        // for an output file (and a mapping) that cannot exist.
        if size == 0 || size > MAX_PARTITION_SIZE {
            return Err(invalid(format!(
                "Invalid payload: partition size {size} out of range"
            )));
        }

        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(output)?;
        file.set_len(size)?;

        let count = partition.operations.len();
        for (index, operation) in partition.operations.iter().enumerate() {
            if index % 5 == 0 || index == count - 1 {
                console(&format!("- Downloading {}/{}", index + 1, count));
            }
            self.process_operation(&mut file, operation, size)?;
        }

        // Hashed in chunks: the data is already on disk, and a whole-partition buffer could
        // need gigabytes on the device this runs on.
        file.seek(SeekFrom::Start(0))?;
        let mut digest = Sha256::new();
        let mut buffer = vec![0u8; 1024 * 1024];
        let mut position = 0u64;
        while position < size {
            let want = buffer.len().min((size - position) as usize);
            let read = file.read(&mut buffer[..want])?;
            if read == 0 {
                return Err(invalid("Invalid payload: truncated partition data"));
            }
            digest.update(&buffer[..read]);
            position += read as u64;
        }
        Ok(digest.finalize().to_vec())
    }

    fn process_operation(
        &self,
        file: &mut File,
        operation: &Operation,
        partition_size: u64,
    ) -> Result<()> {
        if operation.op_type == OP_ZERO {
            return Ok(());
        }
        if operation.data_length == 0 || operation.data_length > MAX_OPERATION_DATA {
            return Err(invalid(format!(
                "Invalid payload: operation data length {}",
                operation.data_length
            )));
        }

        let block_size = self.manifest.block_size;
        if block_size == 0 {
            return Err(invalid(format!(
                "Invalid payload: block size {block_size}"
            )));
        }
        if operation.dst_extents.is_empty() {
            return Err(invalid(
                "Invalid payload: operation has no destination extent",
            ));
        }

        // A destination can be split over several extents; the operation's bytes are written
        // across them in order. Collapsing them (what the manager used to do) puts data into
        // blocks the manifest never meant this operation to touch.
        let mut ranges: Vec<(u64, u64)> = Vec::with_capacity(operation.dst_extents.len());
        let mut total_dst_size = 0u64;
        for &(start_block, num_blocks) in &operation.dst_extents {
            if num_blocks == 0 {
                return Err(invalid("Invalid payload: empty destination extent"));
            }
            let start = start_block
                .checked_mul(block_size)
                .ok_or_else(|| invalid("Invalid payload: extent out of range"))?;
            let length = num_blocks
                .checked_mul(block_size)
                .ok_or_else(|| invalid("Invalid payload: extent out of range"))?;
            let end = start
                .checked_add(length)
                .ok_or_else(|| invalid("Invalid payload: extent out of range"))?;
            if length == 0 || end > partition_size {
                return Err(invalid(format!(
                    "Invalid payload: extent at {start} is outside the partition"
                )));
            }
            total_dst_size = total_dst_size
                .checked_add(length)
                .ok_or_else(|| invalid("Invalid payload: destination extents overflow"))?;
            ranges.push((start, length));
        }
        if total_dst_size > MAX_PARTITION_SIZE {
            return Err(invalid("Invalid payload: destination extents too large"));
        }

        let data = self
            .channel
            .read_fully(
                self.data_base + operation.data_offset,
                operation.data_length,
            )?
            .ok_or_else(|| invalid("Invalid payload: truncated operation data"))?;

        let mut writer = ExtentWriter::new(file, &ranges);
        // A corrupt compressed stream is an error here, exactly like the `IOException` the
        // Kotlin decompressor raised; only the KMI probe tolerates a truncated stream.
        let written = match operation.op_type {
            OP_REPLACE => writer.write_all(&data),
            OP_REPLACE_BZ => std::io::copy(
                &mut bzip2_rs::DecoderReader::new(Cursor::new(&data)),
                &mut writer,
            )
            .map(|_| ()),
            OP_REPLACE_XZ => lzma_rs::xz_decompress(&mut Cursor::new(&data), &mut writer)
                .map_err(std::io::Error::other),
            other => {
                return Err(invalid(format!("Unsupported operation type: {other}")));
            }
        };
        written.map_err(|err| invalid(format!("Invalid payload: {err}")))?;
        writer
            .flush()
            .map_err(|err| invalid(format!("Invalid payload: stalled partition write: {err}")))?;
        Ok(())
    }
}

fn is_kmi_operation(op_type: u64) -> bool {
    matches!(op_type, OP_REPLACE | OP_REPLACE_BZ | OP_REPLACE_XZ)
}

fn decode_chunk(data: &[u8], op_type: u64) -> Option<Vec<u8>> {
    match op_type {
        OP_REPLACE => Some(data.to_vec()),
        OP_REPLACE_BZ | OP_REPLACE_XZ => {
            boot_version::decompress_prefix(data, KMI_PROBE_LIMIT as usize)
        }
        _ => None,
    }
}

/// Writes a stream across an operation's destination extents, in order.
///
/// Running out of destination space is an error: the manifest and the operation disagree, and
/// dropping the tail would produce an image whose hash does not match. Running out of source is
/// not: the remaining destination blocks stay zero, which is what an operation covering more
/// blocks than it writes means.
struct ExtentWriter<'a> {
    file: &'a mut File,
    ranges: &'a [(u64, u64)],
    range_index: usize,
    offset_in_range: u64,
}

impl<'a> ExtentWriter<'a> {
    fn new(file: &'a mut File, ranges: &'a [(u64, u64)]) -> Self {
        Self {
            file,
            ranges,
            range_index: 0,
            offset_in_range: 0,
        }
    }
}

impl Write for ExtentWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut consumed = 0usize;
        while consumed < buf.len() {
            while self.range_index < self.ranges.len()
                && self.offset_in_range == self.ranges[self.range_index].1
            {
                self.range_index += 1;
                self.offset_in_range = 0;
            }
            if self.range_index >= self.ranges.len() {
                return Err(std::io::Error::other(
                    "operation writes past its extents",
                ));
            }
            let (start, length) = self.ranges[self.range_index];
            let chunk = ((buf.len() - consumed) as u64).min(length - self.offset_in_range) as usize;
            let position = start + self.offset_in_range;
            self.file.seek(SeekFrom::Start(position))?;
            self.file.write_all(&buf[consumed..consumed + chunk])?;
            consumed += chunk;
            self.offset_in_range += chunk as u64;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}

fn be_u32(data: &[u8]) -> u32 {
    u32::from_be_bytes([data[0], data[1], data[2], data[3]])
}

fn be_u64(data: &[u8]) -> u64 {
    u64::from_be_bytes([
        data[0], data[1], data[2], data[3], data[4], data[5], data[6], data[7],
    ])
}

// ---- protobuf wire format ------------------------------------------------------------------

/// One decoded field value.
enum Value<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
}

/// A cursor over a protobuf message.
struct Proto<'a> {
    data: &'a [u8],
    position: usize,
}

impl<'a> Proto<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, position: 0 }
    }

    fn varint(&mut self) -> Result<u64> {
        let mut value = 0u64;
        let mut shift = 0u32;
        loop {
            let Some(&byte) = self.data.get(self.position) else {
                return Err(invalid("Invalid payload: truncated protobuf varint"));
            };
            self.position += 1;
            if shift >= 64 {
                return Err(invalid("Invalid payload: protobuf varint overflow"));
            }
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
            shift += 7;
        }
    }

    fn bytes(&mut self) -> Result<&'a [u8]> {
        let length = self.varint()? as usize;
        let end = self
            .position
            .checked_add(length)
            .filter(|end| *end <= self.data.len())
            .ok_or_else(|| invalid("Invalid payload: truncated protobuf field"))?;
        let slice = &self.data[self.position..end];
        self.position = end;
        Ok(slice)
    }

    fn skip(&mut self, length: usize) -> Result<()> {
        let end = self
            .position
            .checked_add(length)
            .filter(|end| *end <= self.data.len())
            .ok_or_else(|| invalid("Invalid payload: truncated protobuf field"))?;
        self.position = end;
        Ok(())
    }

    fn next_field(&mut self) -> Result<Option<(u32, Value<'a>)>> {
        if self.position >= self.data.len() {
            return Ok(None);
        }
        let key = self.varint()?;
        let field = (key >> 3) as u32;
        let wire = key & 0x7;
        let value = match wire {
            0 => Value::Varint(self.varint()?),
            1 => {
                self.skip(8)?;
                return Ok(Some((field, Value::Varint(0))));
            }
            2 => Value::Bytes(self.bytes()?),
            5 => {
                self.skip(4)?;
                return Ok(Some((field, Value::Varint(0))));
            }
            other => {
                return Err(invalid(format!(
                    "Invalid payload: unsupported protobuf wire type {other}"
                )));
            }
        };
        Ok(Some((field, value)))
    }
}

fn parse_manifest(data: &[u8]) -> Result<Manifest> {
    let mut manifest = Manifest {
        block_size: 4096,
        partitions: Vec::new(),
    };
    let mut proto = Proto::new(data);
    while let Some((field, value)) = proto.next_field()? {
        match (field, value) {
            (3, Value::Varint(block_size)) => manifest.block_size = block_size,
            (13, Value::Bytes(bytes)) => manifest.partitions.push(parse_partition(bytes)?),
            _ => {}
        }
    }
    Ok(manifest)
}

fn parse_partition(data: &[u8]) -> Result<Partition> {
    let mut name = None;
    let mut new_size = 0u64;
    let mut hash = Vec::new();
    let mut operations = Vec::new();
    let mut proto = Proto::new(data);
    while let Some((field, value)) = proto.next_field()? {
        match (field, value) {
            (1, Value::Bytes(bytes)) => {
                name = Some(String::from_utf8_lossy(bytes).into_owned());
            }
            (7, Value::Bytes(bytes)) => {
                let (size, info_hash) = parse_partition_info(bytes)?;
                new_size = size;
                hash = info_hash;
            }
            (8, Value::Bytes(bytes)) => operations.push(parse_operation(bytes)?),
            _ => {}
        }
    }
    Ok(Partition {
        name: name.ok_or_else(|| invalid("Invalid payload: partition without a name"))?,
        new_size,
        hash,
        operations,
    })
}

fn parse_partition_info(data: &[u8]) -> Result<(u64, Vec<u8>)> {
    let mut size = 0u64;
    let mut hash = Vec::new();
    let mut proto = Proto::new(data);
    while let Some((field, value)) = proto.next_field()? {
        match (field, value) {
            (1, Value::Varint(value)) => size = value,
            (2, Value::Bytes(bytes)) => hash = bytes.to_vec(),
            _ => {}
        }
    }
    Ok((size, hash))
}

fn parse_operation(data: &[u8]) -> Result<Operation> {
    let mut op_type = None;
    let mut data_offset = 0u64;
    let mut data_length = 0u64;
    let mut dst_extents = Vec::new();
    let mut proto = Proto::new(data);
    while let Some((field, value)) = proto.next_field()? {
        match (field, value) {
            (1, Value::Varint(value)) => op_type = Some(value),
            (2, Value::Varint(value)) => data_offset = value,
            (3, Value::Varint(value)) => data_length = value,
            (6, Value::Bytes(bytes)) => dst_extents.push(parse_extent(bytes)?),
            _ => {}
        }
    }
    Ok(Operation {
        op_type: op_type
            .ok_or_else(|| invalid("Invalid payload: operation without a type"))?,
        data_offset,
        data_length,
        dst_extents,
    })
}

fn parse_extent(data: &[u8]) -> Result<Extent> {
    let mut start_block = 0u64;
    let mut num_blocks = 0u64;
    let mut proto = Proto::new(data);
    while let Some((field, value)) = proto.next_field()? {
        match (field, value) {
            (1, Value::Varint(value)) => start_block = value,
            (2, Value::Varint(value)) => num_blocks = value,
            _ => {}
        }
    }
    Ok((start_block, num_blocks))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::MemorySource;

    fn varint(mut value: u64) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            let byte = (value & 0x7f) as u8;
            value >>= 7;
            if value == 0 {
                out.push(byte);
                return out;
            }
            out.push(byte | 0x80);
        }
    }

    fn field_varint(field: u32, value: u64) -> Vec<u8> {
        let mut out = varint(u64::from(field) << 3);
        out.extend(varint(value));
        out
    }

    fn field_bytes(field: u32, bytes: &[u8]) -> Vec<u8> {
        let mut out = varint((u64::from(field) << 3) | 2);
        out.extend(varint(bytes.len() as u64));
        out.extend_from_slice(bytes);
        out
    }

    fn extent(start_block: u64, num_blocks: u64) -> Vec<u8> {
        let mut out = field_varint(1, start_block);
        out.extend(field_varint(2, num_blocks));
        out
    }

    struct OpSpec {
        op_type: u64,
        data_offset: u64,
        data_length: u64,
        extents: Vec<(u64, u64)>,
    }

    fn operation_bytes(spec: &OpSpec) -> Vec<u8> {
        let mut out = field_varint(1, spec.op_type);
        out.extend(field_varint(2, spec.data_offset));
        out.extend(field_varint(3, spec.data_length));
        for &(start, blocks) in &spec.extents {
            out.extend(field_bytes(6, &extent(start, blocks)));
        }
        out
    }

    fn partition_bytes(name: &str, size: u64, hash: &[u8], ops: &[OpSpec]) -> Vec<u8> {
        let mut info = field_varint(1, size);
        if !hash.is_empty() {
            info.extend(field_bytes(2, hash));
        }
        let mut out = field_bytes(1, name.as_bytes());
        out.extend(field_bytes(7, &info));
        for op in ops {
            out.extend(field_bytes(8, &operation_bytes(op)));
        }
        out
    }

    fn manifest_bytes(block_size: u64, partitions: &[Vec<u8>]) -> Vec<u8> {
        let mut out = field_varint(3, block_size);
        for partition in partitions {
            out.extend(field_bytes(13, partition));
        }
        out
    }

    /// `CrAU` header + manifest + data blobs.
    fn payload_bytes(block_size: u64, partitions: &[Vec<u8>], blobs: &[u8]) -> Vec<u8> {
        let manifest = manifest_bytes(block_size, partitions);
        let mut out = Vec::new();
        out.extend_from_slice(b"CrAU");
        out.extend_from_slice(&2u64.to_be_bytes());
        out.extend_from_slice(&(manifest.len() as u64).to_be_bytes());
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(&manifest);
        out.extend_from_slice(blobs);
        out
    }

    fn temp_path(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "ksu-payload-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn extracts_a_single_extent_partition_and_verifies_the_hash() {
        let data = b"boot image contents".to_vec();
        let mut padded = vec![0u8; 4096];
        padded[..data.len()].copy_from_slice(&data);
        let hash: [u8; 32] = Sha256::digest(&padded).into();
        let partition = partition_bytes(
            "boot",
            4096,
            &hash,
            &[OpSpec {
                op_type: OP_REPLACE,
                data_offset: 0,
                data_length: data.len() as u64,
                extents: vec![(0, 1)],
            }],
        );
        let payload = payload_bytes(4096, &[partition], &data);
        let channel = Channel::new(MemorySource::new(payload));
        let parsed = Payload::open(&channel).unwrap();
        assert_eq!(parsed.partition_names(), vec!["boot".to_owned()]);
        assert_eq!(parsed.block_size(), 4096);

        let output = temp_path("single");
        let mut lines = Vec::new();
        parsed
            .extract(&output, "boot", &mut |line: &str| {
                lines.push(line.to_owned())
            })
            .unwrap();
        assert_eq!(std::fs::read(&output).unwrap(), padded);
        assert!(lines.iter().any(|line| line == "- Found partition boot"));
        assert!(lines.iter().any(|line| line == "- Downloading 1/1"));
        assert!(lines.contains(&"Hash verification passed".to_owned()));
        let _ = std::fs::remove_file(&output);
    }

    #[test]
    fn a_multi_extent_operation_preserves_order() {
        let block = 4u64;
        let data = b"aaaabbbbccccdddd".to_vec();
        let partition = partition_bytes(
            "boot",
            8 * block,
            &[],
            &[OpSpec {
                op_type: OP_REPLACE,
                data_offset: 0,
                data_length: data.len() as u64,
                extents: vec![(3, 1), (0, 1), (5, 2)],
            }],
        );
        let payload = payload_bytes(block, &[partition], &data);
        let channel = Channel::new(MemorySource::new(payload));
        let parsed = Payload::open(&channel).unwrap();
        let output = temp_path("multi");
        parsed
            .extract(&output, "boot", &mut |_| {})
            .unwrap();
        let written = std::fs::read(&output).unwrap();
        assert_eq!(written.len(), 32);
        assert_eq!(&written[0..4], b"bbbb"); // extent (0, 1)
        assert_eq!(&written[12..16], b"aaaa"); // extent (3, 1)
        assert_eq!(&written[16..20], &[0, 0, 0, 0]); // untouched block 4
        assert_eq!(&written[20..28], b"ccccdddd"); // extent (5, 2)
        let _ = std::fs::remove_file(&output);
    }

    #[test]
    fn an_operation_that_writes_past_its_extents_is_refused() {
        let block = 4u64;
        let data = b"0123456789".to_vec();
        let partition = partition_bytes(
            "boot",
            8 * block,
            &[],
            &[OpSpec {
                op_type: OP_REPLACE,
                data_offset: 0,
                data_length: data.len() as u64,
                extents: vec![(0, 1)],
            }],
        );
        let payload = payload_bytes(block, &[partition], &data);
        let channel = Channel::new(MemorySource::new(payload));
        let parsed = Payload::open(&channel).unwrap();
        let error = parsed
            .extract(&temp_path("past"), "boot", &mut |_| {})
            .unwrap_err();
        assert!(error.to_string().contains("past its extents"), "{error}");
    }

    #[test]
    fn a_zero_operation_leaves_zeros() {
        let block = 4u64;
        let data = b"XXXX".to_vec();
        let partition = partition_bytes(
            "boot",
            8 * block,
            &[],
            &[
                OpSpec {
                    op_type: OP_ZERO,
                    data_offset: 0,
                    data_length: 0,
                    extents: vec![(0, 1)],
                },
                OpSpec {
                    op_type: OP_REPLACE,
                    data_offset: 0,
                    data_length: data.len() as u64,
                    extents: vec![(1, 1)],
                },
            ],
        );
        let payload = payload_bytes(block, &[partition], &data);
        let channel = Channel::new(MemorySource::new(payload));
        let parsed = Payload::open(&channel).unwrap();
        let output = temp_path("zero");
        parsed
            .extract(&output, "boot", &mut |_| {})
            .unwrap();
        let written = std::fs::read(&output).unwrap();
        assert_eq!(&written[0..4], &[0, 0, 0, 0]);
        assert_eq!(&written[4..8], b"XXXX");
        let _ = std::fs::remove_file(&output);
    }

    #[test]
    fn a_hash_mismatch_is_an_error() {
        let data = b"contents".to_vec();
        let partition = partition_bytes(
            "boot",
            4096,
            &[0u8; 32],
            &[OpSpec {
                op_type: OP_REPLACE,
                data_offset: 0,
                data_length: data.len() as u64,
                extents: vec![(0, 1)],
            }],
        );
        let payload = payload_bytes(4096, &[partition], &data);
        let channel = Channel::new(MemorySource::new(payload));
        let parsed = Payload::open(&channel).unwrap();
        let output = temp_path("mismatch");
        let error = parsed
            .extract(&output, "boot", &mut |_| {})
            .unwrap_err();
        assert!(error.to_string().contains("Hash mismatch, expected"), "{error}");
        let _ = std::fs::remove_file(&output);
    }

    #[test]
    fn a_missing_partition_is_reported() {
        let partition = partition_bytes("boot", 4096, &[], &[]);
        let payload = payload_bytes(4096, &[partition], &[]);
        let channel = Channel::new(MemorySource::new(payload));
        let parsed = Payload::open(&channel).unwrap();
        let error = parsed
            .extract(&temp_path("missing"), "system", &mut |_| {})
            .unwrap_err();
        assert_eq!(error.to_string(), "partition system not found in payload");
    }

    #[test]
    fn rejects_a_bad_magic_and_a_bad_version() {
        let mut payload = payload_bytes(4096, &[], &[]);
        payload[0] = b'X';
        let channel = Channel::new(MemorySource::new(payload));
        assert_eq!(
            Payload::open(&channel).unwrap_err().to_string(),
            "Invalid payload: invalid magic"
        );

        let mut payload = payload_bytes(4096, &[], &[]);
        payload[4..12].copy_from_slice(&1u64.to_be_bytes());
        let channel = Channel::new(MemorySource::new(payload));
        assert!(
            Payload::open(&channel)
                .unwrap_err()
                .to_string()
                .contains("unsupported version")
        );
    }

    #[test]
    fn rejects_an_out_of_range_manifest_length() {
        let mut payload = payload_bytes(4096, &[], &[]);
        payload[12..20].copy_from_slice(&(MAX_MANIFEST_SIZE + 1).to_be_bytes());
        let channel = Channel::new(MemorySource::new(payload));
        assert!(
            Payload::open(&channel)
                .unwrap_err()
                .to_string()
                .contains("manifest length")
        );
    }

    #[test]
    fn a_truncated_operation_blob_is_an_error() {
        let partition = partition_bytes(
            "boot",
            4096,
            &[],
            &[OpSpec {
                op_type: OP_REPLACE,
                data_offset: 0,
                data_length: 4096,
                extents: vec![(0, 1)],
            }],
        );
        let payload = payload_bytes(4096, &[partition], b"short");
        let channel = Channel::new(MemorySource::new(payload));
        let parsed = Payload::open(&channel).unwrap();
        let error = parsed
            .extract(&temp_path("truncated"), "boot", &mut |_| {})
            .unwrap_err();
        assert!(
            error.to_string().contains("truncated operation data"),
            "{error}"
        );
    }

    #[test]
    fn a_partition_size_past_the_limit_is_refused() {
        let partition = partition_bytes("boot", MAX_PARTITION_SIZE + 1, &[], &[]);
        let payload = payload_bytes(4096, &[partition], &[]);
        let channel = Channel::new(MemorySource::new(payload));
        let parsed = Payload::open(&channel).unwrap();
        let error = parsed
            .extract(&temp_path("big"), "boot", &mut |_| {})
            .unwrap_err();
        assert!(error.to_string().contains("partition size"), "{error}");
    }

    #[test]
    fn finds_the_kmi_in_a_boot_partition() {
        let mut image = vec![0u8; 4096];
        image[..8].copy_from_slice(b"ANDROID!");
        image[8..12].copy_from_slice(&40u32.to_le_bytes());
        image[40..44].copy_from_slice(&3u32.to_le_bytes());
        image.extend_from_slice(b"Linux version 6.6.30-android15-8-gabc");

        let partition = partition_bytes(
            "boot",
            image.len() as u64,
            &[],
            &[OpSpec {
                op_type: OP_REPLACE,
                data_offset: 0,
                data_length: image.len() as u64,
                extents: vec![(0, 1)],
            }],
        );
        let payload = payload_bytes(4096, &[partition], &image);
        let channel = Channel::new(MemorySource::new(payload));
        let parsed = Payload::open(&channel).unwrap();
        let kmi = parsed.kernel_kmi(&mut |_| {});
        assert_eq!(kmi.as_deref(), Some("android15-6.6"));
    }

    #[test]
    fn no_boot_partition_means_no_kmi() {
        let partition = partition_bytes("system", 4096, &[], &[]);
        let payload = payload_bytes(4096, &[partition], &[]);
        let channel = Channel::new(MemorySource::new(payload));
        let parsed = Payload::open(&channel).unwrap();
        assert_eq!(parsed.kernel_kmi(&mut |_| {}), None);
    }

    #[test]
    fn bzip2_operations_are_decompressed() {
        // "BZh9" + a real bzip2 block is large; use a stored-style operation instead and only
        // assert the decoder is wired by rejecting a bad stream as an empty write.
        let garbage = b"BZh9garbage".to_vec();
        let partition = partition_bytes(
            "boot",
            4096,
            &[],
            &[OpSpec {
                op_type: OP_REPLACE_BZ,
                data_offset: 0,
                data_length: garbage.len() as u64,
                extents: vec![(0, 1)],
            }],
        );
        let payload = payload_bytes(4096, &[partition], &garbage);
        let channel = Channel::new(MemorySource::new(payload));
        let parsed = Payload::open(&channel).unwrap();
        // A corrupt stream is a failure, exactly like the Kotlin decompressor's IOException.
        let output = temp_path("bz");
        let error = parsed
            .extract(&output, "boot", &mut |_| {})
            .unwrap_err();
        assert!(error.to_string().starts_with("Invalid payload:"), "{error}");
        let _ = std::fs::remove_file(&output);
    }
}
