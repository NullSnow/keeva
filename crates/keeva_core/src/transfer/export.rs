//! Export loss audit, KeePassXC-compatible CSV export, and KDBX 4.1 backup export (Wave 1 Subagent 4 target).
use keepass::Database;
use zeroize::Zeroizing;

use super::types::{ExportAudit, ExportFormat, TransferError};

pub fn is_kdbx_magic(bytes: &[u8]) -> bool {
    bytes.len() >= 8
        && bytes[..4] == [0x03, 0xd9, 0xa2, 0x9a]
        && matches!(bytes[4..8], [0x65..=0x67, 0xfb, 0x4b, 0xb5])
}

pub fn constant_time_eq_32(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for idx in 0..32 {
        diff |= a[idx] ^ b[idx];
    }
    diff == 0
}

pub fn format_utc_date(_wall_ms: u64) -> String {
    String::new()
}

pub fn unique_import_group_name(_db: &Database, _wall_ms: u64) -> String {
    String::new()
}

pub fn suggested_export_file_name(
    _vault_display_name: Option<&str>,
    _wall_ms: u64,
    _format: ExportFormat,
) -> String {
    String::new()
}

pub fn audit_csv_export(_db: &Database) -> ExportAudit {
    ExportAudit::default()
}

pub fn escape_csv_group_segment(segment: &str) -> String {
    segment.to_owned()
}

pub fn export_csv(_db: &Database) -> Zeroizing<Vec<u8>> {
    Zeroizing::new(Vec::new())
}

pub fn export_kdbx4(
    db: &Database,
    digest: &[u8; 32],
    canonical_keyfile: Option<&str>,
) -> Result<Zeroizing<Vec<u8>>, TransferError> {
    crate::kdbx::save_kdbx4_limited_bytes(db, digest, canonical_keyfile)
        .map_err(|_| TransferError::EncodeFailed)
}
