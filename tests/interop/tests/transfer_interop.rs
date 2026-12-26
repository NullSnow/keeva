//! End-to-end vault import and export interoperability verified with external `keepassxc-cli`.
use keepass::db::fields;
use keeva_core::{
    Event, ExportFormat, ImportDestination, ImportPhase, inspect_header,
    passkey::crypto::generate_p256_keypair, save,
};
use keeva_keepassxc_interop::{KeePassXc, TempVaultHost, Vault, xml};
use zeroize::Zeroizing;

const PASSWORD: &str = "synthetic transfer interop password";
const SEED: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";

#[test]
fn imported_bitwarden_and_enpass_entries_verify_in_keepassxc_cli() {
    let client = KeePassXc::require();
    let vault = Vault {
        file: "transfer_import.kdbx",
        password: PASSWORD,
        key_file: None,
    };
    let mut host = TempVaultHost::new(&client);
    let session = host.create(vault);

    let kp = generate_p256_keypair().expect("generate synthetic P-256 keypair");
    let pem_escaped = kp.private_key_pem.replace('\n', "\\n");
    let bw_json = Zeroizing::new(format!(
        r#"{{
          "encrypted": false,
          "folders": [{{ "id": "f-ops", "name": "Ops/Prod" }}],
          "items": [
            {{
              "type": 1,
              "folderId": "f-ops",
              "name": "Cloudflare",
              "notes": "primary dns",
              "login": {{
                "username": "ops@example.invalid",
                "password": "synthetic-cf-password",
                "totp": "{SEED}",
                "uris": [{{ "uri": "https://dash.cloudflare.com" }}],
                "fido2Credentials": [{{
                  "credentialId": "Y3JlZC1pZC0xMjM0",
                  "keyType": "public-key",
                  "keyAlgorithm": "ECDSA",
                  "keyCurve": "P-256",
                  "keyValue": "{pem_escaped}",
                  "rpId": "cloudflare.com",
                  "userHandle": "dXNlci1oYW5kbGUtMQ",
                  "userName": "ops@example.invalid",
                  "userDisplayName": "Ops Admin"
                }}]
              }},
              "fields": [
                {{ "name": "RecoveryPIN", "value": "synthetic-9988", "type": 1 }}
              ]
            }},
            {{
              "type": 3,
              "name": "Corporate Card",
              "card": {{
                "cardholderName": "Tai Cheng",
                "number": "4111000011112222",
                "expMonth": "08",
                "expYear": "2029",
                "code": "789"
              }}
            }}
          ]
        }}"#
    ));
    client.write("bitwarden.json", bw_json.as_bytes());

    let pick = host
        .core
        .workspace_import_pick_file(&session)
        .expect("start bitwarden import");
    host.drive_with_picks(pick, &["bitwarden.json"]);
    let status = host
        .core
        .workspace_transfer_status(&session)
        .expect("transfer status");
    assert!(matches!(status.import_phase, ImportPhase::Staged { .. }));

    let commit = host
        .core
        .workspace_commit_import(&session, Some("ImportedBW".into()))
        .expect("commit bitwarden import");
    let events = host.drive(commit);
    assert!(events.iter().any(|e| matches!(
        e,
        Event::Save(save::Event::ImportSaved {
            imported_entries: 2,
            ..
        })
    )));
    host.lock();

    // External keepassxc-cli reads imported standard, TOTP, passkey, card, and hidden fields
    client.check_fields(
        vault,
        "ImportedBW/Ops/Prod/Cloudflare",
        &[
            (fields::USERNAME, "ops@example.invalid"),
            (fields::PASSWORD, "synthetic-cf-password"),
            (fields::URL, "https://dash.cloudflare.com"),
            (fields::NOTES, "primary dns"),
            ("KPEX_PASSKEY_RELYING_PARTY", "cloudflare.com"),
            ("RecoveryPIN", "synthetic-9988"),
        ],
    );
    client.check_fields(
        vault,
        "ImportedBW/Corporate Card",
        &[
            ("Cardholder", "Tai Cheng"),
            ("CardNumber", "4111000011112222"),
            ("ExpiryDate", "08/2029"),
            ("SecurityCode", "789"),
        ],
    );

    let totp_out = client.show_totp(vault, "ImportedBW/Ops/Prod/Cloudflare");
    let totp_str = std::str::from_utf8(&totp_out).unwrap().trim();
    assert_eq!(totp_str.len(), 6);
    assert!(totp_str.chars().all(|c| c.is_ascii_digit()));

    // Verify ProtectInMemory="True" on secret fields via keepassxc-cli XML export
    let exported_xml = client.export(vault);
    let parsed_xml = xml::parse_vault(std::str::from_utf8(&exported_xml).unwrap());
    let cf_xml = parsed_xml.entry_by_title("Cloudflare");
    assert!(cf_xml.field(fields::PASSWORD).protect_in_memory);
    assert!(cf_xml.field("otp").protect_in_memory);
    assert!(
        cf_xml
            .field("KPEX_PASSKEY_PRIVATE_KEY_PEM")
            .protect_in_memory
    );
    assert!(cf_xml.field("RecoveryPIN").protect_in_memory);
    let card_xml = parsed_xml.entry_by_title("Corporate Card");
    assert!(card_xml.field("CardNumber").protect_in_memory);
    assert!(card_xml.field("SecurityCode").protect_in_memory);
}

#[test]
fn kdbx_backup_and_slash_escaped_csv_export_round_trip_with_keepassxc_cli() {
    let client = KeePassXc::require();
    let keyed_vault = Vault {
        file: "source_keyed.kdbx",
        password: PASSWORD,
        key_file: Some("source.keyx"),
    };
    let backup_vault = Vault {
        file: "backup_copy.kdbx",
        password: PASSWORD,
        key_file: Some("source.keyx"),
    };
    let mut host = TempVaultHost::new(&client);
    let session = host.create(keyed_vault);

    // Import an Enpass JSON with both a standard subgroup ("Deploy") and a literal-slash folder ("CI/CD")
    let enpass_json = br#"{
      "folders": [
        { "uuid": "f-root", "title": "Platform", "parent_uuid": "" },
        { "uuid": "f-deploy", "title": "Deploy", "parent_uuid": "f-root" },
        { "uuid": "f-cicd", "title": "CI/CD", "parent_uuid": "f-root" }
      ],
      "items": [
        {
          "uuid": "item-1",
          "title": "Artifact Signer",
          "category": "login",
          "folders": ["f-deploy"],
          "fields": [
            { "label": "Username", "type": "username", "value": "signer-bot", "sensitive": 0 },
            { "label": "Password", "type": "password", "value": "synthetic-signer-secret", "sensitive": 1 }
          ]
        },
        {
          "uuid": "item-2",
          "title": "Build Runner",
          "category": "login",
          "folders": ["f-cicd"],
          "fields": [
            { "label": "Username", "type": "username", "value": "runner-bot", "sensitive": 0 },
            { "label": "Password", "type": "password", "value": "synthetic-runner-secret", "sensitive": 1 },
            { "label": "Website", "type": "url", "value": "https://ci.example.invalid", "sensitive": 0 }
          ]
        }
      ]
    }"#;
    client.write("enpass.json", enpass_json);
    let pick_ep = host.core.workspace_import_pick_file(&session).unwrap();
    host.drive_with_picks(pick_ep, &["enpass.json"]);
    host.core
        .workspace_import_set_options(&session, ImportDestination::ExistingHierarchy, true)
        .unwrap();
    let commit_ep = host.core.workspace_commit_import(&session, None).unwrap();
    host.drive(commit_ep);

    // Add a binary attachment to Artifact Signer
    let signer_id = host.entry_by_title(&session, "Artifact Signer").id;
    let draft = host.edit(&session, &signer_id);
    let draft = host.add_attachment(&draft.revision, "cert.bin", &[0xde, 0xad, 0xbe, 0xef]);
    host.save(&draft.revision);

    // Audit reflects 2 entries and 1 attachment omitted from CSV
    let status = host.core.workspace_transfer_status(&session).unwrap();
    assert_eq!(status.csv_export_audit.exportable_entries, 2);
    assert_eq!(status.csv_export_audit.omitted_attachments, 1);

    // 1-click KDBX 4.1 backup (no password re-entry) preserves keyfile, entries, and attachments
    let export_kdbx = host
        .core
        .workspace_export_vault(&session, ExportFormat::Kdbx, None)
        .unwrap();
    let kdbx_events = host.drive_with_picks(export_kdbx, &[backup_vault.file]);
    assert!(kdbx_events.contains(&Event::VaultExported(ExportFormat::Kdbx)));
    assert_eq!(inspect_header(&client.read(backup_vault.file)), Ok(1));
    assert_eq!(client.db_info_status(backup_vault), Some(0));
    assert_eq!(
        client.db_info_status(Vault {
            key_file: None,
            ..backup_vault
        }),
        Some(1)
    );
    client.check_fields(
        backup_vault,
        "Platform/Deploy/Artifact Signer",
        &[
            (fields::USERNAME, "signer-bot"),
            (fields::PASSWORD, "synthetic-signer-secret"),
        ],
    );
    client.check_attachment(
        backup_vault,
        "Platform/Deploy/Artifact Signer",
        "cert.bin",
        &[0xde, 0xad, 0xbe, 0xef],
    );
    let backup_xml = client.export(backup_vault);
    let backup_parsed = xml::parse_vault(std::str::from_utf8(&backup_xml).unwrap());
    assert_eq!(
        backup_parsed
            .entry_by_title("Build Runner")
            .field(fields::USERNAME)
            .value
            .as_str(),
        "runner-bot"
    );

    // CSV export requires master password and escapes literal `/` in "CI/CD" as "Platform/CI\/CD"
    let export_csv_reply = host
        .core
        .workspace_export_vault(
            &session,
            ExportFormat::Csv,
            Some(Zeroizing::new(PASSWORD.to_owned())),
        )
        .unwrap();
    let csv_events = host.drive_with_picks(export_csv_reply, &["exported.csv"]);
    assert!(csv_events.contains(&Event::VaultExported(ExportFormat::Csv)));
    host.lock();

    // Re-import exported.csv into a fresh vault under ExistingHierarchy and confirm group "CI/CD" is not split!
    let dest_vault = Vault {
        file: "csv_reimport.kdbx",
        password: PASSWORD,
        key_file: None,
    };
    let mut host2 = TempVaultHost::new(&client);
    let session2 = host2.create(dest_vault);
    let pick_csv = host2.core.workspace_import_pick_file(&session2).unwrap();
    host2.drive_with_picks(pick_csv, &["exported.csv"]);
    host2
        .core
        .workspace_import_set_options(&session2, ImportDestination::ExistingHierarchy, true)
        .unwrap();
    let commit_csv = host2.core.workspace_commit_import(&session2, None).unwrap();
    host2.drive(commit_csv);
    host2.lock();

    let reopened = client.read_vault(dest_vault);
    let root = reopened.root();
    let platform_group = root
        .group_by_name("Platform")
        .expect("Platform group preserved");
    let cicd_group = platform_group
        .group_by_name("CI/CD")
        .expect("literal slash in CI/CD group preserved across CSV round-trip");
    let runner = cicd_group
        .entry_by_name("Build Runner")
        .expect("Build Runner inside CI/CD");
    assert_eq!(runner.get_username(), Some("runner-bot"));
    assert_eq!(runner.get_password(), Some("synthetic-runner-secret"));
}
