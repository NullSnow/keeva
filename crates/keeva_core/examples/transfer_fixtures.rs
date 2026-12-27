//! 生成导入与导出手工验收用的合成测试夹具（全部写入指定目录，默认 `target/transfer-fixtures`）。
//! 用法：cargo run -p keeva_core --example transfer_fixtures -- [输出目录]

use std::io::Write as _;
use std::path::{Path, PathBuf};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use flate2::{Compression, write::DeflateEncoder};
use keepass::{
    Database, DatabaseKey,
    config::{DatabaseVersion, KdfConfig},
    db::{Value, fields},
};
use keeva_core::{
    passkey::{PasskeyRecord, crypto::generate_p256_keypair, write_record},
    transfer::{
        ImportDestination, ImportOptions, SourceKind, TransferError, audit_csv_export,
        build_import_preview, default_slot_mappings, parse_import_source,
    },
};
use serde_json::json;

const ZIP_LOCAL_HEADER_SIG: u32 = 0x0403_4b50;
const ZIP_CENTRAL_HEADER_SIG: u32 = 0x0201_4b50;
const ZIP_EOCD_SIG: u32 = 0x0605_4b50;
const ZIP_METHOD_DEFLATE: u16 = 8;

fn main() {
    let out_dir = std::env::args_os()
        .nth(1)
        .map_or_else(|| PathBuf::from("target/transfer-fixtures"), PathBuf::from);
    std::fs::create_dir_all(&out_dir).expect("create fixture directory");

    let keypair = generate_p256_keypair().expect("generate synthetic p256 keypair");
    let db = write_synthetic_vault(&out_dir, &keypair.private_key_pem);
    write_chrome_csv(&out_dir, &db);
    write_headerless_csv(&out_dir, &db);
    write_keepassxc_semicolon_csv(&out_dir, &db);
    write_bitwarden_json(&out_dir, &db, &keypair.private_key_pem);
    write_onepassword_1pux(&out_dir, &db);
    write_enpass_json(&out_dir, &db);
    write_encrypted_bitwarden_json(&out_dir);
}

fn write_file_checked(dir: &Path, name: &str, bytes: &[u8]) {
    let path = dir.join(name);
    std::fs::write(path, bytes).expect("write fixture file");
}

fn write_synthetic_vault(out_dir: &Path, passkey_pem: &zeroize::Zeroizing<String>) -> Database {
    let mut db = Database::new();
    db.config.version = DatabaseVersion::KDB4(1);
    db.config.kdf_config = KdfConfig::Aes { rounds: 10 };

    {
        let mut root = db.root_mut();
        root.name = "导入导出验收库".into();

        let mut cf = root.add_entry();
        cf.set_unprotected(fields::TITLE, "Synthetic Cloudflare");
        cf.set_unprotected(fields::USERNAME, "ops@example.invalid");
        cf.set_protected(fields::PASSWORD, "SYNTHETIC_CF_TOKEN");
        cf.set_unprotected(fields::URL, "https://dash.example.invalid");
        cf.set_unprotected(fields::NOTES, "主控台合成账号");

        let mut work = root.add_group();
        work.name = "Work".into();

        let mut pk_entry = work.add_entry();
        pk_entry.set_unprotected(fields::TITLE, "Synthetic Passkey Portal");
        pk_entry.set_unprotected(fields::USERNAME, "passkey@example.invalid");
        pk_entry.set_protected(fields::PASSWORD, "SYNTHETIC_PORTAL_PW");
        pk_entry.set_unprotected(fields::URL, "https://login.example.invalid");
        pk_entry.set_unprotected("Environment", "Staging");
        let cred_id = b"synthetic-cred-01".to_vec();
        let user_handle = b"synthetic-user-01".to_vec();
        let record = PasskeyRecord {
            credential_id_b64: URL_SAFE_NO_PAD.encode(&cred_id),
            credential_id: cred_id,
            rp_id: "example.invalid".into(),
            user_handle_b64: URL_SAFE_NO_PAD.encode(&user_handle),
            user_handle,
            username: "passkey@example.invalid".into(),
            user_display_name: Some("Synthetic Passkey User".into()),
            private_key_pem: passkey_pem.clone(),
        };
        write_record(&mut pk_entry, &record);

        let mut ops = work.add_group();
        ops.name = "运维".into();
        let mut bastion = ops.add_entry();
        bastion.set_unprotected(fields::TITLE, "Synthetic Bastion");
        bastion.set_unprotected(fields::USERNAME, "ops-admin");
        bastion.set_protected(fields::PASSWORD, "SYNTHETIC_BASTION_PW");
        bastion.set_unprotected("Region", "ap-east-1");
        bastion.add_attachment(
            "bastion-guide.txt",
            Value::unprotected(b"synthetic bastion runbook\n".to_vec()),
        );

        let mut personal = root.add_group();
        personal.name = "Personal".into();
        let mut note = personal.add_entry();
        note.set_unprotected(fields::TITLE, "Synthetic Recovery Note");
        note.set_unprotected(fields::NOTES, "仅供导入导出跳重与导出审计验收。");
    }

    let audit = audit_csv_export(&db);
    assert_eq!(audit.exportable_entries, 4);
    assert_eq!(audit.omitted_passkeys, 1);
    assert_eq!(audit.omitted_attachments, 1);
    assert_eq!(audit.omitted_extended_entries, 2);

    let key = DatabaseKey::new().with_password("synthetic-fixture-only");
    let mut bytes = Vec::new();
    db.save(&mut bytes, key).expect("encode synthetic kdbx");
    assert_eq!(
        parse_import_source(&bytes, Some("00-synthetic-vault.kdbx")),
        Err(TransferError::KdbxFileUseVaultOpen)
    );
    write_file_checked(out_dir, "00-synthetic-vault.kdbx", &bytes);
    db
}

fn write_chrome_csv(out_dir: &Path, existing_db: &Database) {
    let csv = concat!(
        "name,url,username,password,otpauth,note,timeLastUsed\n",
        "Synthetic Cloudflare,https://dash.example.invalid,ops@example.invalid,SYNTHETIC_CF_TOKEN,,主控台合成账号,1735190400\n",
        "Synthetic GitHub,https://github.example.invalid,dev@example.invalid,SYNTHETIC_GH_SECRET,otpauth://totp/GitHub:dev@example.invalid?secret=JBSWY3DPEHPK3PXP&issuer=GitHub,代码托管合成账号,1735190500\n",
        "\n",
        "Synthetic Broken OTP,https://otp.example.invalid,otp@example.invalid,SYNTHETIC_OTP_PW,otpauth://hotp/Broken?secret=00118899,含无效验证码样本,1735190600\n",
        ",,,,,,1735190700\n",
    );
    let source =
        parse_import_source(csv.as_bytes(), Some("01-chrome-with-anomalies.csv")).expect("parse");
    let mappings = default_slot_mappings(&source.slots);
    let options = ImportOptions {
        csv_has_header: true,
        destination: ImportDestination::NewGroup {
            name: "导入 · 2026-12-27".into(),
        },
        skip_exact_duplicates: true,
    };
    let (preview, _) = build_import_preview(
        "01-chrome-with-anomalies.csv",
        &source,
        &mappings,
        &options,
        "导入 · 2026-12-27",
        existing_db,
    )
    .expect("preview chrome csv");
    assert!(preview.is_csv && preview.csv_has_header);
    assert_eq!(preview.duplicate_count, 1);
    assert_eq!(preview.anomalies.len(), 2);
    assert_eq!(preview.importable_entries, 2);
    write_file_checked(out_dir, "01-chrome-with-anomalies.csv", csv.as_bytes());
}

fn write_headerless_csv(out_dir: &Path, existing_db: &Database) {
    let csv = concat!(
        "https://gitlab.example.invalid,ci@example.invalid,SYNTHETIC_CI_PW,无表头第一行\n",
        "https://registry.example.invalid,pkg@example.invalid,SYNTHETIC_PKG_PW,无表头第二行\n",
    );
    let source =
        parse_import_source(csv.as_bytes(), Some("02-headerless-accounts.csv")).expect("parse");
    assert_eq!(
        source.kind,
        SourceKind::Csv {
            delimiter: b',',
            has_header: false,
        }
    );
    let mappings = default_slot_mappings(&source.slots);
    let options = ImportOptions {
        csv_has_header: false,
        destination: ImportDestination::NewGroup {
            name: "导入 · 2026-12-27".into(),
        },
        skip_exact_duplicates: true,
    };
    let (preview, _) = build_import_preview(
        "02-headerless-accounts.csv",
        &source,
        &mappings,
        &options,
        "导入 · 2026-12-27",
        existing_db,
    )
    .expect("preview headerless csv");
    assert!(!preview.csv_has_header);
    assert_eq!(preview.importable_entries, 2);
    write_file_checked(out_dir, "02-headerless-accounts.csv", csv.as_bytes());
}

fn write_keepassxc_semicolon_csv(out_dir: &Path, existing_db: &Database) {
    let csv = concat!(
        "\"Group\";\"Title\";\"Username\";\"Password\";\"URL\";\"Notes\"\n",
        "\"Work/研发\\/核心/后端\";\"Synthetic Registry\";\"release-bot\";\"SYNTHETIC_REG_PW\";\"https://cr.example.invalid\";\"含字面斜杠的嵌套分组样本\"\n",
    );
    let source = parse_import_source(csv.as_bytes(), Some("03-keepassxc-semicolon-groups.csv"))
        .expect("parse semicolon csv");
    assert_eq!(
        source.kind,
        SourceKind::Csv {
            delimiter: b';',
            has_header: true,
        }
    );
    let mappings = default_slot_mappings(&source.slots);
    let options = ImportOptions {
        csv_has_header: true,
        destination: ImportDestination::ExistingHierarchy,
        skip_exact_duplicates: true,
    };
    let (preview, plan) = build_import_preview(
        "03-keepassxc-semicolon-groups.csv",
        &source,
        &mappings,
        &options,
        "导入 · 2026-12-27",
        existing_db,
    )
    .expect("preview semicolon csv");
    assert_eq!(preview.importable_entries, 1);
    assert_eq!(plan.groups[0].groups[0].name, "研发/核心");
    write_file_checked(out_dir, "03-keepassxc-semicolon-groups.csv", csv.as_bytes());
}

fn write_bitwarden_json(
    out_dir: &Path,
    existing_db: &Database,
    passkey_pem: &zeroize::Zeroizing<String>,
) {
    let payload = json!({
        "encrypted": false,
        "folders": [
            { "id": "folder-cloud", "name": "Work/Cloud" },
            { "id": "folder-fin", "name": "Personal/Finance" }
        ],
        "items": [
            {
                "id": "bw-item-1",
                "folderId": "folder-cloud",
                "type": 1,
                "name": "Synthetic AWS Console",
                "notes": "Bitwarden 登录与通行密钥样本",
                "login": {
                    "username": "cloud-admin@example.invalid",
                    "password": "SYNTHETIC_BW_LOGIN_PW",
                    "totp": "JBSWY3DPEHPK3PXP",
                    "uris": [
                        { "uri": "https://console.example.invalid" },
                        { "uri": "https://signin.example.invalid" }
                    ],
                    "fido2Credentials": [
                        {
                            "credentialId": URL_SAFE_NO_PAD.encode(b"bw-synthetic-cred-id"),
                            "keyType": "public-key",
                            "keyAlgorithm": "ECDSA",
                            "keyCurve": "P-256",
                            "keyValue": passkey_pem.as_str(),
                            "rpId": "console.example.invalid",
                            "userHandle": URL_SAFE_NO_PAD.encode(b"bw-synthetic-user"),
                            "userName": "cloud-admin@example.invalid",
                            "userDisplayName": "Cloud Admin"
                        }
                    ]
                },
                "fields": [
                    { "name": "AccountId", "value": "000012345678", "type": 0 },
                    { "name": "RecoveryPin", "value": "SYNTHETIC_PIN_9900", "type": 1 }
                ]
            },
            {
                "id": "bw-item-2",
                "folderId": "folder-fin",
                "type": 3,
                "name": "Synthetic Corporate Card",
                "card": {
                    "cardholderName": "Test Operator",
                    "brand": "Visa",
                    "number": "4111111111111111",
                    "expMonth": "8",
                    "expYear": "2029",
                    "code": "000"
                }
            },
            {
                "id": "bw-item-3",
                "type": 4,
                "name": "Synthetic Test Identity",
                "identity": {
                    "firstName": "San",
                    "lastName": "Zhang",
                    "passportNumber": "SYNTHETIC-ID-0001",
                    "email": "san.zhang@example.invalid",
                    "phone": "+86 00000000000"
                }
            },
            {
                "id": "bw-item-4",
                "folderId": "folder-cloud",
                "type": 5,
                "name": "Synthetic Deploy Key",
                "sshKey": {
                    "privateKey": "SYNTHETIC_SSH_PRIVATE_KEY_PLACEHOLDER",
                    "publicKey": "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAISyntheticTestOnly",
                    "keyFingerprint": "SHA256:SyntheticFingerprintOnly"
                }
            },
            {
                "id": "bw-item-5",
                "type": 2,
                "name": "Synthetic Architecture Memo",
                "notes": "Bitwarden 安全笔记模板样本。",
                "secureNote": { "type": 0 }
            }
        ]
    });
    let bytes = serde_json::to_vec_pretty(&payload).expect("serialize bitwarden json");
    let source =
        parse_import_source(&bytes, Some("04-bitwarden-full.json")).expect("parse bitwarden");
    assert_eq!(source.kind, SourceKind::BitwardenJson);
    let mappings = default_slot_mappings(&source.slots);
    let options = ImportOptions {
        csv_has_header: false,
        destination: ImportDestination::ExistingHierarchy,
        skip_exact_duplicates: true,
    };
    let (preview, _) = build_import_preview(
        "04-bitwarden-full.json",
        &source,
        &mappings,
        &options,
        "导入 · 2026-12-27",
        existing_db,
    )
    .expect("preview bitwarden");
    assert_eq!(preview.importable_entries, 5);
    write_file_checked(out_dir, "04-bitwarden-full.json", &bytes);
}

fn write_onepassword_1pux(out_dir: &Path, existing_db: &Database) {
    let export_data = json!({
        "accounts": [
            {
                "attrs": { "name": "Synthetic Team" },
                "vaults": [
                    {
                        "attrs": { "name": "Infra" },
                        "items": [
                            {
                                "categoryUuid": "001",
                                "state": "active",
                                "overview": {
                                    "title": "Synthetic 1P Dashboard",
                                    "url": "https://1p.example.invalid",
                                    "urls": [
                                        { "u": "https://1p.example.invalid" },
                                        { "u": "https://sso.example.invalid" }
                                    ],
                                    "tags": ["核心", "合成"]
                                },
                                "details": {
                                    "notesPlain": "含内置附件与无法导入通行密钥提示。",
                                    "passkeys": [{ "rpId": "1p.example.invalid" }],
                                    "loginFields": [
                                        { "name": "username", "designation": "username", "value": "admin@example.invalid" },
                                        { "name": "password", "designation": "password", "value": "SYNTHETIC_1P_PW" }
                                    ],
                                    "sections": [
                                        {
                                            "title": "Security",
                                            "name": "sec",
                                            "fields": [
                                                { "id": "totp", "title": "one-time password", "value": { "totp": "JBSWY3DPEHPK3PXP" } },
                                                { "id": "env", "title": "Cluster", "value": { "string": "prod-cn" } },
                                                { "id": "token", "title": "BackupToken", "value": { "concealed": "SYNTHETIC_BACKUP_TOKEN" } },
                                                { "id": "doc", "title": "RecoveryFile", "value": { "file": { "documentId": "doc01", "fileName": "recovery-codes.txt" } } }
                                            ]
                                        }
                                    ]
                                }
                            },
                            {
                                "categoryUuid": "106",
                                "state": "active",
                                "overview": { "title": "Synthetic Core Server" },
                                "details": {
                                    "sections": [
                                        {
                                            "title": "Server",
                                            "fields": [
                                                { "id": "hostname", "title": "Host", "value": { "string": "10.0.0.10" } },
                                                { "id": "port", "title": "Port", "value": { "string": "2222" } },
                                                { "id": "private_key", "title": "Private Key", "value": { "concealed": "SYNTHETIC_1P_SERVER_KEY" } },
                                                { "id": "missing_file", "title": "MissingCert", "value": { "file": { "documentId": "doc_missing", "fileName": "unbundled.pem" } } }
                                            ]
                                        }
                                    ]
                                }
                            }
                        ]
                    },
                    {
                        "attrs": { "name": "Personal" },
                        "items": [
                            {
                                "categoryUuid": "002",
                                "state": "active",
                                "overview": { "title": "Synthetic Travel Card" },
                                "details": {
                                    "sections": [
                                        {
                                            "title": "Card",
                                            "fields": [
                                                { "id": "cardholder", "title": "cardholder name", "value": { "string": "Test Traveler" } },
                                                { "id": "ccnum", "title": "number", "value": { "creditCardNumber": "5555555555554444" } },
                                                { "id": "expiry", "title": "valid thru", "value": { "monthYear": 202812 } },
                                                { "id": "cvv", "title": "verification number", "value": { "concealed": "123" } }
                                            ]
                                        }
                                    ]
                                }
                            },
                            {
                                "categoryUuid": "004",
                                "state": "active",
                                "overview": { "title": "Synthetic Profile" },
                                "details": {
                                    "sections": [
                                        {
                                            "title": "Identification",
                                            "fields": [
                                                { "id": "firstname", "title": "first name", "value": { "string": "Li" } },
                                                { "id": "lastname", "title": "last name", "value": { "string": "Si" } },
                                                { "id": "number", "title": "id number", "value": { "concealed": "SYNTHETIC-ID-9988" } },
                                                { "id": "birthdate", "title": "birth date", "value": { "string": "1995-06-15" } }
                                            ]
                                        }
                                    ]
                                }
                            },
                            {
                                "categoryUuid": "003",
                                "state": "archived",
                                "overview": { "title": "Synthetic Archived Note" },
                                "details": {
                                    "notesPlain": "已归档的 1Password 备注样本。"
                                }
                            }
                        ]
                    }
                ]
            }
        ]
    });
    let export_bytes = serde_json::to_vec_pretty(&export_data).expect("serialize 1pux json");
    let attachment_bytes = b"SYNTHETIC-RECOVERY-CODE-0001\nSYNTHETIC-RECOVERY-CODE-0002\n";
    let zip_bytes = build_deflated_zip(&[
        ("export.attributes", br#"{"version":3}"#),
        ("export.data", &export_bytes),
        ("files/doc01__recovery-codes.txt", attachment_bytes),
    ]);

    let source = parse_import_source(&zip_bytes, Some("05-onepassword-export.1pux"))
        .expect("parse 1pux fixture");
    assert_eq!(source.kind, SourceKind::OnePassword1Pux);
    let unimportable_count = source
        .slots
        .iter()
        .filter(|slot| slot.unimportable.is_some())
        .count();
    assert_eq!(unimportable_count, 2);
    let mappings = default_slot_mappings(&source.slots);
    let options = ImportOptions {
        csv_has_header: false,
        destination: ImportDestination::ExistingHierarchy,
        skip_exact_duplicates: true,
    };
    let (preview, _) = build_import_preview(
        "05-onepassword-export.1pux",
        &source,
        &mappings,
        &options,
        "导入 · 2026-12-27",
        existing_db,
    )
    .expect("preview 1pux");
    assert_eq!(preview.importable_entries, 5);
    assert_eq!(preview.importable_attachments, 1);
    write_file_checked(out_dir, "05-onepassword-export.1pux", &zip_bytes);
}

fn write_enpass_json(out_dir: &Path, existing_db: &Database) {
    let payload = json!({
        "folders": [
            { "uuid": "f-work", "title": "Work", "parent_uuid": "" },
            { "uuid": "f-plat", "title": "研发/平台", "parent_uuid": "f-work" }
        ],
        "items": [
            {
                "uuid": "ep-1",
                "title": "Synthetic Enpass SSO",
                "category": "login",
                "template_type": "login.default",
                "folders": ["f-plat"],
                "note": "同时含用户名与邮箱字段以及未随包导出的附件记录。",
                "attachments": [{ "name": "unbundled-token.bin" }],
                "fields": [
                    { "uid": 1, "label": "Username", "type": "username", "sensitive": 0, "value": "enpass-handle" },
                    { "uid": 2, "label": "E-mail", "type": "email", "sensitive": 0, "value": "enpass@example.invalid" },
                    { "uid": 3, "label": "Password", "type": "password", "sensitive": 1, "value": "SYNTHETIC_ENPASS_PW" },
                    { "uid": 4, "label": "Website", "type": "url", "sensitive": 0, "value": "https://sso.enpass.example.invalid" },
                    { "uid": 5, "label": "TOTP", "type": "totp", "sensitive": 1, "value": "JBSWY3DPEHPK3PXP" },
                    { "uid": 6, "label": "Security Answer", "type": "text", "sensitive": 1, "value": "SYNTHETIC_ANSWER" }
                ]
            },
            {
                "uuid": "ep-2",
                "title": "Synthetic Enpass Card",
                "category": "creditcard",
                "template_type": "finance.creditcard",
                "fields": [
                    { "uid": 1, "label": "Cardholder", "type": "cardholder", "sensitive": 0, "value": "Enpass Holder" },
                    { "uid": 2, "label": "Number", "type": "ccnum", "sensitive": 1, "value": "4000000000000002" },
                    { "uid": 3, "label": "Expiry", "type": "ccexp", "sensitive": 0, "value": "11/2030" },
                    { "uid": 4, "label": "CVC", "type": "cvc", "sensitive": 1, "value": "999" }
                ]
            }
        ]
    });
    let bytes = serde_json::to_vec_pretty(&payload).expect("serialize enpass json");
    let source =
        parse_import_source(&bytes, Some("06-enpass-export.json")).expect("parse enpass json");
    assert_eq!(source.kind, SourceKind::EnpassJson);
    assert_eq!(
        source
            .slots
            .iter()
            .filter(|slot| slot.unimportable.is_some())
            .count(),
        1
    );
    let mappings = default_slot_mappings(&source.slots);
    let options = ImportOptions {
        csv_has_header: false,
        destination: ImportDestination::ExistingHierarchy,
        skip_exact_duplicates: true,
    };
    let (preview, plan) = build_import_preview(
        "06-enpass-export.json",
        &source,
        &mappings,
        &options,
        "导入 · 2026-12-27",
        existing_db,
    )
    .expect("preview enpass");
    assert_eq!(preview.importable_entries, 2);
    assert_eq!(plan.groups[0].groups[0].name, "研发/平台");
    write_file_checked(out_dir, "06-enpass-export.json", &bytes);
}

fn write_encrypted_bitwarden_json(out_dir: &Path) {
    let payload = json!({
        "encrypted": true,
        "passwordProtected": true,
        "data": "SYNTHETIC_ENCRYPTED_PAYLOAD_NOT_REAL"
    });
    let bytes = serde_json::to_vec_pretty(&payload).expect("serialize encrypted json");
    assert_eq!(
        parse_import_source(&bytes, Some("07-encrypted-bitwarden-error.json")),
        Err(TransferError::EncryptedExportUnsupported)
    );
    write_file_checked(out_dir, "07-encrypted-bitwarden-error.json", &bytes);
}

fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn build_deflated_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();

    for &(name, payload) in entries {
        let local_offset = u32::try_from(out.len()).expect("local offset fits u32");
        let crc = crc32_ieee(payload);
        let uncompressed_len = u32::try_from(payload.len()).expect("uncompressed fits u32");
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(payload).expect("deflate payload");
        let compressed = encoder.finish().expect("finish deflate");
        let compressed_len = u32::try_from(compressed.len()).expect("compressed fits u32");
        let name_bytes = name.as_bytes();
        let name_len = u16::try_from(name_bytes.len()).expect("name fits u16");

        out.extend_from_slice(&ZIP_LOCAL_HEADER_SIG.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&ZIP_METHOD_DEFLATE.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&compressed_len.to_le_bytes());
        out.extend_from_slice(&uncompressed_len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&compressed);

        cd.extend_from_slice(&ZIP_CENTRAL_HEADER_SIG.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&ZIP_METHOD_DEFLATE.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&crc.to_le_bytes());
        cd.extend_from_slice(&compressed_len.to_le_bytes());
        cd.extend_from_slice(&uncompressed_len.to_le_bytes());
        cd.extend_from_slice(&name_len.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&local_offset.to_le_bytes());
        cd.extend_from_slice(name_bytes);
    }

    let cd_offset = u32::try_from(out.len()).expect("cd offset fits u32");
    let cd_size = u32::try_from(cd.len()).expect("cd size fits u32");
    let entry_count = u16::try_from(entries.len()).expect("entry count fits u16");
    out.extend_from_slice(&cd);
    out.extend_from_slice(&ZIP_EOCD_SIG.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&entry_count.to_le_bytes());
    out.extend_from_slice(&entry_count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}
