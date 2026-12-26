//! 1Password `.1pux` in-memory archive import adapter (Wave 1 Subagent 3 target).
use super::types::{RawImportSource, TransferError};

pub fn is_zip_magic(bytes: &[u8]) -> bool {
    bytes.len() >= 4
        && (bytes[..4] == [0x50, 0x4B, 0x03, 0x04] || bytes[..4] == [0x50, 0x4B, 0x05, 0x06])
}

pub fn parse_onepassword_1pux(_bytes: &[u8]) -> Result<RawImportSource, TransferError> {
    Err(TransferError::UnrecognizedFormat)
}
