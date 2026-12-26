//! Bitwarden unencrypted JSON import adapter (Wave 1 Subagent 2 target).
use super::types::{RawImportSource, TransferError};

pub fn looks_like_bitwarden_json(_root: &serde_json::Value) -> bool {
    false
}

pub fn parse_bitwarden_json(_text: &str) -> Result<RawImportSource, TransferError> {
    Err(TransferError::UnrecognizedFormat)
}
