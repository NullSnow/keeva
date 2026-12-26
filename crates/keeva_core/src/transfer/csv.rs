//! CSV import adapter (Wave 1 Subagent 1 target).
use super::types::{CsvRawTable, RawImportSource, TransferError};

pub fn parse_csv(_bytes: &[u8]) -> Result<RawImportSource, TransferError> {
    Err(TransferError::UnrecognizedFormat)
}

pub fn rebuild_csv_with_header(
    _table: &CsvRawTable,
    _has_header: bool,
) -> Result<RawImportSource, TransferError> {
    Err(TransferError::UnrecognizedFormat)
}
