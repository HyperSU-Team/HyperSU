//! HTTP Range source: the OkHttp client of `DataSourceChannel`, in Rust.
//!
//! The manager downloads boot images from mirrors that advertise byte ranges, so every read is a
//! `Range` request. Two rules are kept from the Kotlin class: a server must answer `206` with a
//! `Content-Range` that matches the bytes asked for, and the total size is learned from a
//! `bytes=0-0` probe rather than from a full download.

use std::io::Read;
use std::time::Duration;

use crate::source::Source;
use crate::{Error, Result};

/// A parsed `Content-Range: bytes <start>-<end>/<total>` header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContentRange {
    pub start: u64,
    pub end: u64,
    pub total: u64,
}

/// Parse `bytes <start>-<end>/<total>`, case-insensitively, requiring the whole value.
pub fn parse_content_range(value: &str) -> Option<ContentRange> {
    let value = value.trim();
    let (unit, rest) = value.split_once(char::is_whitespace)?;
    if !unit.eq_ignore_ascii_case("bytes") {
        return None;
    }
    let rest = rest.trim_start();
    let (range, total) = rest.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    Some(ContentRange {
        start: start.parse().ok()?,
        end: end.parse().ok()?,
        total: total.parse().ok()?,
    })
}

fn invalid(detail: impl Into<String>) -> Error {
    Error::Invalid {
        detail: detail.into(),
    }
}

/// A [`Source`] backed by HTTP range requests.
pub struct HttpSource {
    url: String,
    size: u64,
    agent: ureq::Agent,
}

impl HttpSource {
    /// Probe the resource's length with `Range: bytes=0-0`.
    pub fn open(url: impl Into<String>) -> Result<Self> {
        let url = url.into();
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(30))
            .build();
        let size = fetch_total_size(&agent, &url)?;
        Ok(Self { url, size, agent })
    }

    /// A verified `206` response for `[start, end]`.
    fn call_range(&self, start: u64, end: u64) -> Result<ureq::Response> {
        let response = self
            .agent
            .get(&self.url)
            .set("Accept-Encoding", "identity")
            .set("Range", &format!("bytes={start}-{end}"))
            .call()
            .map_err(map_transport)?;
        if response.status() != 206 {
            return Err(invalid(format!(
                "Unexpected response code {}",
                response.status()
            )));
        }
        let header = response.header("Content-Range").unwrap_or_default();
        let parsed = parse_content_range(header).filter(|range| {
            range.start == start && range.end == end && range.total == self.size
        });
        if parsed.is_none() {
            return Err(invalid(format!("Unexpected Content-Range: {header}")));
        }
        Ok(response)
    }
}

impl Source for HttpSource {
    fn size(&self) -> u64 {
        self.size
    }

    fn read_at(&self, position: u64, buf: &mut [u8]) -> Result<usize> {
        if position >= self.size || buf.is_empty() {
            return Ok(0);
        }
        let length = (buf.len() as u64).min(self.size - position);
        let mut reader = self.open_range(position, length)?;
        let mut filled = 0usize;
        while filled < length as usize {
            let read = reader.read(&mut buf[filled..length as usize])?;
            if read == 0 {
                break;
            }
            filled += read;
        }
        Ok(filled)
    }

    fn open_range(&self, position: u64, length: u64) -> Result<Box<dyn Read + Send + '_>> {
        if length == 0 || position >= self.size {
            return Ok(Box::new(std::io::empty()));
        }
        let length = length.min(self.size - position);
        let response = self.call_range(position, position + length - 1)?;
        Ok(Box::new(response.into_reader().take(length)))
    }
}

fn fetch_total_size(agent: &ureq::Agent, url: &str) -> Result<u64> {
    let response = agent
        .get(url)
        .set("Accept-Encoding", "identity")
        .set("Range", "bytes=0-0")
        .call()
        .map_err(map_transport)?;
    if response.status() != 206 {
        return Err(invalid(format!(
            "Expected HTTP 206 for byte range, got {}",
            response.status()
        )));
    }
    let header = response
        .header("Content-Range")
        .ok_or_else(|| invalid("Could not determine file size: missing Content-Range"))?;
    parse_content_range(header)
        .filter(|range| range.start == 0 && range.end == 0 && range.total > 0)
        .map(|range| range.total)
        .ok_or_else(|| invalid(format!("Invalid Content-Range: {header}")))
}

fn map_transport(error: ureq::Error) -> Error {
    match error {
        ureq::Error::Status(code, _) => invalid(format!("Unexpected response code {code}")),
        other => invalid(format!("HTTP request failed: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::thread;

    use super::*;
    use crate::source::Channel;

    /// A one-endpoint HTTP server that honours single byte ranges over `data`.
    fn serve(data: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else {
                    return;
                };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                let mut range: Option<(u64, u64)> = None;
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap_or(0) == 0 {
                        break;
                    }
                    if header == "\r\n" || header == "\n" {
                        break;
                    }
                    if let Some(value) = header
                        .split_once(':')
                        .filter(|(name, _)| name.eq_ignore_ascii_case("range"))
                        .map(|(_, value)| value.trim())
                        .and_then(|value| value.strip_prefix("bytes="))
                    {
                        let (start, end) = value.split_once('-').unwrap();
                        range = Some((
                            start.parse().unwrap(),
                            end.parse::<u64>().unwrap_or(data.len() as u64 - 1),
                        ));
                    }
                }
                let (start, end) = range.unwrap_or((0, data.len() as u64 - 1));
                let start = start.min(data.len() as u64 - 1) as usize;
                let end = (end as usize).min(data.len() - 1);
                let body = &data[start..=end];
                let response = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{total}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n",
                    total = data.len(),
                    length = body.len(),
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.write_all(body);
                let _ = stream.flush();
            }
        });
        format!("http://{address}/payload.bin")
    }

    fn pattern(length: usize) -> Vec<u8> {
        (0..length).map(|index| (index % 251) as u8).collect()
    }

    #[test]
    fn parses_a_content_range_header() {
        assert_eq!(
            parse_content_range("bytes 0-0/1024"),
            Some(ContentRange {
                start: 0,
                end: 0,
                total: 1024
            })
        );
        assert_eq!(
            parse_content_range("  BYTES 10-19/100  "),
            Some(ContentRange {
                start: 10,
                end: 19,
                total: 100
            })
        );
        assert_eq!(parse_content_range("bytes */100"), None);
        assert_eq!(parse_content_range("items 1-2/3"), None);
        assert_eq!(parse_content_range(""), None);
    }

    #[test]
    fn reads_ranges_over_http() {
        let data = pattern(200_000);
        let url = serve(data.clone());
        let source = HttpSource::open(url).unwrap();
        assert_eq!(source.size(), data.len() as u64);

        let channel = Channel::new(source);
        let mut buffer = vec![0u8; 1000];
        assert_eq!(channel.read_at(150_000, &mut buffer).unwrap(), 1000);
        assert_eq!(&buffer[..], &data[150_000..151_000]);

        // A read that crosses the cached window still needs the right bytes.
        let mut buffer = vec![0u8; 40_000];
        assert_eq!(channel.read_at(5_000, &mut buffer).unwrap(), 40_000);
        assert_eq!(&buffer[..], &data[5_000..45_000]);

        let whole = channel.read_fully(199_990, 10).unwrap().unwrap();
        assert_eq!(whole, &data[199_990..]);
        assert!(channel.read_fully(199_990, 11).unwrap().is_none());
    }

    #[test]
    fn a_range_answer_for_another_window_is_rejected() {
        // A server that always answers the first byte must not be trusted.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else {
                    return;
                };
                let _ = stream.write_all(
                    b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-0/10\r\nContent-Length: 1\r\nConnection: close\r\n\r\nX",
                );
            }
        });
        let source = HttpSource::open(format!("http://{address}/x")).unwrap();
        let channel = Channel::new(source);
        let error = channel.read_fully(5, 1).unwrap_err();
        assert!(
            error.to_string().contains("Unexpected Content-Range"),
            "{error}"
        );
    }
}
