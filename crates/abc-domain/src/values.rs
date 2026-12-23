//! Value objects: typed IDs, CID wrapper and bibliographic identifier
//! normalisation/validation (handbook §12, ADR-015).
//!
//! Normalised forms stored in the `identifiers` table:
//! DOI lowercased without resolver prefix, ISBN digits only (no hyphens),
//! ISSN without hyphen, ORCID without URL prefix, others trimmed.

use crate::error::{DomainError, Result};
use std::fmt;
use std::str::FromStr;
use uuid::Uuid;

/// Validates UUID text layout and v7/variant nibbles (RFC 9562) without
/// depending on a specific uuid-crate version API.
fn parse_uuid_v7(s: &str) -> Result<Uuid> {
    let bytes = s.as_bytes();
    let well_formed = bytes.len() == 36
        && bytes[8] == b'-'
        && bytes[13] == b'-'
        && bytes[14] == b'7'
        && bytes[18] == b'-'
        && matches!(bytes[19], b'8' | b'9' | b'a' | b'b' | b'A' | b'B')
        && bytes[23] == b'-'
        && s.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    if !well_formed {
        return Err(DomainError::InvalidUuidV7(s.to_string()));
    }
    Uuid::parse_str(s).map_err(|_| DomainError::InvalidUuidV7(s.to_string()))
}

macro_rules! typed_id {
    ($name:ident) => {
        #[derive(
            Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize,
        )]
        #[serde(transparent)]
        pub struct $name(pub Uuid);

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                // Uuid's own Deserialize accepts both textual (JSON)
                // and byte (CBOR) forms; enforce the v7 shape our
                // constructors produce.
                let uuid = <Uuid as serde::Deserialize>::deserialize(deserializer)?;
                if uuid.get_version_num() != 7 {
                    return Err(serde::de::Error::custom("invalid UUID v7"));
                }
                Ok(Self(uuid))
            }
        }

        impl $name {
            /// Generates a fresh UUID v7 (time-ordered) identifier.
            pub fn new_v7() -> Self {
                Self(Uuid::now_v7())
            }

            pub fn as_uuid(&self) -> &Uuid {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }

        impl FromStr for $name {
            type Err = DomainError;

            fn from_str(s: &str) -> Result<Self> {
                Ok(Self(parse_uuid_v7(s)?))
            }
        }

        impl From<Uuid> for $name {
            fn from(value: Uuid) -> Self {
                Self(value)
            }
        }
    };
}

typed_id!(WorkId);
typed_id!(AuthorId);
typed_id!(ManifestationId);
typed_id!(AssetId);
typed_id!(CollectionId);
typed_id!(TagId);
typed_id!(AnnotationId);
typed_id!(IdentifierId);
typed_id!(LibraryItemId);
typed_id!(WorkMergeId);

/// CIDv1 (raw codec, sha2-256 multihash, multibase base32-lower text).
/// Full decoding happens in the storage layer with the `cid` crate;
/// here we only validate the text shape.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize)]
#[serde(transparent)]
pub struct Cid(pub String);

impl<'de> serde::Deserialize<'de> for Cid {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let s = <String as serde::Deserialize>::deserialize(deserializer)?;
        Cid::new(s).map_err(serde::de::Error::custom)
    }
}

impl Cid {
    pub fn new(value: impl Into<String>) -> Result<Self> {
        let value = value.into();
        let ok = value.len() >= 16
            && value.starts_with('b')
            && value
                .chars()
                .all(|c| c.is_ascii_lowercase() || ('2'..='7').contains(&c));
        if ok {
            Ok(Self(value))
        } else {
            Err(DomainError::InvalidCid(value))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Cid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl FromStr for Cid {
    type Err = DomainError;

    fn from_str(s: &str) -> Result<Self> {
        Self::new(s)
    }
}

/// Validates a lowercase/uppercase SHA-256 hex string (64 hex chars).
pub fn validate_sha256_hex(s: &str) -> Result<()> {
    let ok = s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit());
    if ok {
        Ok(())
    } else {
        Err(DomainError::InvalidHash(s.to_string()))
    }
}

/// Validates a BCP 47 language tag (light structural check) and returns it
/// lowercased. Full registry validation is out of scope for the domain.
pub fn normalize_language(raw: &str) -> Result<String> {
    let tag = raw.trim().to_lowercase();
    let mut parts = tag.split('-');
    let primary = parts.next().unwrap_or_default();
    let primary_ok =
        (2..=3).contains(&primary.len()) && primary.chars().all(|c| c.is_ascii_alphabetic());
    let rest_ok =
        parts.all(|p| (2..=8).contains(&p.len()) && p.chars().all(|c| c.is_ascii_alphanumeric()));
    if primary_ok && rest_ok && !tag.is_empty() && tag.len() <= 35 {
        Ok(tag)
    } else {
        Err(DomainError::InvalidLanguage(raw.to_string()))
    }
}

/// Validates a partial ISO 8601 date: YYYY, YYYY-MM or YYYY-MM-DD.
pub fn validate_publication_date(raw: &str) -> Result<()> {
    let s = raw.trim();
    let digits = |s: &str, len: usize| s.len() == len && s.chars().all(|c| c.is_ascii_digit());
    let ok = match s.split('-').collect::<Vec<_>>().as_slice() {
        [y] => digits(y, 4),
        [y, m] => digits(y, 4) && digits(m, 2) && (1..=12).contains(&m.parse::<u32>().unwrap_or(0)),
        [y, m, d] => {
            digits(y, 4)
                && digits(m, 2)
                && (1..=12).contains(&m.parse::<u32>().unwrap_or(0))
                && digits(d, 2)
                && (1..=31).contains(&d.parse::<u32>().unwrap_or(0))
        }
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        Err(DomainError::InvalidPublicationDate(s.to_string()))
    }
}

/// Normalises and validates a DOI: strips resolver/`doi:` prefixes,
/// lowercases, requires `10.<registrant>/<suffix>` shape.
pub fn normalize_doi(raw: &str) -> Result<String> {
    let mut s = raw.trim().to_lowercase();
    for prefix in ["https://doi.org/", "http://doi.org/", "doi:"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.trim().to_string();
            break;
        }
    }
    let ok = s.starts_with("10.")
        && !s.contains(char::is_whitespace)
        && s.split_once('/')
            .is_some_and(|(reg, suffix)| !reg.is_empty() && !suffix.is_empty());
    if ok {
        Ok(s)
    } else {
        Err(DomainError::InvalidDoi(raw.to_string()))
    }
}

/// ISBN flavour detected by [`parse_isbn`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IsbnKind {
    Ten,
    Thirteen,
}

/// Normalises (digits/`X` only) and checksum-validates an ISBN-10 or ISBN-13.
pub fn parse_isbn(raw: &str) -> Result<(IsbnKind, String)> {
    let cleaned: String = raw
        .chars()
        .filter(|c| *c != '-' && *c != ' ')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let err = || DomainError::InvalidIsbn(raw.to_string());
    match cleaned.len() {
        10 => {
            let chars: Vec<char> = cleaned.chars().collect();
            let digits_ok = chars[..9].iter().all(|c| c.is_ascii_digit())
                && (chars[9].is_ascii_digit() || chars[9] == 'X');
            if !digits_ok {
                return Err(err());
            }
            let sum: u32 = chars[..9]
                .iter()
                .enumerate()
                .map(|(i, c)| c.to_digit(10).unwrap_or(0) * (10 - i as u32))
                .sum();
            let check = (11 - (sum % 11)) % 11;
            let expected = if check == 10 {
                'X'
            } else {
                char::from_digit(check, 10).unwrap_or('?')
            };
            if chars[9] == expected {
                Ok((IsbnKind::Ten, cleaned))
            } else {
                Err(err())
            }
        }
        13 => {
            if !cleaned.chars().all(|c| c.is_ascii_digit())
                || !(cleaned.starts_with("978") || cleaned.starts_with("979"))
            {
                return Err(err());
            }
            let sum: u32 = cleaned
                .chars()
                .take(12)
                .enumerate()
                .map(|(i, c)| c.to_digit(10).unwrap_or(0) * if i % 2 == 0 { 1 } else { 3 })
                .sum();
            let check = (10 - (sum % 10)) % 10;
            if cleaned.ends_with(char::from_digit(check, 10).unwrap_or('?')) {
                Ok((IsbnKind::Thirteen, cleaned))
            } else {
                Err(err())
            }
        }
        _ => Err(err()),
    }
}

/// Normalises an ISSN (8 digits/`X`, hyphen removed) and validates its check digit.
pub fn normalize_issn(raw: &str) -> Result<String> {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let chars: Vec<char> = cleaned.chars().collect();
    let err = || DomainError::InvalidIssn(raw.to_string());
    if chars.len() != 8
        || !chars[..7].iter().all(|c| c.is_ascii_digit())
        || !(chars[7].is_ascii_digit() || chars[7] == 'X')
    {
        return Err(err());
    }
    let sum: u32 = chars[..7]
        .iter()
        .enumerate()
        .map(|(i, c)| c.to_digit(10).unwrap_or(0) * (8 - i as u32))
        .sum();
    let check = (11 - (sum % 11)) % 11;
    let expected = if check == 10 {
        'X'
    } else {
        char::from_digit(check, 10).unwrap_or('?')
    };
    if chars[7] == expected {
        Ok(cleaned)
    } else {
        Err(err())
    }
}

/// Normalises an ORCID iD (dashes kept, URL prefix stripped) and validates
/// the ISO 7064 MOD 11-2 check digit.
pub fn normalize_orcid(raw: &str) -> Result<String> {
    let mut s = raw.trim().to_string();
    for prefix in ["https://orcid.org/", "http://orcid.org/"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.to_string();
            break;
        }
    }
    let s = s.to_ascii_uppercase();
    let digits: String = s.chars().filter(|c| *c != '-').collect();
    let err = || DomainError::InvalidOrcid(raw.to_string());
    let chars: Vec<char> = digits.chars().collect();
    if chars.len() != 16
        || !chars[..15].iter().all(|c| c.is_ascii_digit())
        || !(chars[15].is_ascii_digit() || chars[15] == 'X')
    {
        return Err(err());
    }
    let mut total: u32 = 0;
    for c in &chars[..15] {
        total = (total + c.to_digit(10).unwrap_or(0)) * 2;
    }
    let check = (12 - (total % 11)) % 11;
    let expected = if check == 10 {
        'X'
    } else {
        char::from_digit(check, 10).unwrap_or('?')
    };
    if chars[15] == expected {
        Ok(format!(
            "{}-{}-{}-{}",
            &digits[0..4],
            &digits[4..8],
            &digits[8..12],
            &digits[12..16]
        ))
    } else {
        Err(err())
    }
}

/// Light structural validation of arXiv identifiers (new `YYMM.NNNNN`
/// style with optional version, or old `archive/YYMMNNN` style).
pub fn normalize_arxiv(raw: &str) -> Result<String> {
    let s = raw.trim().to_string();
    let err = || DomainError::InvalidArxivId(raw.to_string());
    let check_new = |s: &str| -> bool {
        let base = s.split_once('v').map_or(s, |(b, v)| {
            if !v.is_empty() && v.chars().all(|c| c.is_ascii_digit()) {
                b
            } else {
                s
            }
        });
        base.split_once('.').is_some_and(|(a, b)| {
            a.len() == 4
                && a.chars().all(|c| c.is_ascii_digit())
                && (4..=5).contains(&b.len())
                && b.chars().all(|c| c.is_ascii_digit())
        })
    };
    let check_old = |s: &str| -> bool {
        s.split_once('/').is_some_and(|(a, b)| {
            !a.is_empty()
                && a.chars().all(|c| c.is_ascii_alphabetic() || c == '-')
                && b.len() == 7
                && b.chars().all(|c| c.is_ascii_digit())
        })
    };
    if check_new(&s) || check_old(&s) {
        Ok(s)
    } else {
        Err(err())
    }
}

pub fn normalize_pmid(raw: &str) -> Result<String> {
    let s = raw.trim();
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) {
        Ok(s.to_string())
    } else {
        Err(DomainError::InvalidPmid(raw.to_string()))
    }
}

pub fn normalize_oclc(raw: &str) -> Result<String> {
    let s = raw
        .trim()
        .trim_start_matches(['o', 'O'])
        .trim_start_matches(['c', 'm', 'n']);
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) {
        Ok(s.to_string())
    } else {
        Err(DomainError::InvalidOclc(raw.to_string()))
    }
}

pub fn normalize_url(raw: &str) -> Result<String> {
    let s = raw.trim().to_string();
    if (s.starts_with("https://") || s.starts_with("http://"))
        && s.len() > 8
        && !s.contains(char::is_whitespace)
    {
        Ok(s)
    } else {
        Err(DomainError::InvalidUrl(raw.to_string()))
    }
}

/// Normalises an ISBN value already typed as ISBN-10 or ISBN-13:
/// the detected flavour must match the declared type.
pub fn normalize_isbn_for_type(declared: crate::IdentifierType, raw: &str) -> Result<String> {
    let (kind, value) = parse_isbn(raw)?;
    let matches = matches!(
        (declared, kind),
        (crate::IdentifierType::Isbn10, IsbnKind::Ten)
            | (crate::IdentifierType::Isbn13, IsbnKind::Thirteen)
    );
    if matches {
        Ok(value)
    } else {
        Err(DomainError::InvalidIsbn(raw.to_string()))
    }
}

pub fn normalize_other(raw: &str) -> Result<String> {
    let s = raw.trim().to_string();
    if s.is_empty() {
        Err(DomainError::InvalidIdentifierValue(raw.to_string()))
    } else {
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_v7_roundtrip_and_rejects_v4_shaped() {
        let id = WorkId::new_v7();
        let text = id.to_string();
        assert_eq!(text.parse::<WorkId>().unwrap(), id);
        // v4-shaped UUID (version nibble 4) must be rejected.
        assert!("550e8400-e29b-41d4-a716-446655440000"
            .parse::<WorkId>()
            .is_err());
    }

    #[test]
    fn doi_normalization() {
        assert_eq!(
            normalize_doi(" HTTPS://DOI.ORG/10.1000/XYZ123 ").unwrap(),
            "10.1000/xyz123"
        );
        assert!(normalize_doi("10.1000").is_err());
        assert!(normalize_doi("20.1000/abc").is_err());
    }

    #[test]
    fn isbn_checksums() {
        // Real published examples.
        assert_eq!(
            parse_isbn("978-0-13-468599-1").unwrap(),
            (IsbnKind::Thirteen, "9780134685991".to_string())
        );
        assert_eq!(
            parse_isbn("0-306-40615-2").unwrap(),
            (IsbnKind::Ten, "0306406152".to_string())
        );
        assert!(parse_isbn("978-0-13-468599-2").is_err());
        assert!(parse_isbn("0-306-40615-3").is_err());
    }

    #[test]
    fn issn_checksum() {
        assert!(normalize_issn("2049-3630").is_ok());
        assert!(normalize_issn("2049-3631").is_err());
    }

    #[test]
    fn orcid_checksum() {
        // Well-known example iD with valid check digit.
        assert_eq!(
            normalize_orcid("https://orcid.org/0000-0002-1825-0097").unwrap(),
            "0000-0002-1825-0097"
        );
        assert!(normalize_orcid("0000-0002-1825-0098").is_err());
    }

    #[test]
    fn language_and_date_shapes() {
        assert_eq!(normalize_language("EN-us").unwrap(), "en-us");
        assert!(normalize_language("english").is_err());
        assert!(validate_publication_date("2024-02-29").is_ok());
        assert!(validate_publication_date("2024-13-01").is_err());
        assert!(validate_publication_date("29/02/2024").is_err());
    }

    #[test]
    fn cid_shape() {
        assert!(Cid::new("bafkreihdwdcefgh4dqkjv67uzcmw7ojee6xedzdetojuzjevvtgnuhu3a").is_ok());
        assert!(Cid::new("not-a-cid").is_err());
    }
}
