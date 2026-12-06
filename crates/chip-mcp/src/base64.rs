//! Pure-Rust, zero-`unsafe` RFC 4648 standard Base64 encoder and decoder.
//!
//! Used by `chip-mcp` (and M139's embedded GUI `gui_capture_viewport`) to encode
//! PNG viewport images into MCP `image` content blocks without external crates.

use thiserror::Error;

const ENCODE_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Error returned when decoding an invalid RFC 4648 Base64 string.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Base64Error {
    #[error("base64 input length ({len}) is not a multiple of 4")]
    InvalidLength { len: usize },
    #[error("invalid base64 byte 0x{byte:02x} at position {index}")]
    InvalidByte { index: usize, byte: u8 },
    #[error("invalid base64 padding at position {index}")]
    InvalidPadding { index: usize },
}

/// Encodes `input` bytes into a standard RFC 4648 Base64 string with `=` padding.
#[must_use]
pub fn encode(input: &[u8]) -> String {
    if input.is_empty() {
        return String::new();
    }
    let out_len = input.len().div_ceil(3) * 4;
    let mut out = String::with_capacity(out_len);

    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(ENCODE_TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(ENCODE_TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(ENCODE_TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(ENCODE_TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn decode_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Decodes a standard RFC 4648 Base64 string (ignoring ASCII whitespace) into raw bytes.
pub fn decode(input: &str) -> Result<Vec<u8>, Base64Error> {
    let cleaned: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if cleaned.is_empty() {
        return Ok(Vec::new());
    }
    if !cleaned.len().is_multiple_of(4) {
        return Err(Base64Error::InvalidLength { len: cleaned.len() });
    }

    let mut out = Vec::with_capacity((cleaned.len() / 4) * 3);
    let total_chunks = cleaned.len() / 4;

    for (chunk_idx, chunk) in cleaned.as_chunks::<4>().0.iter().enumerate() {
        let base = chunk_idx * 4;
        let is_last = chunk_idx + 1 == total_chunks;

        let v0 = decode_val(chunk[0]).ok_or(Base64Error::InvalidByte {
            index: base,
            byte: chunk[0],
        })?;
        let v1 = decode_val(chunk[1]).ok_or(Base64Error::InvalidByte {
            index: base + 1,
            byte: chunk[1],
        })?;

        let pad2 = chunk[2] == b'=';
        let pad3 = chunk[3] == b'=';

        if (pad2 || pad3) && !is_last {
            let idx = if pad2 { base + 2 } else { base + 3 };
            return Err(Base64Error::InvalidPadding { index: idx });
        }
        if pad2 && !pad3 {
            return Err(Base64Error::InvalidPadding { index: base + 2 });
        }

        let v2 = if pad2 {
            0
        } else {
            decode_val(chunk[2]).ok_or(Base64Error::InvalidByte {
                index: base + 2,
                byte: chunk[2],
            })?
        };
        let v3 = if pad3 {
            0
        } else {
            decode_val(chunk[3]).ok_or(Base64Error::InvalidByte {
                index: base + 3,
                byte: chunk[3],
            })?
        };

        out.push((v0 << 2) | (v1 >> 4));
        if !pad2 {
            out.push((v1 << 4) | (v2 >> 2));
        }
        if !pad3 {
            out.push((v2 << 6) | v3);
        }
    }

    Ok(out)
}
