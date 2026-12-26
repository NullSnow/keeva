//! Three-stage vault import/export pipeline:
//! 1. Format adapters (`csv`, `bitwarden_json`, `enpass_json`, `onepassword_1pux`) -> `RawImportSource`
//! 2. Interactive `SourceSlot` -> `TargetSlot` mapping & options
//! 3. Unified `resolver` -> KDBX 4.1 plan + `export` loss audit, CSV & KDBX backup codecs.

pub mod bitwarden_json;
pub mod csv;
pub mod enpass_json;
pub mod export;
pub mod onepassword_1pux;
pub mod resolver;
pub mod types;

pub use export::{
    audit_csv_export, constant_time_eq_32, escape_csv_group_segment, export_csv, export_kdbx4,
    format_utc_date, is_kdbx_magic, suggested_export_file_name, unique_import_group_name,
};
pub(crate) use resolver::apply_resolved_import;
pub use resolver::{
    apply_slot_target, build_import_preview, default_slot_mappings, is_mapping_modified,
    unescape_csv_group_path,
};
pub use types::*;

pub fn parse_import_source(
    bytes: &[u8],
    file_name: Option<&str>,
) -> Result<RawImportSource, TransferError> {
    if bytes.is_empty() {
        return Err(TransferError::EmptySource);
    }
    if export::is_kdbx_magic(bytes) {
        return Err(TransferError::KdbxFileUseVaultOpen);
    }
    if onepassword_1pux::is_zip_magic(bytes) {
        if bytes.len() > MAX_IMPORT_ARCHIVE_BYTES {
            return Err(TransferError::TooLarge);
        }
        return onepassword_1pux::parse_onepassword_1pux(bytes);
    }
    if let Some(lower_ext) = file_name
        .and_then(|name| name.rsplit_once('.'))
        .map(|(_, ext)| ext.to_ascii_lowercase())
    {
        if lower_ext == "kdbx" {
            return Err(TransferError::KdbxFileUseVaultOpen);
        }
        if matches!(lower_ext.as_str(), "enpassbackup" | "enpassdbsync") {
            return Err(TransferError::EncryptedExportUnsupported);
        }
    }
    if bytes.len() > MAX_IMPORT_TEXT_BYTES {
        return Err(TransferError::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| TransferError::NotUtf8)?;
    let body = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(TransferError::EmptySource);
    }
    if trimmed.starts_with('{') {
        let root: serde_json::Value =
            serde_json::from_str(trimmed).map_err(|_| TransferError::Corrupted)?;
        if bitwarden_json::looks_like_bitwarden_json(&root) {
            return bitwarden_json::parse_bitwarden_json(trimmed);
        }
        if enpass_json::looks_like_enpass_json(&root) {
            return enpass_json::parse_enpass_json(trimmed);
        }
        return Err(TransferError::UnrecognizedFormat);
    }
    if trimmed.starts_with('[') {
        return Err(TransferError::UnrecognizedFormat);
    }
    csv::parse_csv(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_level_router_dispatches_all_formats_and_rejects_kdbx_or_encrypted_backups() {
        let kdbx_bytes = [0x03, 0xd9, 0xa2, 0x9a, 0x67, 0xfb, 0x4b, 0xb5, 0x00, 0x04];
        assert_eq!(
            parse_import_source(&kdbx_bytes, Some("vault.kdbx")).unwrap_err(),
            TransferError::KdbxFileUseVaultOpen
        );
        assert_eq!(
            parse_import_source(b"\xff\xfe\x00\x01", Some("backup.enpassbackup")).unwrap_err(),
            TransferError::EncryptedExportUnsupported
        );
        assert_eq!(
            parse_import_source(b"[1, 2, 3]", Some("array.json")).unwrap_err(),
            TransferError::UnrecognizedFormat
        );
        assert_eq!(
            parse_import_source(b"{\"hello\": \"world\"}", Some("misc.json")).unwrap_err(),
            TransferError::UnrecognizedFormat
        );

        let bw = br#"{"encrypted":false,"items":[{"type":1,"name":"GitHub","login":{"username":"dev","password":"synthetic-bw-pw"}}]}"#;
        assert_eq!(
            parse_import_source(bw, Some("bw.json")).unwrap().kind,
            SourceKind::BitwardenJson
        );

        let enpass = br#"{"folders":[],"items":[{"uuid":"e-1","title":"GitLab","category":"login","fields":[{"label":"Username","type":"username","value":"dev","sensitive":0}]}]}"#;
        assert_eq!(
            parse_import_source(enpass, Some("enpass.json"))
                .unwrap()
                .kind,
            SourceKind::EnpassJson
        );

        let csv_bytes = b"name,url,username,password\nCloudflare,https://dash.cloudflare.com,ops@example.com,synthetic-csv-pw\n";
        assert!(
            parse_import_source(csv_bytes, Some("chrome.csv"))
                .unwrap()
                .kind
                .is_csv()
        );
    }
}
