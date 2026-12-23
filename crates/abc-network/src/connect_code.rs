//! Short human-friendly connection codes for first contact.
//!
//! A connect code is a compact textual form of a full multiaddr
//! (binary form + CRC-16 checksum, base32, grouped in fours with a
//! `P2P-` prefix). It is *encoding*, not encryption: addresses and
//! peer ids are public rendezvous information, so secrecy would add
//! nothing. The checksum exists to catch transcription errors when
//! a non-technical user types or dictates the code. Once the first
//! connection exists, nodes keep finding each other on their own
//! (mDNS on the LAN, DHT/tracker rendezvous across networks).

use crate::Multiaddr;

const CODE_PREFIX: &str = "P2P-";
const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

fn crc16_ccitt_false(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &byte in data {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

fn base32_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len() * 8 / 5 + 2);
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    for &byte in data {
        buffer = (buffer << 8) | u32::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(BASE32_ALPHABET[((buffer >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(BASE32_ALPHABET[((buffer << (5 - bits)) & 31) as usize] as char);
    }
    out
}

fn base32_decode(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(text.len() * 5 / 8);
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    for ch in text.chars() {
        let value = match ch {
            'A'..='Z' => ch as u32 - 'A' as u32,
            '2'..='7' => ch as u32 - '2' as u32 + 26,
            '=' => continue,
            _ => return Err(format!("character {ch:?} is not in the code alphabet")),
        };
        buffer = (buffer << 5) | value;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

/// Encodes a full multiaddr as a grouped `P2P-XXXX-…` code.
pub fn encode_connect_code(addr: &Multiaddr) -> String {
    let mut payload = addr.to_vec();
    payload.extend_from_slice(&crc16_ccitt_false(&payload).to_be_bytes());
    let encoded = base32_encode(&payload);
    let mut out = String::from(CODE_PREFIX);
    for (index, ch) in encoded.chars().enumerate() {
        if index > 0 && index % 4 == 0 {
            out.push('-');
        }
        out.push(ch);
    }
    out
}

/// Decodes a connect code back into a multiaddr. Accepts any case
/// and ignores grouping separators (`-`, `_`, whitespace).
pub fn decode_connect_code(input: &str) -> Result<Multiaddr, String> {
    let trimmed = input.trim();
    let lowered = trimmed.to_ascii_lowercase();
    let body = if lowered.starts_with("p2p-") || lowered.starts_with("p2p_") {
        &trimmed[CODE_PREFIX.len()..]
    } else {
        trimmed
    };
    let cleaned: String = body
        .chars()
        .filter(|ch| !matches!(ch, '-' | '_' | ' ' | '\t' | '\r' | '\n'))
        .map(|ch| ch.to_ascii_uppercase())
        .collect();
    if cleaned.is_empty() {
        return Err("connect code is empty".to_string());
    }
    let bytes = base32_decode(&cleaned).map_err(|e| format!("invalid connect code: {e}"))?;
    if bytes.len() < 3 {
        return Err("invalid connect code: too short".to_string());
    }
    let (payload, crc_bytes) = bytes.split_at(bytes.len() - 2);
    let expected = u16::from_be_bytes([crc_bytes[0], crc_bytes[1]]);
    if crc16_ccitt_false(payload) != expected {
        return Err(
            "invalid connect code: checksum mismatch (check for typing errors)".to_string(),
        );
    }
    Multiaddr::try_from(payload.to_vec())
        .map_err(|e| format!("invalid connect code: not a multiaddr ({e})"))
}

/// Parses user-provided node addressing: a full multiaddr string or
/// a `P2P-…` connect code.
pub fn parse_node_address(input: &str) -> Result<Multiaddr, String> {
    let trimmed = input.trim();
    if let Ok(addr) = trimmed.parse::<Multiaddr>() {
        return Ok(addr);
    }
    decode_connect_code(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_addr() -> Multiaddr {
        "/ip4/192.168.1.20/tcp/4001/p2p/12D3KooWNDj1fb53kEcSMTZJikX66tyfRjrVuRMQFeBT4ZHuSr1p"
            .parse()
            .unwrap()
    }

    #[test]
    fn connect_code_roundtrips_and_tolerates_formatting() {
        let addr = sample_addr();
        let code = encode_connect_code(&addr);
        assert!(code.starts_with("P2P-"));
        assert_eq!(decode_connect_code(&code).unwrap(), addr);
        let messy = code.to_lowercase().replace('-', "_");
        assert_eq!(decode_connect_code(&messy).unwrap(), addr);
        assert_eq!(parse_node_address(&code).unwrap(), addr);
        assert_eq!(parse_node_address(&addr.to_string()).unwrap(), addr);
    }

    #[test]
    fn connect_code_rejects_typos_and_garbage() {
        let code = encode_connect_code(&sample_addr());
        let mut chars: Vec<char> = code.chars().collect();
        let pos = chars
            .iter()
            .position(|c| c.is_ascii_alphanumeric() && *c != '-')
            .unwrap()
            + 4;
        chars[pos] = if chars[pos] == 'A' { 'B' } else { 'A' };
        let bad: String = chars.into_iter().collect();
        assert!(
            decode_connect_code(&bad).is_err(),
            "typo must fail checksum: {bad}"
        );
        assert!(decode_connect_code("").is_err());
        assert!(decode_connect_code("not a code!!").is_err());
        assert!(parse_node_address("garbage").is_err());
    }
}
