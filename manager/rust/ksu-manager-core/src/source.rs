//! Range-readable byte sources and the cached channel built on top of them.
//!
//! This is the Rust counterpart of `core/utils/DataSourceChannel.kt`: the same seekable view,
//! the same slice semantics, and the same read-ahead heuristic (a 1 MiB cache for sequential
//! reads, 16 KiB for random ones). Keeping the heuristic matters for the remote case, where every
//! miss is an HTTP Range request against a mirror.
//!
//! The Kotlin class hard-codes OkHttp and `FileChannel`; here the storage is a [`Source`], so the
//! same channel works for a local file, an in-memory test fixture and HTTP ([`crate::http`]).
//!
//! A `Channel` is not `Sync`: the cache is a `RefCell`, because a flash is one linear job on one
//! thread. That keeps every read method `&self`, exactly like the Kotlin class.

use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex};

use crate::{Error, Result};

/// A random-access byte stream.
pub trait Source: Send + Sync {
    /// Total length in bytes.
    fn size(&self) -> u64;

    /// Read up to `buf.len()` bytes at `position`, returning the count read (0 at EOF).
    ///
    /// Implementations may return short; callers that need an exact length loop.
    fn read_at(&self, position: u64, buf: &mut [u8]) -> Result<usize>;

    /// A bounded reader over `[position, position + length)`.
    ///
    /// A local implementation can hand back [`range_reader`], which pages through
    /// [`Source::read_at`]; an HTTP source overrides it so one range request streams its whole
    /// body instead of one request per `read` call.
    fn open_range(&self, position: u64, length: u64) -> Result<Box<dyn Read + Send + '_>>;
}

/// A reader that pages through [`Source::read_at`] over `[position, position + length)`.
pub fn range_reader<'a>(
    source: &'a dyn Source,
    position: u64,
    length: u64,
) -> Box<dyn Read + Send + 'a> {
    Box::new(ReadAtRange {
        source,
        position,
        remaining: length,
    })
}

struct ReadAtRange<'a> {
    source: &'a dyn Source,
    position: u64,
    remaining: u64,
}

impl Read for ReadAtRange<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.remaining == 0 || buf.is_empty() {
            return Ok(0);
        }
        let want = buf.len().min(self.remaining.min(usize::MAX as u64) as usize);
        let read = self
            .source
            .read_at(self.position, &mut buf[..want])
            .map_err(io::Error::other)?;
        self.position += read as u64;
        self.remaining -= read as u64;
        Ok(read)
    }
}

/// A source backed by a local file.
pub struct FileSource {
    file: Mutex<File>,
    size: u64,
}

impl FileSource {
    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Self> {
        let file = File::open(path)?;
        let size = file.metadata()?.len();
        Ok(Self {
            file: Mutex::new(file),
            size,
        })
    }
}

impl Source for FileSource {
    fn size(&self) -> u64 {
        self.size
    }

    fn read_at(&self, position: u64, buf: &mut [u8]) -> Result<usize> {
        if position >= self.size || buf.is_empty() {
            return Ok(0);
        }
        let mut file = self
            .file
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        file.seek(SeekFrom::Start(position))?;
        let want = buf.len().min((self.size - position) as usize);
        Ok(file.read(&mut buf[..want])?)
    }

    fn open_range(&self, position: u64, length: u64) -> Result<Box<dyn Read + Send + '_>> {
        // `self` is `Sized` here, so it can be viewed as the trait object.
        Ok(range_reader(self, position, length))
    }
}

/// A source over an in-memory buffer.
#[derive(Clone)]
pub struct MemorySource {
    data: Arc<Vec<u8>>,
}

impl MemorySource {
    pub fn new(data: impl Into<Vec<u8>>) -> Self {
        Self {
            data: Arc::new(data.into()),
        }
    }
}

impl Source for MemorySource {
    fn size(&self) -> u64 {
        self.data.len() as u64
    }

    fn read_at(&self, position: u64, buf: &mut [u8]) -> Result<usize> {
        if position >= self.size() || buf.is_empty() {
            return Ok(0);
        }
        let start = position as usize;
        let end = (start + buf.len()).min(self.data.len());
        let count = end - start;
        buf[..count].copy_from_slice(&self.data[start..end]);
        Ok(count)
    }

    fn open_range(&self, position: u64, length: u64) -> Result<Box<dyn Read + Send + '_>> {
        Ok(range_reader(self, position, length))
    }
}

/// Read-ahead size used when the caller is streaming forwards.
const SEQ_READ_CACHE_SIZE: usize = 1024 * 1024;
/// Read-ahead size used when the caller jumps around the file.
const RANDOM_READ_CACHE_SIZE: usize = 16 * 1024;
/// A request this large is treated as sequential.
const SEQ_READ_THRESHOLD: usize = 1024;
/// Above this, reads bypass the cache entirely instead of copying twice.
const DIRECT_READ_THRESHOLD: usize = 512 * 1024;

/// A seekable, cached, read-only view of a [`Source`], matching `DataSourceChannel`.
pub struct Channel {
    source: Arc<dyn Source>,
    /// Offset of this view inside the source (non-zero for a slice).
    start_offset: u64,
    /// Length of this view.
    total_size: u64,
    /// Length of the whole source, needed to validate `Content-Range`.
    source_size: u64,
    position: u64,
    /// `(start offset in this view, bytes)`.
    cache: RefCell<Option<(u64, Vec<u8>)>>,
}

impl Channel {
    pub fn new<S: Source + 'static>(source: S) -> Self {
        let size = source.size();
        Self::from_source(Arc::new(source), 0, size, size)
    }

    pub fn from_source(
        source: Arc<dyn Source>,
        start_offset: u64,
        total_size: u64,
        source_size: u64,
    ) -> Self {
        Self {
            source,
            start_offset,
            total_size,
            source_size,
            position: 0,
            cache: RefCell::new(None),
        }
    }

    /// Length of this view.
    pub fn size(&self) -> u64 {
        self.total_size
    }

    pub fn position(&self) -> u64 {
        self.position
    }

    /// Absolute length of the backing source, used by range checks.
    pub fn source_size(&self) -> u64 {
        self.source_size
    }

    pub fn seek(&mut self, position: u64) -> Result<()> {
        if position > self.total_size {
            return Err(Error::Invalid {
                detail: format!("Position out of bounds: {position}"),
            });
        }
        self.position = position;
        Ok(())
    }

    /// A view over `[offset, offset + slice_size)`, sharing the backing source.
    pub fn slice(&self, offset: u64, slice_size: u64) -> Result<Channel> {
        if slice_size == 0 || offset > self.total_size || slice_size > self.total_size - offset {
            return Err(Error::Invalid {
                detail: "Invalid slice parameters".to_owned(),
            });
        }
        if offset == 0 && slice_size == self.total_size {
            return Ok(self.share());
        }
        Ok(Channel {
            source: Arc::clone(&self.source),
            start_offset: self.start_offset + offset,
            total_size: slice_size,
            source_size: self.source_size,
            position: 0,
            cache: RefCell::new(None),
        })
    }

    /// A cache-free copy of this view; a fresh cache is what a slice gets too.
    pub(crate) fn share(&self) -> Channel {
        Channel {
            source: Arc::clone(&self.source),
            start_offset: self.start_offset,
            total_size: self.total_size,
            source_size: self.source_size,
            position: 0,
            cache: RefCell::new(None),
        }
    }

    /// Sequential read from the current position, advancing it.
    pub fn read(&mut self, dst: &mut [u8]) -> Result<usize> {
        let read = self.read_at(self.position, dst)?;
        self.position += read as u64;
        Ok(read)
    }

    /// Read at an explicit position, using the read-ahead cache.
    ///
    /// Returns 0 when `position` is at or past the end, mirroring a `SeekableByteChannel`.
    pub fn read_at(&self, position: u64, dst: &mut [u8]) -> Result<usize> {
        if dst.is_empty() || position >= self.total_size {
            return Ok(0);
        }
        let request = dst.len().min((self.total_size - position) as usize);
        let dst = &mut dst[..request];

        if request > DIRECT_READ_THRESHOLD {
            return self.large_read(position, dst);
        }

        let mut total = 0usize;
        let mut current = position;
        if self.cache_hit(current, 1) {
            let read = self.read_from_cache(current, &mut dst[total..]);
            total += read;
            current += read as u64;
        }

        if total < dst.len() && current < self.total_size {
            self.load_cache(current, request)?;
            let read = if self.cache_hit(current, dst.len() - total) {
                self.read_from_cache(current, &mut dst[total..])
            } else {
                self.read_direct(current, &mut dst[total..])?
            };
            total += read;
        }
        Ok(total)
    }

    /// Read exactly `length` bytes at `position`.
    ///
    /// `Ok(None)` is the Kotlin `null`: the range is not fully readable. A short `read` is
    /// retried, because a remote range body can end early.
    pub fn read_fully(&self, position: u64, length: u64) -> Result<Option<Vec<u8>>> {
        if length > i32::MAX as u64 {
            return Ok(None);
        }
        if length == 0 {
            return Ok(Some(Vec::new()));
        }
        if position > self.total_size || length > self.total_size - position {
            return Ok(None);
        }
        let mut buffer = vec![0u8; length as usize];
        let mut current = position;
        let mut filled = 0usize;
        while filled < buffer.len() {
            let read = self.read_at(current, &mut buffer[filled..])?;
            if read == 0 {
                return Ok(None);
            }
            current += read as u64;
            filled += read;
        }
        Ok(Some(buffer))
    }

    /// A bounded reader over `[position, position + length)`.
    pub fn stream_read(&self, position: u64, length: u64) -> Result<Box<dyn Read + Send + '_>> {
        if position >= self.total_size || length == 0 {
            return Ok(Box::new(io::empty()));
        }
        let read_length = length.min(self.total_size - position);
        self.source
            .open_range(self.start_offset + position, read_length)
    }

    fn large_read(&self, position: u64, dst: &mut [u8]) -> Result<usize> {
        let mut total = 0usize;
        let mut current = position;
        if self.cache_hit(current, 1) {
            total = self.read_from_cache(current, dst);
            current += total as u64;
        }
        if total < dst.len() && current < self.total_size {
            total += self.read_direct(current, &mut dst[total..])?;
        }
        Ok(total)
    }

    fn load_cache(&self, request_position: u64, request_size: usize) -> Result<()> {
        let last_cache_end = self
            .cache
            .borrow()
            .as_ref()
            .map(|(start, cache)| start + cache.len() as u64);
        let sequential = request_size > SEQ_READ_THRESHOLD
            || last_cache_end.is_some_and(|end| end == request_position);
        let size = if sequential {
            SEQ_READ_CACHE_SIZE
        } else {
            RANDOM_READ_CACHE_SIZE
        };
        let start = if sequential {
            request_position
        } else {
            request_position.saturating_sub(size as u64 / 2)
        };
        self.load_cache_at(start, size)
    }

    fn load_cache_at(&self, cache_start: u64, cache_size: usize) -> Result<()> {
        let max_end = (cache_start + cache_size as u64).min(self.total_size);
        let start = max_end.saturating_sub(cache_size as u64);
        let length = (max_end - start) as usize;
        let mut buffer = vec![0u8; length];
        let read = self.read_direct(start, &mut buffer)?;
        if read != length {
            return Err(Error::Invalid {
                detail: "Failed to fill cache.".to_owned(),
            });
        }
        *self.cache.borrow_mut() = Some((start, buffer));
        Ok(())
    }

    fn cache_hit(&self, position: u64, bytes_to_read: usize) -> bool {
        let cache = self.cache.borrow();
        let Some((cache_start, cache)) = cache.as_ref() else {
            return false;
        };
        let cache_end = cache_start + cache.len() as u64;
        let read_end = (position + bytes_to_read as u64).min(self.total_size);
        position >= *cache_start && read_end <= cache_end
    }

    fn read_from_cache(&self, position: u64, dst: &mut [u8]) -> usize {
        let cache = self.cache.borrow();
        let Some((cache_start, cache)) = cache.as_ref() else {
            return 0;
        };
        let relative = (position - cache_start) as usize;
        let available = dst.len().min(cache.len() - relative);
        dst[..available].copy_from_slice(&cache[relative..relative + available]);
        available
    }

    fn read_direct(&self, position: u64, dst: &mut [u8]) -> Result<usize> {
        let mut reader = self.stream_read(position, dst.len() as u64)?;
        let mut total = 0usize;
        while total < dst.len() {
            let read = reader.read(&mut dst[total..])?;
            if read == 0 {
                break;
            }
            total += read;
        }
        Ok(total)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use super::*;

    /// Counts reads so a test can tell a cache hit from another fetch.
    struct CountingSource {
        data: Vec<u8>,
        reads: AtomicUsize,
    }

    impl CountingSource {
        fn new(data: Vec<u8>) -> Arc<Self> {
            Arc::new(Self {
                data,
                reads: AtomicUsize::new(0),
            })
        }
    }

    impl Source for CountingSource {
        fn size(&self) -> u64 {
            self.data.len() as u64
        }

        fn read_at(&self, position: u64, buf: &mut [u8]) -> Result<usize> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            if position >= self.data.len() as u64 {
                return Ok(0);
            }
            let start = position as usize;
            let end = (start + buf.len()).min(self.data.len());
            let count = end - start;
            buf[..count].copy_from_slice(&self.data[start..end]);
            Ok(count)
        }

        fn open_range(&self, position: u64, length: u64) -> Result<Box<dyn Read + Send + '_>> {
            Ok(range_reader(self, position, length))
        }
    }

    fn pattern(length: usize) -> Vec<u8> {
        (0..length).map(|index| (index % 251) as u8).collect()
    }

    #[test]
    fn reads_across_the_cache_boundary() {
        let data = pattern(100_000);
        let channel = Channel::new(MemorySource::new(data.clone()));
        let mut buffer = vec![0u8; 40_000];
        let first = channel.read_at(1_000, &mut buffer).unwrap();
        assert_eq!(first, 40_000);
        assert_eq!(&buffer[..], &data[1_000..41_000]);

        // A second read inside the cached window must be identical.
        let mut again = vec![0u8; 32_000];
        assert_eq!(channel.read_at(2_000, &mut again).unwrap(), 32_000);
        assert_eq!(&again[..], &data[2_000..34_000]);
    }

    #[test]
    fn large_reads_bypass_the_cache_and_are_complete() {
        let data = pattern(2 * 1024 * 1024);
        let channel = Channel::new(MemorySource::new(data.clone()));
        let mut buffer = vec![0u8; 1_200_000];
        assert_eq!(channel.read_at(10, &mut buffer).unwrap(), buffer.len());
        assert_eq!(&buffer[..], &data[10..10 + buffer.len()]);
    }

    #[test]
    fn hit_cache_without_asking_the_source_again() {
        let source = CountingSource::new(pattern(200_000));
        let channel = Channel::from_source(source.clone(), 0, 200_000, 200_000);
        let mut buffer = vec![0u8; 100];
        channel.read_at(0, &mut buffer).unwrap();
        let after_first = source.reads.load(Ordering::SeqCst);
        channel.read_at(1, &mut buffer).unwrap();
        assert_eq!(source.reads.load(Ordering::SeqCst), after_first);
    }

    #[test]
    fn slice_maps_to_the_backing_bytes() {
        let data = pattern(50_000);
        let channel = Channel::new(MemorySource::new(data.clone()));
        let slice = channel.slice(10_000, 20_000).unwrap();
        assert_eq!(slice.size(), 20_000);
        let mut buffer = vec![0u8; 100];
        slice.read_at(0, &mut buffer).unwrap();
        assert_eq!(&buffer[..], &data[10_000..10_100]);
        let whole = channel.slice(0, 50_000).unwrap();
        assert_eq!(whole.size(), 50_000);
    }

    #[test]
    fn slice_rejects_out_of_range_parameters() {
        let channel = Channel::new(MemorySource::new(pattern(100)));
        assert!(channel.slice(0, 0).is_err());
        assert!(channel.slice(0, 101).is_err());
        assert!(channel.slice(101, 1).is_err());
        assert!(channel.slice(90, 20).is_err());
    }

    #[test]
    fn read_fully_reports_a_truncated_range() {
        let channel = Channel::new(MemorySource::new(pattern(100)));
        assert_eq!(channel.read_fully(0, 100).unwrap().unwrap().len(), 100);
        assert!(channel.read_fully(0, 101).unwrap().is_none());
        assert!(channel.read_fully(101, 1).unwrap().is_none());
        assert_eq!(channel.read_fully(0, 0).unwrap().unwrap().len(), 0);
    }

    #[test]
    fn reading_past_the_end_returns_zero() {
        let mut channel = Channel::new(MemorySource::new(pattern(10)));
        assert_eq!(channel.read(&mut [0u8; 4]).unwrap(), 4);
        assert_eq!(channel.position(), 4);
        assert_eq!(channel.read_at(10, &mut [0u8; 4]).unwrap(), 0);
        assert!(channel.seek(11).is_err());
    }

    #[test]
    fn file_source_reads_the_same_bytes() {
        let path = std::env::temp_dir().join(format!(
            "ksu-source-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let data = pattern(70_000);
        std::fs::write(&path, &data).unwrap();
        let channel = Channel::new(FileSource::open(&path).unwrap());
        let mut buffer = vec![0u8; 5000];
        assert_eq!(channel.read_at(65_000, &mut buffer).unwrap(), 5000);
        assert_eq!(&buffer[..], &data[65_000..]);
        let _ = std::fs::remove_file(&path);
    }
}
