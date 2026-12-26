//! Bitwarden unencrypted JSON import adapter.

use std::borrow::Cow;
use std::collections::HashMap;

use base64::{
    Engine,
    engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD},
};
use p256::{
    SecretKey,
    pkcs8::{DecodePrivateKey, EncodePrivateKey, LineEnding},
};
use serde_json::{Map, Value};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::passkey::{PasskeyRecord, crypto::decode_private_key_pem};
use crate::template::{Template, TemplateFieldKind};

use super::types::{
    MAX_IMPORT_DEPTH, MAX_IMPORT_ENTRIES, MAX_IMPORT_GROUPS, REDACTED_SAMPLE, RawImportSource,
    RawNamedField, RawRecord, RawValue, SlotId, SourceKind, SourceSlot, TargetSlot, TransferError,
    UnimportableReason,
};

const COMPOSITE_CARD_TARGETS: &[TargetSlot] = &[
    TargetSlot::BankCardFields,
    TargetSlot::CustomProtected,
    TargetSlot::CustomPlain,
    TargetSlot::Notes,
    TargetSlot::Ignore,
];

const COMPOSITE_IDENTITY_TARGETS: &[TargetSlot] = &[
    TargetSlot::IdentityFields,
    TargetSlot::CustomProtected,
    TargetSlot::CustomPlain,
    TargetSlot::Notes,
    TargetSlot::Ignore,
];

const COMPOSITE_SERVER_TARGETS: &[TargetSlot] = &[
    TargetSlot::ServerFields,
    TargetSlot::CustomProtected,
    TargetSlot::CustomPlain,
    TargetSlot::Notes,
    TargetSlot::Ignore,
];

const PASSKEY_TARGETS: &[TargetSlot] = &[TargetSlot::PasskeyBundle, TargetSlot::Ignore];

#[derive(Clone, Copy, PartialEq, Eq)]
enum CanonicalSlot {
    Folder,
    Name,
    LoginUsername,
    LoginPassword,
    LoginPrimaryUri,
    LoginExtraUris,
    LoginTotp,
    Notes,
    Fido2Credentials,
    Card,
    Identity,
    Server,
    Fields,
    FieldsHidden,
    Reprompt,
}

impl CanonicalSlot {
    const ALL: &'static [Self] = &[
        Self::Folder,
        Self::Name,
        Self::LoginUsername,
        Self::LoginPassword,
        Self::LoginPrimaryUri,
        Self::LoginExtraUris,
        Self::LoginTotp,
        Self::Notes,
        Self::Fido2Credentials,
        Self::Card,
        Self::Identity,
        Self::Server,
        Self::Fields,
        Self::FieldsHidden,
        Self::Reprompt,
    ];

    const fn index(self) -> usize {
        match self {
            Self::Folder => 0,
            Self::Name => 1,
            Self::LoginUsername => 2,
            Self::LoginPassword => 3,
            Self::LoginPrimaryUri => 4,
            Self::LoginExtraUris => 5,
            Self::LoginTotp => 6,
            Self::Notes => 7,
            Self::Fido2Credentials => 8,
            Self::Card => 9,
            Self::Identity => 10,
            Self::Server => 11,
            Self::Fields => 12,
            Self::FieldsHidden => 13,
            Self::Reprompt => 14,
        }
    }

    const fn source_name(self) -> &'static str {
        match self {
            Self::Folder => "folder",
            Self::Name => "name",
            Self::LoginUsername => "login.username",
            Self::LoginPassword => "login.password",
            Self::LoginPrimaryUri => "login.uris[0]",
            Self::LoginExtraUris => "login.uris[2..]",
            Self::LoginTotp => "login.totp",
            Self::Notes => "notes",
            Self::Fido2Credentials => "fido2Credentials",
            Self::Card => "card",
            Self::Identity => "identity",
            Self::Server => "server",
            Self::Fields => "fields",
            Self::FieldsHidden => "fields.hidden",
            Self::Reprompt => "reprompt",
        }
    }

    const fn default_target(self) -> TargetSlot {
        match self {
            Self::Folder => TargetSlot::GroupPath,
            Self::Name => TargetSlot::Title,
            Self::LoginUsername => TargetSlot::Username,
            Self::LoginPassword => TargetSlot::Password,
            Self::LoginPrimaryUri => TargetSlot::Url,
            Self::LoginExtraUris => TargetSlot::CustomPlain,
            Self::LoginTotp => TargetSlot::Totp,
            Self::Notes => TargetSlot::Notes,
            Self::Fido2Credentials => TargetSlot::PasskeyBundle,
            Self::Card => TargetSlot::BankCardFields,
            Self::Identity => TargetSlot::IdentityFields,
            Self::Server => TargetSlot::ServerFields,
            Self::Fields => TargetSlot::CustomPlain,
            Self::FieldsHidden => TargetSlot::CustomProtected,
            Self::Reprompt => TargetSlot::Ignore,
        }
    }

    const fn source_secret(self) -> bool {
        matches!(
            self,
            Self::LoginPassword
                | Self::LoginTotp
                | Self::Fido2Credentials
                | Self::Card
                | Self::Identity
                | Self::Server
                | Self::FieldsHidden
        )
    }

    fn allowed_targets(self) -> Vec<TargetSlot> {
        match self {
            Self::Fido2Credentials => PASSKEY_TARGETS.to_vec(),
            Self::Card => COMPOSITE_CARD_TARGETS.to_vec(),
            Self::Identity => COMPOSITE_IDENTITY_TARGETS.to_vec(),
            Self::Server => COMPOSITE_SERVER_TARGETS.to_vec(),
            _ => TargetSlot::SCALAR_TARGETS.to_vec(),
        }
    }
}

struct StagedRecord {
    record_label: String,
    template_hint: Option<Template>,
    values: Vec<(CanonicalSlot, RawValue)>,
}

pub fn looks_like_bitwarden_json(root: &Value) -> bool {
    let Some(obj) = root.as_object() else {
        return false;
    };
    if obj.get("encrypted").and_then(Value::as_bool).is_some() {
        return true;
    }
    if obj
        .get("items")
        .and_then(Value::as_array)
        .is_some_and(|items| items.iter().any(looks_like_bitwarden_item))
    {
        return true;
    }
    if obj
        .get("folders")
        .and_then(Value::as_array)
        .is_some_and(|folders| folders.iter().any(looks_like_bitwarden_container))
    {
        return true;
    }
    obj.get("items").is_some_and(Value::is_array)
        && obj
            .get("collections")
            .and_then(Value::as_array)
            .is_some_and(|cols| cols.iter().any(looks_like_bitwarden_container))
}

fn looks_like_bitwarden_item(item: &Value) -> bool {
    item.as_object().is_some_and(|m| {
        m.contains_key("folderId")
            || m.contains_key("login")
            || m.contains_key("card")
            || m.contains_key("identity")
            || m.contains_key("secureNote")
            || m.contains_key("sshKey")
            || m.get("type").is_some_and(|v| v.is_i64() || v.is_u64())
    })
}

fn looks_like_bitwarden_container(entry: &Value) -> bool {
    entry.as_object().is_some_and(|m| {
        m.contains_key("id")
            && m.contains_key("name")
            && !m.contains_key("uuid")
            && !m.contains_key("title")
    })
}

pub fn parse_bitwarden_json(text: &str) -> Result<RawImportSource, TransferError> {
    let body = text.strip_prefix('\u{FEFF}').unwrap_or(text).trim();
    if body.is_empty() {
        return Err(TransferError::EmptySource);
    }
    let root: Value = serde_json::from_str(body).map_err(|_| TransferError::Corrupted)?;
    let Some(root_obj) = root.as_object() else {
        return Err(TransferError::UnrecognizedFormat);
    };

    let encrypted = root_obj.get("encrypted").and_then(Value::as_bool);
    if encrypted == Some(true) {
        return Err(TransferError::EncryptedExportUnsupported);
    }
    if !looks_like_bitwarden_json(&root) {
        return Err(TransferError::UnrecognizedFormat);
    }

    let items = match root_obj.get("items") {
        None | Some(Value::Null) => {
            return Err(if encrypted == Some(false) {
                TransferError::EmptySource
            } else {
                TransferError::UnrecognizedFormat
            });
        }
        Some(Value::Array(arr)) => arr,
        Some(_) => return Err(TransferError::Corrupted),
    };

    if items.len() > MAX_IMPORT_ENTRIES {
        return Err(TransferError::TooManyItems);
    }
    if items.is_empty() {
        return Err(TransferError::EmptySource);
    }

    let folder_map = parse_container_map(root_obj.get("folders"))?;
    let collection_map = parse_container_map(root_obj.get("collections"))?;

    let mut seen_slots = [false; CanonicalSlot::ALL.len()];
    let mut slot_samples: [Option<Zeroizing<String>>; CanonicalSlot::ALL.len()] =
        std::array::from_fn(|_| None);
    let mut total_attachments = 0usize;
    let mut staged_records = Vec::with_capacity(items.len());

    for (idx, item) in items.iter().enumerate() {
        let Some(item_obj) = item.as_object() else {
            return Err(TransferError::Corrupted);
        };
        let mut values = Vec::new();
        let template_hint = detect_template_hint(item_obj);

        if let Some(segs) = resolve_item_group(item_obj, &folder_map, &collection_map) {
            record_slot_value(
                CanonicalSlot::Folder,
                RawValue::GroupSegments(segs),
                &mut values,
                &mut seen_slots,
                &mut slot_samples,
            );
        }

        if let Some(name) = trimmed_non_empty(item_obj.get("name")) {
            record_slot_value(
                CanonicalSlot::Name,
                RawValue::Text(Zeroizing::new(name.to_owned())),
                &mut values,
                &mut seen_slots,
                &mut slot_samples,
            );
        }

        if let Some(login) = item_obj.get("login").and_then(Value::as_object) {
            extract_login_fields(login, &mut values, &mut seen_slots, &mut slot_samples);
        } else if let Some(creds) = item_obj.get("fido2Credentials").and_then(Value::as_array) {
            extract_fido2_credentials(creds, &mut values, &mut seen_slots, &mut slot_samples);
        }

        if let Some(notes) = item_obj
            .get("notes")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            record_slot_value(
                CanonicalSlot::Notes,
                RawValue::Text(Zeroizing::new(notes.to_owned())),
                &mut values,
                &mut seen_slots,
                &mut slot_samples,
            );
        }

        if let Some(card) = item_obj.get("card").and_then(Value::as_object) {
            let card_fields = extract_card_fields(card);
            if !card_fields.is_empty() {
                record_slot_value(
                    CanonicalSlot::Card,
                    RawValue::NamedFields(card_fields),
                    &mut values,
                    &mut seen_slots,
                    &mut slot_samples,
                );
            }
        }

        if let Some(identity) = item_obj.get("identity").and_then(Value::as_object) {
            let identity_fields = extract_identity_fields(identity);
            if !identity_fields.is_empty() {
                record_slot_value(
                    CanonicalSlot::Identity,
                    RawValue::NamedFields(identity_fields),
                    &mut values,
                    &mut seen_slots,
                    &mut slot_samples,
                );
            }
        }

        if let Some(ssh_key) = item_obj.get("sshKey").and_then(Value::as_object) {
            let server_fields = extract_ssh_server_fields(ssh_key);
            if !server_fields.is_empty() {
                record_slot_value(
                    CanonicalSlot::Server,
                    RawValue::NamedFields(server_fields),
                    &mut values,
                    &mut seen_slots,
                    &mut slot_samples,
                );
            }
        }

        if let Some(fields_arr) = item_obj.get("fields").and_then(Value::as_array) {
            let (plain_fields, hidden_fields) = extract_custom_fields(fields_arr);
            if !plain_fields.is_empty() {
                record_slot_value(
                    CanonicalSlot::Fields,
                    RawValue::NamedFields(plain_fields),
                    &mut values,
                    &mut seen_slots,
                    &mut slot_samples,
                );
            }
            if !hidden_fields.is_empty() {
                record_slot_value(
                    CanonicalSlot::FieldsHidden,
                    RawValue::NamedFields(hidden_fields),
                    &mut values,
                    &mut seen_slots,
                    &mut slot_samples,
                );
            }
        }

        if let Some(reprompt) = item_obj
            .get("reprompt")
            .and_then(Value::as_i64)
            .filter(|&v| v != 0)
        {
            record_slot_value(
                CanonicalSlot::Reprompt,
                RawValue::Text(Zeroizing::new(reprompt.to_string())),
                &mut values,
                &mut seen_slots,
                &mut slot_samples,
            );
        }

        if let Some(attachments) = item_obj.get("attachments").and_then(Value::as_array) {
            total_attachments = total_attachments.saturating_add(attachments.len());
        }

        staged_records.push(StagedRecord {
            record_label: format!("条目 #{}", idx + 1),
            template_hint,
            values,
        });
    }

    let mut slot_ids: [Option<SlotId>; CanonicalSlot::ALL.len()] = [None; CanonicalSlot::ALL.len()];
    let mut slots = Vec::new();

    for &canonical in CanonicalSlot::ALL {
        let idx = canonical.index();
        if !seen_slots[idx] {
            continue;
        }
        let id = SlotId(u16::try_from(slots.len()).map_err(|_| TransferError::ResourceLimit)?);
        slot_ids[idx] = Some(id);
        slots.push(SourceSlot {
            id,
            source_name: canonical.source_name().to_owned(),
            column_index: None,
            raw_sample: slot_samples[idx].take(),
            source_secret: canonical.source_secret(),
            default_target: canonical.default_target(),
            allowed_targets: canonical.allowed_targets(),
            unimportable: None,
        });
    }

    if total_attachments > 0 {
        let id = SlotId(u16::try_from(slots.len()).map_err(|_| TransferError::ResourceLimit)?);
        slots.push(SourceSlot {
            id,
            source_name: "attachments".to_owned(),
            column_index: None,
            raw_sample: None,
            source_secret: false,
            default_target: TargetSlot::Ignore,
            allowed_targets: Vec::new(),
            unimportable: Some(UnimportableReason::AttachmentNotBundled {
                count: total_attachments,
            }),
        });
    }

    if slots.is_empty() {
        return Err(TransferError::EmptySource);
    }

    let records = staged_records
        .into_iter()
        .map(|rec| {
            let mapped_values = rec
                .values
                .into_iter()
                .filter_map(|(canonical, val)| slot_ids[canonical.index()].map(|id| (id, val)))
                .collect();
            RawRecord {
                record_label: rec.record_label,
                template_hint: rec.template_hint,
                values: mapped_values,
            }
        })
        .collect();

    Ok(RawImportSource {
        kind: SourceKind::BitwardenJson,
        slots,
        records,
        csv_table: None,
    })
}

fn parse_container_map(raw: Option<&Value>) -> Result<HashMap<String, Vec<String>>, TransferError> {
    let arr = match raw {
        None | Some(Value::Null) => return Ok(HashMap::new()),
        Some(Value::Array(arr)) => arr,
        Some(_) => return Err(TransferError::Corrupted),
    };
    if arr.len() > MAX_IMPORT_GROUPS {
        return Err(TransferError::ResourceLimit);
    }
    let mut map = HashMap::with_capacity(arr.len());
    for entry in arr {
        let Some(obj) = entry.as_object() else {
            return Err(TransferError::Corrupted);
        };
        let Some(id) = trimmed_non_empty(obj.get("id")) else {
            continue;
        };
        let Some(name) = trimmed_non_empty(obj.get("name")) else {
            continue;
        };
        let segments: Vec<String> = name
            .split('/')
            .map(str::trim)
            .filter(|seg| !seg.is_empty())
            .map(str::to_owned)
            .collect();
        if segments.len() > MAX_IMPORT_DEPTH {
            return Err(TransferError::ResourceLimit);
        }
        if !segments.is_empty() {
            map.insert(id.to_owned(), segments);
        }
    }
    Ok(map)
}

fn resolve_item_group(
    item_obj: &Map<String, Value>,
    folder_map: &HashMap<String, Vec<String>>,
    collection_map: &HashMap<String, Vec<String>>,
) -> Option<Vec<String>> {
    if let Some(folder_id) = trimmed_non_empty(item_obj.get("folderId"))
        && let Some(segs) = folder_map.get(folder_id)
    {
        return Some(segs.clone());
    }
    if let Some(col_ids) = item_obj.get("collectionIds").and_then(Value::as_array) {
        for cid in col_ids {
            if let Some(id) = trimmed_non_empty(Some(cid))
                && let Some(segs) = collection_map.get(id)
            {
                return Some(segs.clone());
            }
        }
    }
    if let Some(col_id) = trimmed_non_empty(item_obj.get("collectionId"))
        && let Some(segs) = collection_map.get(col_id)
    {
        return Some(segs.clone());
    }
    None
}

fn detect_template_hint(item_obj: &Map<String, Value>) -> Option<Template> {
    let has_ssh_key = item_obj.get("sshKey").is_some_and(Value::is_object);
    if has_ssh_key {
        return Some(Template::Server);
    }
    match item_obj.get("type").and_then(Value::as_i64) {
        Some(1) => Some(Template::Login),
        Some(2) => Some(Template::SecureNote),
        Some(3) => Some(Template::BankCard),
        Some(4) => Some(Template::Identity),
        Some(5) => Some(Template::Server),
        _ => {
            if item_obj.get("card").is_some_and(Value::is_object) {
                Some(Template::BankCard)
            } else if item_obj.get("identity").is_some_and(Value::is_object) {
                Some(Template::Identity)
            } else if item_obj.get("secureNote").is_some_and(Value::is_object) {
                Some(Template::SecureNote)
            } else if item_obj.get("login").is_some_and(Value::is_object) {
                Some(Template::Login)
            } else {
                None
            }
        }
    }
}

fn extract_login_fields(
    login: &Map<String, Value>,
    values: &mut Vec<(CanonicalSlot, RawValue)>,
    seen_slots: &mut [bool; CanonicalSlot::ALL.len()],
    slot_samples: &mut [Option<Zeroizing<String>>; CanonicalSlot::ALL.len()],
) {
    if let Some(username) = trimmed_non_empty(login.get("username")) {
        record_slot_value(
            CanonicalSlot::LoginUsername,
            RawValue::Text(Zeroizing::new(username.to_owned())),
            values,
            seen_slots,
            slot_samples,
        );
    }

    if let Some(password) = login
        .get("password")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        record_slot_value(
            CanonicalSlot::LoginPassword,
            RawValue::Text(Zeroizing::new(password.to_owned())),
            values,
            seen_slots,
            slot_samples,
        );
    }

    if let Some(uris) = login.get("uris").and_then(Value::as_array) {
        let mut non_empty_uris = uris.iter().filter_map(|entry| {
            entry
                .as_object()
                .and_then(|m| trimmed_non_empty(m.get("uri")))
                .or_else(|| trimmed_non_empty(Some(entry)))
        });
        if let Some(primary) = non_empty_uris.next() {
            record_slot_value(
                CanonicalSlot::LoginPrimaryUri,
                RawValue::Text(Zeroizing::new(primary.to_owned())),
                values,
                seen_slots,
                slot_samples,
            );
            let extra_fields: Vec<RawNamedField> = non_empty_uris
                .enumerate()
                .map(|(i, uri)| RawNamedField {
                    key: format!("URL {}", i + 2),
                    value: Zeroizing::new(uri.to_owned()),
                    protected: false,
                    template_kind: None,
                })
                .collect();
            if !extra_fields.is_empty() {
                record_slot_value(
                    CanonicalSlot::LoginExtraUris,
                    RawValue::NamedFields(extra_fields),
                    values,
                    seen_slots,
                    slot_samples,
                );
            }
        }
    }

    if let Some(totp) = trimmed_non_empty(login.get("totp")) {
        record_slot_value(
            CanonicalSlot::LoginTotp,
            RawValue::Text(Zeroizing::new(totp.to_owned())),
            values,
            seen_slots,
            slot_samples,
        );
    }

    if let Some(creds) = login.get("fido2Credentials").and_then(Value::as_array) {
        extract_fido2_credentials(creds, values, seen_slots, slot_samples);
    }
}

fn extract_fido2_credentials(
    creds: &[Value],
    values: &mut Vec<(CanonicalSlot, RawValue)>,
    seen_slots: &mut [bool; CanonicalSlot::ALL.len()],
    slot_samples: &mut [Option<Zeroizing<String>>; CanonicalSlot::ALL.len()],
) {
    if creds.is_empty() {
        return;
    }
    let records: Vec<PasskeyRecord> = creds.iter().map(parse_single_fido2_credential).collect();
    record_slot_value(
        CanonicalSlot::Fido2Credentials,
        RawValue::Passkeys(records),
        values,
        seen_slots,
        slot_samples,
    );
}

fn parse_single_fido2_credential(raw: &Value) -> PasskeyRecord {
    let Some(obj) = raw.as_object() else {
        return invalid_passkey_marker();
    };

    if let Some(key_type) = trimmed_non_empty(obj.get("keyType"))
        && !key_type.eq_ignore_ascii_case("public-key")
    {
        return invalid_passkey_marker();
    }
    if let Some(key_alg) = trimmed_non_empty(obj.get("keyAlgorithm"))
        && !matches!(key_alg.to_ascii_lowercase().as_str(), "ecdsa" | "es256")
    {
        return invalid_passkey_marker();
    }
    if let Some(key_curve) = trimmed_non_empty(obj.get("keyCurve"))
        && !matches!(
            key_curve.to_ascii_lowercase().as_str(),
            "p-256" | "p256" | "secp256r1" | "prime256v1"
        )
    {
        return invalid_passkey_marker();
    }

    let Some(rp_raw) = trimmed_non_empty(obj.get("rpId")) else {
        return invalid_passkey_marker();
    };
    let rp_id = rp_raw.trim_end_matches('.').to_ascii_lowercase();
    if rp_id.is_empty()
        || rp_id.len() > 253
        || rp_id.contains('/')
        || rp_id.contains(':')
        || rp_id.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return invalid_passkey_marker();
    }

    let Some(username) = trimmed_non_empty(obj.get("userName").or_else(|| obj.get("username")))
    else {
        return invalid_passkey_marker();
    };

    let Some(cred_id_raw) = trimmed_non_empty(obj.get("credentialId")) else {
        return invalid_passkey_marker();
    };
    let Some(credential_id) = decode_id_or_uuid_bytes(cred_id_raw) else {
        return invalid_passkey_marker();
    };
    if credential_id.is_empty() || u16::try_from(credential_id.len()).is_err() {
        return invalid_passkey_marker();
    }

    let Some(user_handle_raw) = trimmed_non_empty(obj.get("userHandle")) else {
        return invalid_passkey_marker();
    };
    let Some(user_handle) = decode_id_or_uuid_bytes(user_handle_raw) else {
        return invalid_passkey_marker();
    };
    if user_handle.is_empty() || user_handle.len() > 1024 {
        return invalid_passkey_marker();
    }

    let Some(key_value) = obj
        .get("keyValue")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    else {
        return invalid_passkey_marker();
    };
    let Some(private_key_pem) = normalize_p256_private_key_to_pem(key_value) else {
        return invalid_passkey_marker();
    };

    let user_display_name = trimmed_non_empty(obj.get("userDisplayName")).map(str::to_owned);
    let credential_id_b64 = URL_SAFE_NO_PAD.encode(&credential_id);
    let user_handle_b64 = URL_SAFE_NO_PAD.encode(&user_handle);

    PasskeyRecord {
        credential_id,
        credential_id_b64,
        rp_id,
        user_handle,
        user_handle_b64,
        username: username.to_owned(),
        user_display_name,
        private_key_pem,
    }
}

fn invalid_passkey_marker() -> PasskeyRecord {
    PasskeyRecord {
        credential_id: Vec::new(),
        credential_id_b64: String::new(),
        rp_id: String::new(),
        user_handle: Vec::new(),
        user_handle_b64: String::new(),
        username: String::new(),
        user_display_name: None,
        private_key_pem: Zeroizing::new(String::new()),
    }
}

fn is_hyphenated_uuid_shape(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() == 36
        && bytes[8] == b'-'
        && bytes[13] == b'-'
        && bytes[18] == b'-'
        && bytes[23] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| matches!(i, 8 | 13 | 18 | 23) || b.is_ascii_hexdigit())
}

fn decode_id_or_uuid_bytes(raw: &str) -> Option<Vec<u8>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if is_hyphenated_uuid_shape(trimmed)
        && let Ok(uuid) = Uuid::parse_str(trimmed)
    {
        return Some(uuid.as_bytes().to_vec());
    }
    decode_base64_any(trimmed)
}

fn decode_base64_any(raw: &str) -> Option<Vec<u8>> {
    let compact: String = raw.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    let stripped = compact.trim_end_matches('=');
    if stripped.is_empty() {
        return None;
    }
    URL_SAFE_NO_PAD
        .decode(stripped)
        .or_else(|_| STANDARD_NO_PAD.decode(stripped))
        .ok()
}

fn normalize_p256_private_key_to_pem(raw_key: &str) -> Option<Zeroizing<String>> {
    let trimmed = raw_key.trim();
    let secret = if trimmed.contains("-----BEGIN") {
        decode_private_key_pem(trimmed).ok()?
    } else {
        let compact = Zeroizing::new(
            trimmed
                .chars()
                .filter(|c| !c.is_ascii_whitespace())
                .collect::<String>(),
        );
        let stripped = compact.trim_end_matches('=');
        if stripped.is_empty() {
            return None;
        }
        let der = Zeroizing::new(
            URL_SAFE_NO_PAD
                .decode(stripped)
                .or_else(|_| STANDARD_NO_PAD.decode(stripped))
                .ok()?,
        );
        SecretKey::from_pkcs8_der(&der)
            .or_else(|_| SecretKey::from_sec1_der(&der))
            .ok()?
    };

    let pem = secret.to_pkcs8_pem(LineEnding::LF).ok()?;
    Some(Zeroizing::new(pem.to_string()))
}

fn extract_card_fields(card: &Map<String, Value>) -> Vec<RawNamedField> {
    let mut fields = Vec::new();
    if let Some(holder) = scalar_trimmed_non_empty(card.get("cardholderName")) {
        fields.push(RawNamedField {
            key: TemplateFieldKind::Cardholder.storage_key().to_owned(),
            value: Zeroizing::new(holder.into_owned()),
            protected: false,
            template_kind: Some(TemplateFieldKind::Cardholder),
        });
    }
    if let Some(number) = scalar_trimmed_non_empty(card.get("number")) {
        fields.push(RawNamedField {
            key: TemplateFieldKind::CardNumber.storage_key().to_owned(),
            value: Zeroizing::new(number.into_owned()),
            protected: true,
            template_kind: Some(TemplateFieldKind::CardNumber),
        });
    }
    if let Some(expiry) = format_card_expiry(
        scalar_trimmed_non_empty(card.get("expMonth")).as_deref(),
        scalar_trimmed_non_empty(card.get("expYear")).as_deref(),
    ) {
        fields.push(RawNamedField {
            key: TemplateFieldKind::ExpiryDate.storage_key().to_owned(),
            value: Zeroizing::new(expiry),
            protected: false,
            template_kind: Some(TemplateFieldKind::ExpiryDate),
        });
    }
    if let Some(code) = scalar_trimmed_non_empty(card.get("code")) {
        fields.push(RawNamedField {
            key: TemplateFieldKind::SecurityCode.storage_key().to_owned(),
            value: Zeroizing::new(code.into_owned()),
            protected: true,
            template_kind: Some(TemplateFieldKind::SecurityCode),
        });
    }
    if let Some(brand) = scalar_trimmed_non_empty(card.get("brand")) {
        fields.push(RawNamedField {
            key: "Brand".to_owned(),
            value: Zeroizing::new(brand.into_owned()),
            protected: false,
            template_kind: None,
        });
    }
    fields
}

fn format_card_expiry(month: Option<&str>, year: Option<&str>) -> Option<String> {
    match (month, year) {
        (Some(m), Some(y)) => {
            let normalized_month = if m.len() == 1 && m.as_bytes()[0].is_ascii_digit() {
                format!("0{m}")
            } else {
                m.to_owned()
            };
            Some(format!("{normalized_month}/{y}"))
        }
        (Some(m), None) => Some(m.to_owned()),
        (None, Some(y)) => Some(y.to_owned()),
        (None, None) => None,
    }
}

fn extract_identity_fields(identity: &Map<String, Value>) -> Vec<RawNamedField> {
    let mut fields = Vec::new();

    let name_parts: Vec<Cow<'_, str>> = ["title", "firstName", "middleName", "lastName"]
        .into_iter()
        .filter_map(|k| scalar_trimmed_non_empty(identity.get(k)))
        .collect();
    if !name_parts.is_empty() {
        fields.push(RawNamedField {
            key: TemplateFieldKind::FullName.storage_key().to_owned(),
            value: Zeroizing::new(name_parts.join(" ")),
            protected: false,
            template_kind: Some(TemplateFieldKind::FullName),
        });
    }

    let ssn = scalar_trimmed_non_empty(identity.get("ssn"));
    let passport = scalar_trimmed_non_empty(identity.get("passportNumber"));
    let license = scalar_trimmed_non_empty(identity.get("licenseNumber"));

    let mut primary_assigned = false;
    for (secondary_key, candidate) in [
        ("SSN", ssn),
        ("PassportNumber", passport),
        ("LicenseNumber", license),
    ] {
        let Some(val) = candidate else {
            continue;
        };
        if !primary_assigned {
            primary_assigned = true;
            fields.push(RawNamedField {
                key: TemplateFieldKind::IdNumber.storage_key().to_owned(),
                value: Zeroizing::new(val.into_owned()),
                protected: true,
                template_kind: Some(TemplateFieldKind::IdNumber),
            });
        } else {
            fields.push(RawNamedField {
                key: secondary_key.to_owned(),
                value: Zeroizing::new(val.into_owned()),
                protected: true,
                template_kind: None,
            });
        }
    }

    for (json_key, field_key) in [
        ("email", "Email"),
        ("phone", "Phone"),
        ("company", "Company"),
        ("username", "Username"),
    ] {
        if let Some(val) = scalar_trimmed_non_empty(identity.get(json_key)) {
            fields.push(RawNamedField {
                key: field_key.to_owned(),
                value: Zeroizing::new(val.into_owned()),
                protected: false,
                template_kind: None,
            });
        }
    }

    let address_parts: Vec<Cow<'_, str>> = [
        "address1",
        "address2",
        "address3",
        "city",
        "state",
        "postalCode",
        "country",
    ]
    .into_iter()
    .filter_map(|k| scalar_trimmed_non_empty(identity.get(k)))
    .collect();
    if !address_parts.is_empty() {
        fields.push(RawNamedField {
            key: "Address".to_owned(),
            value: Zeroizing::new(address_parts.join(", ")),
            protected: false,
            template_kind: None,
        });
    }

    fields
}

fn extract_ssh_server_fields(ssh_key: &Map<String, Value>) -> Vec<RawNamedField> {
    let mut fields = Vec::new();
    if let Some(private_key) = ssh_key
        .get("privateKey")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        fields.push(RawNamedField {
            key: TemplateFieldKind::PrivateKey.storage_key().to_owned(),
            value: Zeroizing::new(private_key.to_owned()),
            protected: true,
            template_kind: Some(TemplateFieldKind::PrivateKey),
        });
    }
    if let Some(public_key) = trimmed_non_empty(ssh_key.get("publicKey")) {
        fields.push(RawNamedField {
            key: "PublicKey".to_owned(),
            value: Zeroizing::new(public_key.to_owned()),
            protected: false,
            template_kind: None,
        });
    }
    if let Some(fingerprint) = trimmed_non_empty(ssh_key.get("keyFingerprint")) {
        fields.push(RawNamedField {
            key: "Fingerprint".to_owned(),
            value: Zeroizing::new(fingerprint.to_owned()),
            protected: false,
            template_kind: None,
        });
    }
    fields
}

fn extract_custom_fields(fields_arr: &[Value]) -> (Vec<RawNamedField>, Vec<RawNamedField>) {
    let mut plain = Vec::new();
    let mut hidden = Vec::new();

    for (idx, field) in fields_arr.iter().enumerate() {
        let Some(obj) = field.as_object() else {
            continue;
        };
        let field_type = obj.get("type").and_then(Value::as_i64).unwrap_or(0);
        let is_hidden = field_type == 1;
        let raw_val = match obj.get("value") {
            Some(Value::String(s)) => {
                if is_hidden {
                    if s.is_empty() {
                        continue;
                    }
                    Cow::Borrowed(s.as_str())
                } else {
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    Cow::Borrowed(trimmed)
                }
            }
            Some(other) => {
                let Some(scalar) = scalar_trimmed_non_empty(Some(other)) else {
                    continue;
                };
                scalar
            }
            None => continue,
        };

        let key = trimmed_non_empty(obj.get("name"))
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Field {}", idx + 1));

        let named = RawNamedField {
            key,
            value: Zeroizing::new(raw_val.into_owned()),
            protected: is_hidden,
            template_kind: None,
        };
        if is_hidden {
            hidden.push(named);
        } else {
            plain.push(named);
        }
    }

    (plain, hidden)
}

fn record_slot_value(
    slot: CanonicalSlot,
    value: RawValue,
    values: &mut Vec<(CanonicalSlot, RawValue)>,
    seen_slots: &mut [bool; CanonicalSlot::ALL.len()],
    slot_samples: &mut [Option<Zeroizing<String>>; CanonicalSlot::ALL.len()],
) {
    let idx = slot.index();
    seen_slots[idx] = true;
    if slot_samples[idx].is_none() {
        slot_samples[idx] = sample_from_raw_value(slot, &value);
    }
    values.push((slot, value));
}

fn sample_from_raw_value(slot: CanonicalSlot, value: &RawValue) -> Option<Zeroizing<String>> {
    match value {
        RawValue::Text(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                slot.source_secret()
                    .then(|| Zeroizing::new(REDACTED_SAMPLE.to_owned()))
            } else {
                Some(Zeroizing::new(trimmed.to_owned()))
            }
        }
        RawValue::GroupSegments(segs) => {
            (!segs.is_empty()).then(|| Zeroizing::new(segs.join(" / ")))
        }
        RawValue::Tags(tags) => (!tags.is_empty()).then(|| Zeroizing::new(tags.join(", "))),
        RawValue::NamedFields(fields) => {
            let first = fields.first()?;
            if slot.source_secret() || first.protected {
                let raw = first.value.trim();
                if raw.is_empty() {
                    Some(Zeroizing::new(REDACTED_SAMPLE.to_owned()))
                } else {
                    Some(Zeroizing::new(raw.to_owned()))
                }
            } else if slot == CanonicalSlot::LoginExtraUris {
                Some(Zeroizing::new(first.value.as_str().to_owned()))
            } else {
                Some(Zeroizing::new(format!(
                    "{}: {}",
                    first.key,
                    first.value.as_str()
                )))
            }
        }
        RawValue::Passkeys(records) => {
            let first = records.first()?;
            if first.rp_id.is_empty() {
                Some(Zeroizing::new(REDACTED_SAMPLE.to_owned()))
            } else {
                Some(Zeroizing::new(first.rp_id.clone()))
            }
        }
        RawValue::Attachments(atts) => atts
            .first()
            .map(|att| Zeroizing::new(att.name.as_str().to_owned())),
    }
}

fn trimmed_non_empty(val: Option<&Value>) -> Option<&str> {
    val.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn scalar_trimmed_non_empty(val: Option<&Value>) -> Option<Cow<'_, str>> {
    match val? {
        Value::String(s) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then_some(Cow::Borrowed(trimmed))
        }
        Value::Number(n) => Some(Cow::Owned(n.to_string())),
        Value::Bool(b) => Some(Cow::Owned(b.to_string())),
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::passkey::crypto::generate_p256_keypair;
    use base64::engine::general_purpose::STANDARD;
    use serde_json::json;

    fn find_slot<'a>(source: &'a RawImportSource, name: &str) -> &'a SourceSlot {
        source
            .slots
            .iter()
            .find(|s| s.source_name == name)
            .unwrap_or_else(|| panic!("missing slot {name}"))
    }

    fn find_record_value<'a>(
        source: &'a RawImportSource,
        record: &'a RawRecord,
        slot_name: &str,
    ) -> &'a RawValue {
        let slot = find_slot(source, slot_name);
        record
            .values
            .iter()
            .find(|(id, _)| *id == slot.id)
            .map(|(_, v)| v)
            .unwrap_or_else(|| panic!("record {} missing slot {slot_name}", record.record_label))
    }

    #[test]
    fn detector_distinguishes_bitwarden_from_enpass_and_generic_json() {
        let bw_encrypted = json!({
            "encrypted": true,
            "passwordProtected": true,
            "data": "ciphertext"
        });
        let bw_folders_only = json!({
            "folders": [{ "id": "f-1", "name": "Work" }],
            "items": []
        });
        let bw_items = json!({
            "items": [{ "type": 1, "name": "Site", "login": { "username": "u" } }]
        });
        let enpass = json!({
            "folders": [{ "uuid": "f-1", "title": "Work", "parent_uuid": "" }],
            "items": [{
                "uuid": "i-1",
                "title": "Site",
                "template_type": "login.default",
                "fields": [{ "uid": 1, "label": "Username", "type": "username", "sensitive": 0, "value": "u" }]
            }]
        });
        let generic = json!({ "hello": "world", "items": [{ "foo": "bar" }] });

        assert!(looks_like_bitwarden_json(&bw_encrypted));
        assert!(looks_like_bitwarden_json(&bw_folders_only));
        assert!(looks_like_bitwarden_json(&bw_items));
        assert!(!looks_like_bitwarden_json(&enpass));
        assert!(!looks_like_bitwarden_json(&generic));
        assert!(!super::super::enpass_json::looks_like_enpass_json(
            &bw_encrypted
        ));
        assert!(!super::super::enpass_json::looks_like_enpass_json(
            &bw_folders_only
        ));
        assert!(!super::super::enpass_json::looks_like_enpass_json(
            &bw_items
        ));
    }

    #[test]
    fn encrypted_empty_and_limit_errors_are_enforced() {
        let encrypted = json!({ "encrypted": true, "data": "abc" }).to_string();
        assert_eq!(
            parse_bitwarden_json(&encrypted),
            Err(TransferError::EncryptedExportUnsupported)
        );

        let empty_unencrypted = json!({ "encrypted": false, "folders": [] }).to_string();
        assert_eq!(
            parse_bitwarden_json(&empty_unencrypted),
            Err(TransferError::EmptySource)
        );

        let empty_items = json!({ "encrypted": false, "items": [] }).to_string();
        assert_eq!(
            parse_bitwarden_json(&empty_items),
            Err(TransferError::EmptySource)
        );

        let missing_items_no_flag =
            json!({ "folders": [{ "id": "f1", "name": "Work" }] }).to_string();
        assert_eq!(
            parse_bitwarden_json(&missing_items_no_flag),
            Err(TransferError::UnrecognizedFormat)
        );

        let deep_folder_name = (0..=MAX_IMPORT_DEPTH)
            .map(|i| format!("seg{i}"))
            .collect::<Vec<_>>()
            .join("/");
        let too_deep = json!({
            "encrypted": false,
            "folders": [{ "id": "f1", "name": deep_folder_name }],
            "items": [{ "type": 1, "folderId": "f1", "name": "Deep" }]
        })
        .to_string();
        assert_eq!(
            parse_bitwarden_json(&too_deep),
            Err(TransferError::ResourceLimit)
        );
    }

    #[test]
    fn login_item_parses_folders_collections_uris_fields_reprompt_attachments_and_redacts_secrets()
    {
        let payload = json!({
            "encrypted": false,
            "folders": [
                { "id": "folder-1", "name": "Work / Engineering / Cloud" }
            ],
            "collections": [
                { "id": "col-1", "name": "Org / Shared" }
            ],
            "items": [
                {
                    "id": "item-1",
                    "folderId": "folder-1",
                    "type": 1,
                    "reprompt": 1,
                    "name": "Example Portal",
                    "notes": "Primary account note",
                    "login": {
                        "username": "alice@example.com",
                        "password": "synthetic-password-1",
                        "totp": "otpauth://totp/Example:alice?secret=JBSWY3DPEHPK3PXP",
                        "uris": [
                            { "match": null, "uri": "https://portal.example.com" },
                            { "match": null, "uri": "https://sso.example.com" },
                            { "match": null, "uri": "https://backup.example.com" }
                        ]
                    },
                    "fields": [
                        { "name": "Region", "value": "ap-east-1", "type": 0 },
                        { "name": "RecoveryCode", "value": "synthetic-recovery-99", "type": 1 },
                        { "name": "AutoRenew", "value": true, "type": 2 }
                    ],
                    "attachments": [
                        { "id": "att-1", "fileName": "cert.pdf", "size": 1024 },
                        { "id": "att-2", "fileName": "guide.txt", "size": 512 }
                    ]
                },
                {
                    "id": "item-2",
                    "folderId": null,
                    "collectionIds": ["col-1"],
                    "type": 1,
                    "reprompt": 0,
                    "name": "Org Tool",
                    "login": {
                        "username": "org-user"
                    }
                }
            ]
        })
        .to_string();

        let source = parse_bitwarden_json(&payload).expect("parse bitwarden login");
        assert_eq!(source.kind, SourceKind::BitwardenJson);
        assert_eq!(source.records.len(), 2);

        for (expected_idx, slot) in source.slots.iter().enumerate() {
            assert_eq!(usize::from(slot.id.0), expected_idx);
            assert_eq!(slot.column_index, None);
        }

        let folder_slot = find_slot(&source, "folder");
        assert_eq!(folder_slot.default_target, TargetSlot::GroupPath);
        assert_eq!(
            folder_slot.display_sample(TargetSlot::GroupPath).as_deref(),
            Some("Work / Engineering / Cloud")
        );

        let pw_slot = find_slot(&source, "login.password");
        assert!(pw_slot.source_secret);
        assert_eq!(
            pw_slot.display_sample(TargetSlot::Password).as_deref(),
            Some(REDACTED_SAMPLE)
        );
        assert_eq!(
            pw_slot.display_sample(TargetSlot::Notes).as_deref(),
            Some(REDACTED_SAMPLE)
        );

        let totp_slot = find_slot(&source, "login.totp");
        assert!(totp_slot.source_secret);
        assert_eq!(
            totp_slot.display_sample(TargetSlot::CustomPlain).as_deref(),
            Some(REDACTED_SAMPLE)
        );

        let hidden_slot = find_slot(&source, "fields.hidden");
        assert_eq!(hidden_slot.default_target, TargetSlot::CustomProtected);
        assert!(hidden_slot.source_secret);
        assert_eq!(
            hidden_slot
                .display_sample(TargetSlot::CustomPlain)
                .as_deref(),
            Some(REDACTED_SAMPLE)
        );

        let reprompt_slot = find_slot(&source, "reprompt");
        assert_eq!(reprompt_slot.default_target, TargetSlot::Ignore);
        assert_eq!(reprompt_slot.display_sample(TargetSlot::Ignore), None);
        assert_eq!(
            reprompt_slot
                .display_sample(TargetSlot::CustomPlain)
                .as_deref(),
            Some("1")
        );

        let att_slot = find_slot(&source, "attachments");
        assert_eq!(att_slot.default_target, TargetSlot::Ignore);
        assert!(att_slot.allowed_targets.is_empty());
        assert_eq!(
            att_slot.unimportable,
            Some(UnimportableReason::AttachmentNotBundled { count: 2 })
        );
        assert_eq!(
            att_slot.display_sample(TargetSlot::Ignore).as_deref(),
            Some("原文件未内联内容 · 2 条")
        );

        let rec1 = &source.records[0];
        assert_eq!(rec1.record_label, "条目 #1");
        assert_eq!(rec1.template_hint, Some(Template::Login));
        assert_eq!(
            find_record_value(&source, rec1, "folder"),
            &RawValue::GroupSegments(vec!["Work".into(), "Engineering".into(), "Cloud".into()])
        );
        assert_eq!(
            find_record_value(&source, rec1, "login.uris[0]"),
            &RawValue::Text(Zeroizing::new("https://portal.example.com".into()))
        );
        match find_record_value(&source, rec1, "login.uris[2..]") {
            RawValue::NamedFields(extra) => {
                assert_eq!(extra.len(), 2);
                assert_eq!(extra[0].key, "URL 2");
                assert_eq!(extra[0].value.as_str(), "https://sso.example.com");
                assert!(!extra[0].protected);
                assert_eq!(extra[1].key, "URL 3");
                assert_eq!(extra[1].value.as_str(), "https://backup.example.com");
            }
            other => panic!("unexpected extra uris value: {other:?}"),
        }
        match find_record_value(&source, rec1, "fields") {
            RawValue::NamedFields(plain) => {
                assert_eq!(plain.len(), 2);
                assert_eq!(plain[0].key, "Region");
                assert_eq!(plain[0].value.as_str(), "ap-east-1");
                assert!(!plain[0].protected);
                assert_eq!(plain[1].key, "AutoRenew");
                assert_eq!(plain[1].value.as_str(), "true");
            }
            other => panic!("unexpected plain fields: {other:?}"),
        }
        match find_record_value(&source, rec1, "fields.hidden") {
            RawValue::NamedFields(hidden) => {
                assert_eq!(hidden.len(), 1);
                assert_eq!(hidden[0].key, "RecoveryCode");
                assert!(hidden[0].protected);
            }
            other => panic!("unexpected hidden fields: {other:?}"),
        }

        let rec2 = &source.records[1];
        assert_eq!(rec2.record_label, "条目 #2");
        assert_eq!(
            find_record_value(&source, rec2, "folder"),
            &RawValue::GroupSegments(vec!["Org".into(), "Shared".into()])
        );
    }

    #[test]
    fn all_five_templates_map_semantic_fields_and_template_hints() {
        let payload = json!({
            "encrypted": false,
            "items": [
                {
                    "type": 1,
                    "name": "Login Entry",
                    "login": { "username": "bob" },
                    "card": null,
                    "identity": null,
                    "secureNote": null,
                    "sshKey": null
                },
                {
                    "type": 2,
                    "name": "Vault Note",
                    "notes": "Confidential memo",
                    "secureNote": { "type": 0 }
                },
                {
                    "type": 3,
                    "name": "Travel Card",
                    "card": {
                        "cardholderName": "Ada Lovelace",
                        "brand": "Visa",
                        "number": "4000000000001234",
                        "expMonth": "4",
                        "expYear": "2030",
                        "code": "987"
                    }
                },
                {
                    "type": 4,
                    "name": "Resident ID",
                    "identity": {
                        "title": "Dr",
                        "firstName": "Ada",
                        "middleName": "Augusta",
                        "lastName": "Byron",
                        "ssn": "000-11-2222",
                        "passportNumber": "P-998877",
                        "licenseNumber": "L-445566",
                        "email": "ada@example.org",
                        "phone": "+44-20-7946-0000",
                        "company": "Analytical Engine Ltd",
                        "username": "ada_b",
                        "address1": "12 St James Sq",
                        "city": "London",
                        "postalCode": "SW1Y 4LB",
                        "country": "UK"
                    }
                },
                {
                    "type": 5,
                    "name": "Prod Bastion Key",
                    "sshKey": {
                        "privateKey": "-----BEGIN OPENSSH PRIVATE KEY-----\nsynthetic-test-only\n-----END OPENSSH PRIVATE KEY-----",
                        "publicKey": "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAISyntheticTestOnly",
                        "keyFingerprint": "SHA256:syntheticFingerprint"
                    }
                }
            ]
        })
        .to_string();

        let source = parse_bitwarden_json(&payload).expect("parse five templates");
        let hints: Vec<Option<Template>> = source.records.iter().map(|r| r.template_hint).collect();
        assert_eq!(
            hints,
            vec![
                Some(Template::Login),
                Some(Template::SecureNote),
                Some(Template::BankCard),
                Some(Template::Identity),
                Some(Template::Server),
            ]
        );
        assert!(
            source.slots.iter().all(|s| s.source_name != "attachments"),
            "unused slots must not be emitted"
        );

        match find_record_value(&source, &source.records[2], "card") {
            RawValue::NamedFields(fields) => {
                let summary: Vec<(&str, &str, bool, Option<TemplateFieldKind>)> = fields
                    .iter()
                    .map(|f| {
                        (
                            f.key.as_str(),
                            f.value.as_str(),
                            f.protected,
                            f.template_kind,
                        )
                    })
                    .collect();
                assert_eq!(
                    summary,
                    vec![
                        (
                            "Cardholder",
                            "Ada Lovelace",
                            false,
                            Some(TemplateFieldKind::Cardholder)
                        ),
                        (
                            "CardNumber",
                            "4000000000001234",
                            true,
                            Some(TemplateFieldKind::CardNumber)
                        ),
                        (
                            "ExpiryDate",
                            "04/2030",
                            false,
                            Some(TemplateFieldKind::ExpiryDate)
                        ),
                        (
                            "SecurityCode",
                            "987",
                            true,
                            Some(TemplateFieldKind::SecurityCode)
                        ),
                        ("Brand", "Visa", false, None),
                    ]
                );
            }
            other => panic!("unexpected card value: {other:?}"),
        }

        match find_record_value(&source, &source.records[3], "identity") {
            RawValue::NamedFields(fields) => {
                assert_eq!(fields[0].template_kind, Some(TemplateFieldKind::FullName));
                assert_eq!(fields[0].value.as_str(), "Dr Ada Augusta Byron");
                assert!(!fields[0].protected);

                assert_eq!(fields[1].template_kind, Some(TemplateFieldKind::IdNumber));
                assert_eq!(fields[1].value.as_str(), "000-11-2222");
                assert!(fields[1].protected);

                assert_eq!(fields[2].key, "PassportNumber");
                assert!(fields[2].protected);
                assert_eq!(fields[3].key, "LicenseNumber");
                assert!(fields[3].protected);

                let address = fields.iter().find(|f| f.key == "Address").expect("address");
                assert_eq!(
                    address.value.as_str(),
                    "12 St James Sq, London, SW1Y 4LB, UK"
                );
                assert!(!address.protected);
            }
            other => panic!("unexpected identity value: {other:?}"),
        }

        match find_record_value(&source, &source.records[4], "server") {
            RawValue::NamedFields(fields) => {
                assert_eq!(fields[0].template_kind, Some(TemplateFieldKind::PrivateKey));
                assert!(fields[0].protected);
                assert_eq!(fields[1].key, "PublicKey");
                assert!(!fields[1].protected);
                assert_eq!(fields[2].key, "Fingerprint");
                assert!(!fields[2].protected);
            }
            other => panic!("unexpected server value: {other:?}"),
        }
    }

    #[test]
    fn fido2_credentials_validate_p256_formats_and_preserve_invalid_anomaly_markers() {
        let kp1 = generate_p256_keypair().expect("synthetic keypair 1");
        let sk1 = decode_private_key_pem(&kp1.private_key_pem).expect("decode synthetic pem 1");
        let pkcs8_der = sk1.to_pkcs8_der().expect("encode pkcs8 der");
        let pkcs8_b64url = URL_SAFE_NO_PAD.encode(pkcs8_der.as_bytes());

        let kp2 = generate_p256_keypair().expect("synthetic keypair 2");
        let sk2 = decode_private_key_pem(&kp2.private_key_pem).expect("decode synthetic pem 2");
        let sec1_der = sk2.to_sec1_der().expect("encode sec1 der");
        let sec1_std_b64 = STANDARD.encode(&*sec1_der);

        let uuid_str = "550e8400-e29b-41d4-a716-446655440000";
        let expected_uuid_bytes = Uuid::parse_str(uuid_str).expect("valid uuid").into_bytes();

        let payload = json!({
            "encrypted": false,
            "items": [
                {
                    "type": 1,
                    "name": "Passkey Account",
                    "login": {
                        "username": "alice",
                        "password": "synthetic-fallback-pw",
                        "fido2Credentials": [
                            {
                                "credentialId": uuid_str,
                                "keyType": "public-key",
                                "keyAlgorithm": "ECDSA",
                                "keyCurve": "P-256",
                                "keyValue": pkcs8_b64url,
                                "rpId": "GitHub.COM.",
                                "userHandle": URL_SAFE_NO_PAD.encode(b"user-handle-1"),
                                "userName": "alice",
                                "userDisplayName": "Alice"
                            },
                            {
                                "credentialId": STANDARD.encode(b"cred-sec1-id"),
                                "keyType": "public-key",
                                "keyAlgorithm": "ECDSA",
                                "keyCurve": "P-256",
                                "keyValue": sec1_std_b64,
                                "rpId": "example.com",
                                "userHandle": STANDARD.encode(b"user-handle-2"),
                                "userName": "alice2"
                            },
                            {
                                "credentialId": URL_SAFE_NO_PAD.encode(b"bad-curve-cred"),
                                "keyType": "public-key",
                                "keyAlgorithm": "EdDSA",
                                "keyCurve": "Ed25519",
                                "keyValue": kp1.private_key_pem.as_str(),
                                "rpId": "example.com",
                                "userHandle": URL_SAFE_NO_PAD.encode(b"uh"),
                                "userName": "alice"
                            },
                            {
                                "credentialId": URL_SAFE_NO_PAD.encode(b"bad-key-cred"),
                                "keyType": "public-key",
                                "keyAlgorithm": "ECDSA",
                                "keyCurve": "P-256",
                                "keyValue": URL_SAFE_NO_PAD.encode([7u8; 32]),
                                "rpId": "example.com",
                                "userHandle": URL_SAFE_NO_PAD.encode(b"uh"),
                                "userName": "alice"
                            }
                        ]
                    }
                }
            ]
        })
        .to_string();

        let source = parse_bitwarden_json(&payload).expect("parse passkey item");
        let pk_slot = find_slot(&source, "fido2Credentials");
        assert_eq!(pk_slot.default_target, TargetSlot::PasskeyBundle);
        assert_eq!(
            pk_slot.allowed_targets,
            vec![TargetSlot::PasskeyBundle, TargetSlot::Ignore]
        );
        assert_eq!(
            pk_slot.display_sample(TargetSlot::PasskeyBundle).as_deref(),
            Some(REDACTED_SAMPLE)
        );

        let rec = &source.records[0];
        assert_eq!(
            find_record_value(&source, rec, "login.username"),
            &RawValue::Text(Zeroizing::new("alice".into()))
        );
        match find_record_value(&source, rec, "fido2Credentials") {
            RawValue::Passkeys(pks) => {
                assert_eq!(pks.len(), 4);

                assert_eq!(pks[0].credential_id, expected_uuid_bytes);
                assert_eq!(
                    pks[0].credential_id_b64,
                    URL_SAFE_NO_PAD.encode(expected_uuid_bytes)
                );
                assert_eq!(pks[0].rp_id, "github.com");
                assert_eq!(pks[0].user_handle, b"user-handle-1");
                assert_eq!(pks[0].username, "alice");
                assert_eq!(pks[0].user_display_name.as_deref(), Some("Alice"));
                assert_eq!(
                    pks[0].private_key_pem.as_str(),
                    kp1.private_key_pem.as_str()
                );

                assert_eq!(pks[1].credential_id, b"cred-sec1-id");
                assert_eq!(pks[1].rp_id, "example.com");
                assert_eq!(
                    pks[1].private_key_pem.as_str(),
                    kp2.private_key_pem.as_str()
                );

                assert!(pks[2].private_key_pem.is_empty());
                assert!(pks[3].private_key_pem.is_empty());
            }
            other => panic!("expected passkeys value, got {other:?}"),
        }

        let mappings = crate::transfer::default_slot_mappings(&source.slots);
        let options = crate::transfer::ImportOptions {
            csv_has_header: true,
            destination: crate::transfer::ImportDestination::NewGroup {
                name: "导入 · 2026-12-26".into(),
            },
            skip_exact_duplicates: true,
        };
        let db = keepass::Database::new();
        let (preview, plan) = crate::transfer::build_import_preview(
            "bitwarden.json",
            &source,
            &mappings,
            &options,
            "导入 · 2026-12-26",
            &db,
        )
        .expect("build preview for bitwarden passkey source");
        assert_eq!(preview.importable_entries, 2);
        assert_eq!(plan.anomalies.len(), 2);
        assert_eq!(
            plan.anomalies[0].format_zh(),
            "条目 #1 · 「通行密钥」格式无效，已忽略该字段"
        );
    }
}
