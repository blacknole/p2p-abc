//! Domain error type. Domain failures are data, never panics.

use std::fmt;

pub type Result<T> = std::result::Result<T, DomainError>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DomainError {
    EmptyTitle,
    EmptyDisplayName,
    EmptyCollectionName,
    EmptyTagName,
    EmptyPositionData,
    InvalidYear(i32),
    InvalidLanguage(String),
    InvalidPublicationDate(String),
    InvalidDoi(String),
    InvalidIsbn(String),
    InvalidIssn(String),
    InvalidOrcid(String),
    InvalidArxivId(String),
    InvalidUrl(String),
    InvalidPmid(String),
    InvalidOclc(String),
    InvalidIdentifierValue(String),
    InvalidUuidV7(String),
    InvalidCid(String),
    InvalidHash(String),
    InvalidFilePath(String),
    InvalidPercent,
    NegativePageNumber,
    ZeroBlockLength,
}

impl fmt::Display for DomainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyTitle => write!(f, "title must not be empty"),
            Self::EmptyDisplayName => write!(f, "author display name must not be empty"),
            Self::EmptyCollectionName => write!(f, "collection name must not be empty"),
            Self::EmptyTagName => write!(f, "tag name must not be empty"),
            Self::EmptyPositionData => write!(f, "reading position data must not be empty"),
            Self::InvalidYear(y) => write!(f, "publication year {y} out of range -3000..=3000"),
            Self::InvalidLanguage(s) => write!(f, "invalid BCP 47 language tag: {s}"),
            Self::InvalidPublicationDate(s) => write!(f, "invalid partial ISO date: {s}"),
            Self::InvalidDoi(s) => write!(f, "invalid DOI: {s}"),
            Self::InvalidIsbn(s) => write!(f, "invalid ISBN: {s}"),
            Self::InvalidIssn(s) => write!(f, "invalid ISSN: {s}"),
            Self::InvalidOrcid(s) => write!(f, "invalid ORCID iD: {s}"),
            Self::InvalidArxivId(s) => write!(f, "invalid arXiv identifier: {s}"),
            Self::InvalidUrl(s) => write!(f, "invalid URL: {s}"),
            Self::InvalidPmid(s) => write!(f, "invalid PMID: {s}"),
            Self::InvalidOclc(s) => write!(f, "invalid OCLC number: {s}"),
            Self::InvalidIdentifierValue(s) => write!(f, "invalid identifier value: {s}"),
            Self::InvalidUuidV7(s) => write!(f, "invalid UUID v7: {s}"),
            Self::InvalidCid(s) => write!(f, "invalid CIDv1 (raw, sha2-256, base32): {s}"),
            Self::InvalidHash(s) => write!(f, "invalid SHA-256 hex hash: {s}"),
            Self::InvalidFilePath(s) => {
                write!(f, "storage path must be relative and inside the store: {s}")
            }
            Self::InvalidPercent => write!(f, "percent must be within 0..=100"),
            Self::NegativePageNumber => write!(f, "page number must be >= 0"),
            Self::ZeroBlockLength => write!(f, "content block length must be > 0"),
        }
    }
}

impl std::error::Error for DomainError {}
