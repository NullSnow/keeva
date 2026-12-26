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
    export_kdbx4_with_certified_source, format_utc_date, is_kdbx_magic, suggested_export_file_name,
    unique_import_group_name,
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
        if matches!(
            lower_ext.as_str(),
            "xml"
                | "html"
                | "htm"
                | "yaml"
                | "yml"
                | "toml"
                | "ini"
                | "pem"
                | "key"
                | "1pif"
                | "opvault"
                | "psafe3"
                | "kdb"
                | "sqlite"
                | "db"
                | "plist"
                | "pdf"
        ) {
            return Err(TransferError::UnrecognizedFormat);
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
    if trimmed.starts_with('[')
        || trimmed.starts_with('<')
        || trimmed.starts_with("-----BEGIN ")
        || trimmed.starts_with("---")
    {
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

    fn crc32_ieee_test(bytes: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFF_u32;
        for &b in bytes {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if (crc & 1) != 0 {
                    0xEDB8_8320 ^ (crc >> 1)
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    fn build_stored_zip_test(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for &(name, payload) in entries {
            let local_offset = out.len() as u32;
            let crc = crc32_ieee_test(payload);
            let len = payload.len() as u32;
            let name_bytes = name.as_bytes();
            out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
            out.extend_from_slice(&20_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(payload);

            cd.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
            cd.extend_from_slice(&20_u16.to_le_bytes());
            cd.extend_from_slice(&20_u16.to_le_bytes());
            cd.extend_from_slice(&0_u16.to_le_bytes());
            cd.extend_from_slice(&0_u16.to_le_bytes());
            cd.extend_from_slice(&0_u16.to_le_bytes());
            cd.extend_from_slice(&0_u16.to_le_bytes());
            cd.extend_from_slice(&crc.to_le_bytes());
            cd.extend_from_slice(&len.to_le_bytes());
            cd.extend_from_slice(&len.to_le_bytes());
            cd.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0_u16.to_le_bytes());
            cd.extend_from_slice(&0_u16.to_le_bytes());
            cd.extend_from_slice(&0_u16.to_le_bytes());
            cd.extend_from_slice(&0_u16.to_le_bytes());
            cd.extend_from_slice(&0_u32.to_le_bytes());
            cd.extend_from_slice(&local_offset.to_le_bytes());
            cd.extend_from_slice(name_bytes);
        }
        let cd_offset = out.len() as u32;
        let cd_size = cd.len() as u32;
        let count = entries.len() as u16;
        out.extend_from_slice(&cd);
        out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out
    }

    #[test]
    fn rejects_xml_yaml_pem_and_preserves_csv_password_spaces_and_ragged_tsv() {
        use keepass::{
            Database,
            config::{DatabaseVersion, KdfConfig},
            db::fields,
        };

        let xml = br#"<?xml version="1.0" encoding="UTF-8"?><KeePassFile><Root/></KeePassFile>"#;
        let yaml = b"host: bastion.example.invalid\nport: 22\nuser: deploy\n";
        let pem = b"-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEA\n-----END PUBLIC KEY-----\n";
        assert_eq!(
            parse_import_source(xml, Some("export.xml")).unwrap_err(),
            TransferError::UnrecognizedFormat
        );
        assert_eq!(
            parse_import_source(yaml, Some("config.yaml")).unwrap_err(),
            TransferError::UnrecognizedFormat
        );
        assert_eq!(
            parse_import_source(yaml, None).unwrap_err(),
            TransferError::UnrecognizedFormat
        );
        assert_eq!(
            parse_import_source(pem, Some("cert.pem")).unwrap_err(),
            TransferError::UnrecognizedFormat
        );

        let padded_pw_csv =
            b"name,url,username,password\nGitHub,https://github.com,alice, padded-synthetic-pw \n";
        let src = parse_import_source(padded_pw_csv, Some("chrome.csv")).unwrap();
        let mappings = default_slot_mappings(&src.slots);
        let mut db = Database::new();
        db.config.version = DatabaseVersion::KDB4(1);
        db.config.kdf_config = KdfConfig::Aes { rounds: 10 };
        let (_, plan) = build_import_preview(
            "chrome.csv",
            &src,
            &mappings,
            &ImportOptions {
                csv_has_header: true,
                destination: ImportDestination::ExistingHierarchy,
                skip_exact_duplicates: true,
            },
            "导入 · 2026-12-26",
            &db,
        )
        .unwrap();
        assert_eq!(
            plan.root_entries[0].password.as_str(),
            " padded-synthetic-pw "
        );

        let ragged_tsv = b"Title\tUsername\tPassword\tNotes\nGitHub\talice\tsynthetic-tsv-1\nGitLab\tbob\tsynthetic-tsv-2\twork\n";
        let parsed_tsv = parse_import_source(ragged_tsv, Some("accounts.tsv")).unwrap();
        assert_eq!(
            parsed_tsv.kind,
            SourceKind::Csv {
                delimiter: b'\t',
                has_header: true,
            }
        );
        assert_eq!(parsed_tsv.slots.len(), 4);
        let tsv_mappings = default_slot_mappings(&parsed_tsv.slots);
        let (tsv_preview, _) = build_import_preview(
            "accounts.tsv",
            &parsed_tsv,
            &tsv_mappings,
            &ImportOptions {
                csv_has_header: true,
                destination: ImportDestination::ExistingHierarchy,
                skip_exact_duplicates: true,
            },
            "导入 · 2026-12-26",
            &db,
        )
        .unwrap();
        assert_eq!(
            tsv_preview.slots[2].sample.as_deref(),
            Some(REDACTED_SAMPLE)
        );

        {
            let mut root = db.root_mut();
            let mut dual = root.add_entry();
            dual.set_unprotected(fields::TITLE, "Dual Password");
            dual.set_protected(fields::PASSWORD, "synthetic-primary-pw");
            dual.set_protected("password", "synthetic-secondary-pw");
        }
        let audit = audit_csv_export(&db);
        assert_eq!(audit.omitted_extended_entries, 1);

        let mut note_db = Database::new();
        note_db.config.version = DatabaseVersion::KDB4(1);
        note_db.config.kdf_config = KdfConfig::Aes { rounds: 10 };
        {
            let mut root = note_db.root_mut();
            let mut note = root.add_entry();
            note.set_unprotected(fields::TITLE, "Recovery Phrase");
            note.set_unprotected(fields::NOTES, "alpha beta gamma");
            note.set_unprotected("Keeva.Type", "secureNote");
        }
        let exported_note_csv = export_csv(&note_db);
        let reimported = parse_import_source(&exported_note_csv, Some("notes.csv")).unwrap();
        let reimport_mappings = default_slot_mappings(&reimported.slots);
        let (note_preview, _) = build_import_preview(
            "notes.csv",
            &reimported,
            &reimport_mappings,
            &ImportOptions {
                csv_has_header: true,
                destination: ImportDestination::NewGroup {
                    name: "导入 · 2026-12-26".into(),
                },
                skip_exact_duplicates: true,
            },
            "导入 · 2026-12-26",
            &note_db,
        )
        .unwrap();
        assert_eq!(note_preview.duplicate_count, 1);
        assert_eq!(note_preview.importable_entries, 0);

        let export_data = br#"{
          "accounts": [{
            "vaults": [{
              "attrs": { "name": "Ops" },
              "items": [
                {
                  "categoryUuid": "001",
                  "overview": { "title": "Public Entry" },
                  "details": {
                    "loginFields": [{ "designation": "username", "value": "guest" }],
                    "documentAttributes": { "documentId": "doc1", "fileName": "readme.txt" }
                  }
                },
                {
                  "categoryUuid": "001",
                  "overview": { "title": "Prod Bastion" },
                  "details": {
                    "loginFields": [{ "designation": "username", "value": "root" }],
                    "documentAttributes": { "documentId": "doc10", "fileName": "id_ed25519" }
                  }
                }
              ]
            }]
          }]
        }"#;
        let zip = build_stored_zip_test(&[
            ("export.data", export_data),
            ("files/doc10__id_ed25519", b"SYNTHETIC-BASTION-SSH-KEY"),
        ]);
        let parsed_1pux = parse_import_source(&zip, Some("ops.1pux")).unwrap();
        let mappings_1pux = default_slot_mappings(&parsed_1pux.slots);
        let (preview_1pux, plan_1pux) = build_import_preview(
            "ops.1pux",
            &parsed_1pux,
            &mappings_1pux,
            &ImportOptions {
                csv_has_header: true,
                destination: ImportDestination::ExistingHierarchy,
                skip_exact_duplicates: true,
            },
            "导入 · 2026-12-26",
            &Database::new(),
        )
        .unwrap();
        let public_entry = plan_1pux.groups[0]
            .entries
            .iter()
            .find(|e| e.title == "Public Entry")
            .unwrap();
        assert!(public_entry.attachments.is_empty());
        assert_eq!(
            preview_1pux.slots.iter().find_map(|s| s.unimportable),
            Some(UnimportableReason::AttachmentNotBundled { count: 1 })
        );
    }
}
