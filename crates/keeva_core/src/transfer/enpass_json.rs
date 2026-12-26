//! Enpass unencrypted JSON import adapter.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use base64::{
    Engine,
    engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD},
};
use serde_json::{Map, Value};
use zeroize::Zeroizing;

use crate::template::{Template, TemplateFieldKind};

use super::types::{
    MAX_1PUX_SINGLE_ATTACHMENT_BYTES, MAX_1PUX_TOTAL_UNCOMPRESSED_BYTES, MAX_IMPORT_DEPTH,
    MAX_IMPORT_ENTRIES, MAX_IMPORT_GROUPS, REDACTED_SAMPLE, RawAttachment, RawImportSource,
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

const ATTACHMENT_TARGETS: &[TargetSlot] = &[TargetSlot::AttachmentBundle, TargetSlot::Ignore];

#[derive(Clone, Copy, PartialEq, Eq)]
enum CanonicalSlot {
    Folders,
    Title,
    Subtitle,
    Username,
    Email,
    Password,
    Url,
    Urls,
    Totp,
    Note,
    CreditCard,
    Identity,
    Server,
    Fields,
    FieldsSensitive,
    Archived,
    InlineAttachments,
}

impl CanonicalSlot {
    const ALL: &'static [Self] = &[
        Self::Folders,
        Self::Title,
        Self::Subtitle,
        Self::Username,
        Self::Email,
        Self::Password,
        Self::Url,
        Self::Urls,
        Self::Totp,
        Self::Note,
        Self::CreditCard,
        Self::Identity,
        Self::Server,
        Self::Fields,
        Self::FieldsSensitive,
        Self::Archived,
        Self::InlineAttachments,
    ];

    const fn index(self) -> usize {
        match self {
            Self::Folders => 0,
            Self::Title => 1,
            Self::Subtitle => 2,
            Self::Username => 3,
            Self::Email => 4,
            Self::Password => 5,
            Self::Url => 6,
            Self::Urls => 7,
            Self::Totp => 8,
            Self::Note => 9,
            Self::CreditCard => 10,
            Self::Identity => 11,
            Self::Server => 12,
            Self::Fields => 13,
            Self::FieldsSensitive => 14,
            Self::Archived => 15,
            Self::InlineAttachments => 16,
        }
    }

    const fn source_name(self) -> &'static str {
        match self {
            Self::Folders => "folders",
            Self::Title => "title",
            Self::Subtitle => "subtitle",
            Self::Username => "username",
            Self::Email => "email",
            Self::Password => "password",
            Self::Url => "url",
            Self::Urls => "urls",
            Self::Totp => "totp",
            Self::Note => "note",
            Self::CreditCard => "creditcard",
            Self::Identity => "identity",
            Self::Server => "server",
            Self::Fields => "fields",
            Self::FieldsSensitive => "fields.sensitive",
            Self::Archived => "archived",
            Self::InlineAttachments => "attachments",
        }
    }

    const fn default_target(self) -> TargetSlot {
        match self {
            Self::Folders => TargetSlot::GroupPath,
            Self::Title => TargetSlot::Title,
            Self::Subtitle => TargetSlot::CustomPlain,
            Self::Username => TargetSlot::Username,
            Self::Email => TargetSlot::CustomPlain,
            Self::Password => TargetSlot::Password,
            Self::Url => TargetSlot::Url,
            Self::Urls => TargetSlot::CustomPlain,
            Self::Totp => TargetSlot::Totp,
            Self::Note => TargetSlot::Notes,
            Self::CreditCard => TargetSlot::BankCardFields,
            Self::Identity => TargetSlot::IdentityFields,
            Self::Server => TargetSlot::ServerFields,
            Self::Fields => TargetSlot::CustomPlain,
            Self::FieldsSensitive => TargetSlot::CustomProtected,
            Self::Archived => TargetSlot::Tags,
            Self::InlineAttachments => TargetSlot::AttachmentBundle,
        }
    }

    const fn source_secret(self) -> bool {
        matches!(
            self,
            Self::Password
                | Self::Totp
                | Self::CreditCard
                | Self::Identity
                | Self::Server
                | Self::FieldsSensitive
        )
    }

    fn allowed_targets(self) -> Vec<TargetSlot> {
        match self {
            Self::CreditCard => COMPOSITE_CARD_TARGETS.to_vec(),
            Self::Identity => COMPOSITE_IDENTITY_TARGETS.to_vec(),
            Self::Server => COMPOSITE_SERVER_TARGETS.to_vec(),
            Self::InlineAttachments => ATTACHMENT_TARGETS.to_vec(),
            _ => TargetSlot::SCALAR_TARGETS.to_vec(),
        }
    }
}

struct StagedRecord {
    record_label: String,
    template_hint: Option<Template>,
    values: Vec<(CanonicalSlot, RawValue)>,
}

pub fn looks_like_enpass_json(root: &Value) -> bool {
    let Some(obj) = root.as_object() else {
        return false;
    };
    let Some(items) = obj.get("items").and_then(Value::as_array) else {
        return false;
    };
    if obj.get("encrypted").and_then(Value::as_bool).is_some()
        || super::bitwarden_json::looks_like_bitwarden_json(root)
    {
        return false;
    }
    let has_enpass_folder = obj
        .get("folders")
        .and_then(Value::as_array)
        .is_some_and(|folders| folders.iter().any(looks_like_enpass_folder));
    if has_enpass_folder {
        return true;
    }
    items.iter().any(looks_like_enpass_item)
}

fn looks_like_enpass_folder(folder: &Value) -> bool {
    folder.as_object().is_some_and(|m| {
        m.contains_key("uuid") || m.contains_key("parent_uuid") || m.contains_key("title")
    })
}

fn looks_like_enpass_item(item: &Value) -> bool {
    item.as_object().is_some_and(|m| {
        m.contains_key("uuid")
            || m.contains_key("template_type")
            || m.contains_key("category")
            || m.contains_key("subtitle")
            || m.get("fields")
                .and_then(Value::as_array)
                .is_some_and(|fields| {
                    fields.iter().any(|f| {
                        f.as_object().is_some_and(|fm| {
                            fm.contains_key("uid")
                                || fm.contains_key("sensitive")
                                || fm.contains_key("label")
                        })
                    })
                })
    })
}

pub fn parse_enpass_json(text: &str) -> Result<RawImportSource, TransferError> {
    let body = text.strip_prefix('\u{FEFF}').unwrap_or(text).trim();
    if body.is_empty() {
        return Err(TransferError::EmptySource);
    }
    let root: Value = serde_json::from_str(body).map_err(|_| TransferError::Corrupted)?;
    let Some(root_obj) = root.as_object() else {
        return Err(TransferError::UnrecognizedFormat);
    };
    if root_obj.get("encrypted").and_then(Value::as_bool) == Some(true) {
        return Err(TransferError::EncryptedExportUnsupported);
    }
    if !looks_like_enpass_json(&root) {
        return Err(TransferError::UnrecognizedFormat);
    }

    let items = match root_obj.get("items") {
        Some(Value::Array(arr)) => arr,
        _ => return Err(TransferError::Corrupted),
    };
    if items.len() > MAX_IMPORT_ENTRIES {
        return Err(TransferError::TooManyItems);
    }
    if items.is_empty() {
        return Err(TransferError::EmptySource);
    }

    let folder_paths = build_enpass_folder_tree(root_obj.get("folders"))?;

    let mut active_items = Vec::with_capacity(items.len());
    for item in items {
        let Some(item_obj) = item.as_object() else {
            return Err(TransferError::Corrupted);
        };
        if is_truthy_flag(item_obj.get("trashed")) || is_truthy_flag(item_obj.get("is_trashed")) {
            continue;
        }
        active_items.push(item_obj);
    }
    if active_items.is_empty() {
        return Err(TransferError::EmptySource);
    }

    let mut seen_slots = [false; CanonicalSlot::ALL.len()];
    let mut slot_samples: [Option<Zeroizing<String>>; CanonicalSlot::ALL.len()] =
        std::array::from_fn(|_| None);
    let mut unbundled_attachments = 0usize;
    let mut total_inline_bytes = 0usize;
    let mut staged_records = Vec::with_capacity(active_items.len());

    for (idx, item_obj) in active_items.into_iter().enumerate() {
        let mut values = Vec::new();
        let template = detect_enpass_template(item_obj);

        if let Some(segs) = resolve_enpass_item_folder(item_obj, &folder_paths) {
            record_slot_value(
                CanonicalSlot::Folders,
                RawValue::GroupSegments(segs),
                &mut values,
                &mut seen_slots,
                &mut slot_samples,
            );
        }

        if let Some(title) = trimmed_non_empty(item_obj.get("title")) {
            record_slot_value(
                CanonicalSlot::Title,
                RawValue::Text(Zeroizing::new(title.to_owned())),
                &mut values,
                &mut seen_slots,
                &mut slot_samples,
            );
        }

        if let Some(subtitle) = trimmed_non_empty(item_obj.get("subtitle")) {
            record_slot_value(
                CanonicalSlot::Subtitle,
                RawValue::Text(Zeroizing::new(subtitle.to_owned())),
                &mut values,
                &mut seen_slots,
                &mut slot_samples,
            );
        }

        if let Some(fields_arr) = item_obj.get("fields").and_then(Value::as_array) {
            extract_enpass_fields(
                fields_arr,
                template,
                &mut values,
                &mut seen_slots,
                &mut slot_samples,
            );
        }

        if let Some(note) = item_obj
            .get("note")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            record_slot_value(
                CanonicalSlot::Note,
                RawValue::Text(Zeroizing::new(note.to_owned())),
                &mut values,
                &mut seen_slots,
                &mut slot_samples,
            );
        }

        if is_truthy_flag(item_obj.get("archived")) {
            record_slot_value(
                CanonicalSlot::Archived,
                RawValue::Tags(vec!["已归档".to_owned()]),
                &mut values,
                &mut seen_slots,
                &mut slot_samples,
            );
        }

        if let Some(attachments) = item_obj.get("attachments").and_then(Value::as_array) {
            let (inline_atts, unbundled) =
                extract_enpass_attachments(attachments, &mut total_inline_bytes)?;
            unbundled_attachments = unbundled_attachments.saturating_add(unbundled);
            if !inline_atts.is_empty() {
                record_slot_value(
                    CanonicalSlot::InlineAttachments,
                    RawValue::Attachments(inline_atts),
                    &mut values,
                    &mut seen_slots,
                    &mut slot_samples,
                );
            }
        }

        staged_records.push(StagedRecord {
            record_label: format!("条目 #{}", idx + 1),
            template_hint: Some(template),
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

    if unbundled_attachments > 0 {
        let id = SlotId(u16::try_from(slots.len()).map_err(|_| TransferError::ResourceLimit)?);
        let source_name = if seen_slots[CanonicalSlot::InlineAttachments.index()] {
            "attachments.unbundled"
        } else {
            "attachments"
        };
        slots.push(SourceSlot {
            id,
            source_name: source_name.to_owned(),
            column_index: None,
            raw_sample: None,
            source_secret: false,
            default_target: TargetSlot::Ignore,
            allowed_targets: Vec::new(),
            unimportable: Some(UnimportableReason::AttachmentNotBundled {
                count: unbundled_attachments,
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
        kind: SourceKind::EnpassJson,
        slots,
        records,
        csv_table: None,
    })
}

fn build_enpass_folder_tree(
    raw: Option<&Value>,
) -> Result<HashMap<String, Vec<String>>, TransferError> {
    let arr = match raw {
        None | Some(Value::Null) => return Ok(HashMap::new()),
        Some(Value::Array(arr)) => arr,
        Some(_) => return Err(TransferError::Corrupted),
    };
    if arr.len() > MAX_IMPORT_GROUPS {
        return Err(TransferError::ResourceLimit);
    }

    let mut nodes: HashMap<String, (String, Option<String>)> = HashMap::with_capacity(arr.len());
    for entry in arr {
        let Some(obj) = entry.as_object() else {
            return Err(TransferError::Corrupted);
        };
        let Some(uuid) = trimmed_non_empty(obj.get("uuid")) else {
            continue;
        };
        let title = obj
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let parent_uuid = trimmed_non_empty(obj.get("parent_uuid"))
            .filter(|p| *p != "0" && !p.eq_ignore_ascii_case("root"))
            .map(str::to_owned);
        nodes.insert(uuid.to_owned(), (title.to_owned(), parent_uuid));
    }

    let mut resolved = HashMap::with_capacity(nodes.len());
    for start_uuid in nodes.keys() {
        let mut visited = HashSet::new();
        let mut chain = Vec::new();
        let mut current = Some(start_uuid.as_str());

        while let Some(uuid) = current {
            if !visited.insert(uuid) {
                return Err(TransferError::Corrupted);
            }
            let Some((title, parent)) = nodes.get(uuid) else {
                break;
            };
            if !title.is_empty() {
                chain.push(title.clone());
            }
            if chain.len() > MAX_IMPORT_DEPTH {
                return Err(TransferError::ResourceLimit);
            }
            current = parent.as_deref();
        }

        chain.reverse();
        if !chain.is_empty() {
            resolved.insert(start_uuid.clone(), chain);
        }
    }

    Ok(resolved)
}

fn resolve_enpass_item_folder(
    item_obj: &Map<String, Value>,
    folder_paths: &HashMap<String, Vec<String>>,
) -> Option<Vec<String>> {
    let folders = item_obj.get("folders")?.as_array()?;
    for f in folders {
        if let Some(uuid) = trimmed_non_empty(Some(f))
            && let Some(segs) = folder_paths.get(uuid)
            && !segs.is_empty()
        {
            return Some(segs.clone());
        }
    }
    None
}

fn detect_enpass_template(item_obj: &Map<String, Value>) -> Template {
    let cat = item_obj
        .get("category")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    let tt = item_obj
        .get("template_type")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();

    let contains_any = |needles: &[&str]| {
        needles
            .iter()
            .any(|needle| cat.contains(needle) || tt.contains(needle))
    };

    if contains_any(&["creditcard", "bankcard", "finance.credit", "credit_card"]) {
        Template::BankCard
    } else if contains_any(&["identity"]) {
        Template::Identity
    } else if contains_any(&["server", "computer.", "ssh"]) {
        Template::Server
    } else if contains_any(&["note"]) {
        Template::SecureNote
    } else {
        Template::Login
    }
}

fn extract_enpass_fields(
    fields_arr: &[Value],
    template: Template,
    values: &mut Vec<(CanonicalSlot, RawValue)>,
    seen_slots: &mut [bool; CanonicalSlot::ALL.len()],
    slot_samples: &mut [Option<Zeroizing<String>>; CanonicalSlot::ALL.len()],
) {
    let mut primary_username: Option<String> = None;
    let mut primary_email: Option<String> = None;
    let mut primary_password: Option<String> = None;
    let mut primary_totp: Option<String> = None;
    let mut urls: Vec<String> = Vec::new();

    let mut card_holder: Option<String> = None;
    let mut card_number: Option<String> = None;
    let mut card_expiry: Option<String> = None;
    let mut card_cvc: Option<String> = None;
    let mut card_extra: Vec<RawNamedField> = Vec::new();

    let mut id_explicit_full_name: Option<String> = None;
    let mut id_prefix: Option<String> = None;
    let mut id_first: Option<String> = None;
    let mut id_middle: Option<String> = None;
    let mut id_last: Option<String> = None;
    let mut id_number: Option<String> = None;
    let mut id_birth_date: Option<String> = None;
    let mut id_extra: Vec<RawNamedField> = Vec::new();

    let mut server_host: Option<String> = None;
    let mut server_port: Option<String> = None;
    let mut server_private_key: Option<String> = None;
    let mut server_extra: Vec<RawNamedField> = Vec::new();

    let mut plain_custom: Vec<RawNamedField> = Vec::new();
    let mut sensitive_custom: Vec<RawNamedField> = Vec::new();

    for (field_idx, raw_field) in fields_arr.iter().enumerate() {
        let Some(obj) = raw_field.as_object() else {
            continue;
        };
        if is_truthy_flag(obj.get("deleted")) {
            continue;
        }

        let ftype = trimmed_non_empty(obj.get("type"))
            .unwrap_or("")
            .to_ascii_lowercase();
        let label_raw = trimmed_non_empty(obj.get("label"));
        let label_norm = normalize_label(label_raw.unwrap_or(""));
        let is_sensitive = is_truthy_flag(obj.get("sensitive"));
        let preserve_exact = is_sensitive
            || matches!(
                ftype.as_str(),
                "password" | "pin" | "totp" | "one_time_code" | "otp"
            );

        let Some(val) = extract_field_value(obj.get("value"), preserve_exact) else {
            continue;
        };

        let fallback_key = || {
            label_raw
                .map(str::to_owned)
                .or_else(|| (!ftype.is_empty()).then(|| ftype.clone()))
                .unwrap_or_else(|| format!("Field {}", field_idx + 1))
        };

        if matches!(ftype.as_str(), "totp" | "one_time_code" | "otp") {
            if primary_totp.is_none() {
                primary_totp = Some(val);
            } else {
                sensitive_custom.push(RawNamedField {
                    key: fallback_key(),
                    value: Zeroizing::new(val),
                    protected: true,
                    template_kind: None,
                });
            }
            continue;
        }

        if ftype == "url" {
            urls.push(val);
            continue;
        }

        if template == Template::BankCard {
            if card_holder.is_none()
                && (matches!(ftype.as_str(), "cardholder" | "ccname" | "card_holder")
                    || matches!(
                        label_norm.as_str(),
                        "cardholder"
                            | "card holder"
                            | "cardholder name"
                            | "name on card"
                            | "持卡人"
                    ))
            {
                card_holder = Some(val);
                continue;
            }
            if card_number.is_none()
                && (matches!(ftype.as_str(), "ccnum" | "cardnumber" | "card_number")
                    || matches!(
                        label_norm.as_str(),
                        "number" | "card number" | "cc number" | "卡号"
                    ))
            {
                card_number = Some(val);
                continue;
            }
            if card_expiry.is_none()
                && (matches!(
                    ftype.as_str(),
                    "ccexp" | "expiry" | "expdate" | "expiry_date" | "expiration"
                ) || matches!(
                    label_norm.as_str(),
                    "expiry"
                        | "expiry date"
                        | "expiration"
                        | "expiration date"
                        | "valid thru"
                        | "有效期"
                ))
            {
                card_expiry = Some(val);
                continue;
            }
            if card_cvc.is_none()
                && (matches!(
                    ftype.as_str(),
                    "ccv" | "cvc" | "cvv" | "security_code" | "csc"
                ) || matches!(
                    label_norm.as_str(),
                    "cvc"
                        | "cvv"
                        | "cvv2"
                        | "csc"
                        | "security code"
                        | "verification number"
                        | "安全码"
                ))
            {
                card_cvc = Some(val);
                continue;
            }
            if ftype == "pin"
                || matches!(
                    label_norm.as_str(),
                    "pin" | "card pin" | "atm pin" | "transaction pin"
                )
            {
                let key = label_raw.unwrap_or("PIN").to_owned();
                card_extra.push(RawNamedField {
                    key,
                    value: Zeroizing::new(val),
                    protected: true,
                    template_kind: None,
                });
                continue;
            }
            if ftype == "cctyp"
                || matches!(
                    label_norm.as_str(),
                    "type"
                        | "card type"
                        | "brand"
                        | "issuing bank"
                        | "bank"
                        | "bank name"
                        | "发卡行"
                )
            {
                let key = label_raw.unwrap_or("Bank").to_owned();
                card_extra.push(RawNamedField {
                    key,
                    value: Zeroizing::new(val),
                    protected: is_sensitive,
                    template_kind: None,
                });
                continue;
            }
        }

        if template == Template::Identity {
            if id_explicit_full_name.is_none()
                && (matches!(ftype.as_str(), "fullname" | "full_name")
                    || matches!(
                        label_norm.as_str(),
                        "full name" | "fullname" | "name" | "姓名"
                    ))
            {
                id_explicit_full_name = Some(val);
                continue;
            }
            if id_prefix.is_none()
                && (matches!(ftype.as_str(), "name_prefix" | "prefix")
                    || matches!(label_norm.as_str(), "prefix" | "name prefix" | "title"))
            {
                id_prefix = Some(val);
                continue;
            }
            if id_first.is_none()
                && (matches!(ftype.as_str(), "first_name" | "firstname")
                    || matches!(
                        label_norm.as_str(),
                        "first name" | "firstname" | "given name"
                    ))
            {
                id_first = Some(val);
                continue;
            }
            if id_middle.is_none()
                && (matches!(ftype.as_str(), "middle_name" | "middlename")
                    || matches!(
                        label_norm.as_str(),
                        "middle name" | "middlename" | "initial"
                    ))
            {
                id_middle = Some(val);
                continue;
            }
            if id_last.is_none()
                && (matches!(ftype.as_str(), "last_name" | "lastname")
                    || matches!(
                        label_norm.as_str(),
                        "last name" | "lastname" | "surname" | "family name"
                    ))
            {
                id_last = Some(val);
                continue;
            }
            if matches!(
                ftype.as_str(),
                "ssn" | "id_number" | "idnumber" | "national_id" | "passport" | "license"
            ) || matches!(
                label_norm.as_str(),
                "ssn"
                    | "social security number"
                    | "id number"
                    | "id"
                    | "national id"
                    | "passport"
                    | "passport number"
                    | "license"
                    | "license number"
                    | "driver license"
                    | "身份证号"
                    | "证件号"
            ) {
                if id_number.is_none() {
                    id_number = Some(val);
                } else {
                    id_extra.push(RawNamedField {
                        key: fallback_key(),
                        value: Zeroizing::new(val),
                        protected: true,
                        template_kind: None,
                    });
                }
                continue;
            }
            if id_birth_date.is_none()
                && (matches!(ftype.as_str(), "birthdate" | "birth_date" | "dob")
                    || (ftype == "date"
                        && (label_norm.contains("birth")
                            || label_norm.contains("dob")
                            || label_norm.contains("生日")
                            || label_norm.contains("出生")))
                    || matches!(
                        label_norm.as_str(),
                        "birth date"
                            | "birthdate"
                            | "date of birth"
                            | "dob"
                            | "birthday"
                            | "出生日期"
                            | "生日"
                    ))
            {
                id_birth_date = Some(val);
                continue;
            }
            if matches!(
                ftype.as_str(),
                "phone"
                    | "address"
                    | "street"
                    | "city"
                    | "state"
                    | "zip"
                    | "postal_code"
                    | "country"
                    | "gender"
                    | "nationality"
                    | "company"
            ) || matches!(
                label_norm.as_str(),
                "phone"
                    | "mobile"
                    | "telephone"
                    | "address"
                    | "address 1"
                    | "address 2"
                    | "street"
                    | "city"
                    | "state"
                    | "province"
                    | "zip"
                    | "zip code"
                    | "postal code"
                    | "country"
                    | "gender"
                    | "sex"
                    | "nationality"
                    | "company"
                    | "organization"
                    | "occupation"
                    | "job title"
                    | "department"
            ) {
                id_extra.push(RawNamedField {
                    key: fallback_key(),
                    value: Zeroizing::new(val),
                    protected: is_sensitive,
                    template_kind: None,
                });
                continue;
            }
        }

        if template == Template::Server {
            if server_host.is_none()
                && (matches!(ftype.as_str(), "host" | "hostname" | "ip" | "server")
                    || matches!(
                        label_norm.as_str(),
                        "host"
                            | "hostname"
                            | "host name"
                            | "ip"
                            | "ip address"
                            | "server"
                            | "server address"
                            | "主机"
                            | "服务器"
                    ))
            {
                server_host = Some(val);
                continue;
            }
            if server_port.is_none()
                && (ftype == "port" || matches!(label_norm.as_str(), "port" | "ssh port" | "端口"))
            {
                server_port = Some(val);
                continue;
            }
            if server_private_key.is_none()
                && (matches!(
                    ftype.as_str(),
                    "private_key" | "privatekey" | "ssh_key" | "sshkey"
                ) || matches!(
                    label_norm.as_str(),
                    "private key" | "ssh key" | "ssh private key" | "私钥"
                ))
            {
                server_private_key = Some(val);
                continue;
            }
            if matches!(
                label_norm.as_str(),
                "public key" | "ssh public key" | "公钥"
            ) {
                server_extra.push(RawNamedField {
                    key: "PublicKey".to_owned(),
                    value: Zeroizing::new(val),
                    protected: false,
                    template_kind: None,
                });
                continue;
            }
            if matches!(label_norm.as_str(), "fingerprint" | "key fingerprint") {
                server_extra.push(RawNamedField {
                    key: "Fingerprint".to_owned(),
                    value: Zeroizing::new(val),
                    protected: false,
                    template_kind: None,
                });
                continue;
            }
        }

        if ftype == "username" {
            if primary_username.is_none() {
                primary_username = Some(val);
            } else if is_sensitive {
                sensitive_custom.push(RawNamedField {
                    key: fallback_key(),
                    value: Zeroizing::new(val),
                    protected: true,
                    template_kind: None,
                });
            } else {
                plain_custom.push(RawNamedField {
                    key: fallback_key(),
                    value: Zeroizing::new(val),
                    protected: false,
                    template_kind: None,
                });
            }
            continue;
        }

        if ftype == "email" {
            if primary_email.is_none() {
                primary_email = Some(val);
            } else if is_sensitive {
                sensitive_custom.push(RawNamedField {
                    key: fallback_key(),
                    value: Zeroizing::new(val),
                    protected: true,
                    template_kind: None,
                });
            } else {
                plain_custom.push(RawNamedField {
                    key: fallback_key(),
                    value: Zeroizing::new(val),
                    protected: false,
                    template_kind: None,
                });
            }
            continue;
        }

        if ftype == "password" {
            if primary_password.is_none() {
                primary_password = Some(val);
            } else {
                sensitive_custom.push(RawNamedField {
                    key: fallback_key(),
                    value: Zeroizing::new(val),
                    protected: true,
                    template_kind: None,
                });
            }
            continue;
        }

        if is_sensitive || ftype == "pin" {
            sensitive_custom.push(RawNamedField {
                key: fallback_key(),
                value: Zeroizing::new(val),
                protected: true,
                template_kind: None,
            });
        } else {
            plain_custom.push(RawNamedField {
                key: fallback_key(),
                value: Zeroizing::new(val),
                protected: false,
                template_kind: None,
            });
        }
    }

    match (primary_username, primary_email) {
        (Some(u), Some(e)) => {
            record_slot_value(
                CanonicalSlot::Username,
                RawValue::Text(Zeroizing::new(u)),
                values,
                seen_slots,
                slot_samples,
            );
            record_slot_value(
                CanonicalSlot::Email,
                RawValue::Text(Zeroizing::new(e)),
                values,
                seen_slots,
                slot_samples,
            );
        }
        (Some(u), None) => {
            record_slot_value(
                CanonicalSlot::Username,
                RawValue::Text(Zeroizing::new(u)),
                values,
                seen_slots,
                slot_samples,
            );
        }
        (None, Some(e)) => {
            let slot = if matches!(template, Template::Login | Template::Server) {
                CanonicalSlot::Username
            } else {
                CanonicalSlot::Email
            };
            record_slot_value(
                slot,
                RawValue::Text(Zeroizing::new(e)),
                values,
                seen_slots,
                slot_samples,
            );
        }
        (None, None) => {}
    }

    if let Some(pw) = primary_password {
        record_slot_value(
            CanonicalSlot::Password,
            RawValue::Text(Zeroizing::new(pw)),
            values,
            seen_slots,
            slot_samples,
        );
    }

    if !urls.is_empty() {
        let mut iter = urls.into_iter();
        if let Some(first_url) = iter.next() {
            record_slot_value(
                CanonicalSlot::Url,
                RawValue::Text(Zeroizing::new(first_url)),
                values,
                seen_slots,
                slot_samples,
            );
        }
        let extra_urls: Vec<RawNamedField> = iter
            .enumerate()
            .map(|(i, u)| RawNamedField {
                key: format!("URL {}", i + 2),
                value: Zeroizing::new(u),
                protected: false,
                template_kind: None,
            })
            .collect();
        if !extra_urls.is_empty() {
            record_slot_value(
                CanonicalSlot::Urls,
                RawValue::NamedFields(extra_urls),
                values,
                seen_slots,
                slot_samples,
            );
        }
    }

    if let Some(totp) = primary_totp {
        record_slot_value(
            CanonicalSlot::Totp,
            RawValue::Text(Zeroizing::new(totp)),
            values,
            seen_slots,
            slot_samples,
        );
    }

    let mut card_fields = Vec::new();
    if let Some(holder) = card_holder {
        card_fields.push(RawNamedField {
            key: TemplateFieldKind::Cardholder.storage_key().to_owned(),
            value: Zeroizing::new(holder),
            protected: false,
            template_kind: Some(TemplateFieldKind::Cardholder),
        });
    }
    if let Some(num) = card_number {
        card_fields.push(RawNamedField {
            key: TemplateFieldKind::CardNumber.storage_key().to_owned(),
            value: Zeroizing::new(num),
            protected: true,
            template_kind: Some(TemplateFieldKind::CardNumber),
        });
    }
    if let Some(exp) = card_expiry {
        card_fields.push(RawNamedField {
            key: TemplateFieldKind::ExpiryDate.storage_key().to_owned(),
            value: Zeroizing::new(exp),
            protected: false,
            template_kind: Some(TemplateFieldKind::ExpiryDate),
        });
    }
    if let Some(cvc) = card_cvc {
        card_fields.push(RawNamedField {
            key: TemplateFieldKind::SecurityCode.storage_key().to_owned(),
            value: Zeroizing::new(cvc),
            protected: true,
            template_kind: Some(TemplateFieldKind::SecurityCode),
        });
    }
    card_fields.extend(card_extra);
    if !card_fields.is_empty() {
        record_slot_value(
            CanonicalSlot::CreditCard,
            RawValue::NamedFields(card_fields),
            values,
            seen_slots,
            slot_samples,
        );
    }

    let mut identity_fields = Vec::new();
    let assembled_full_name = id_explicit_full_name.or_else(|| {
        let parts: Vec<&str> = [
            id_prefix.as_deref(),
            id_first.as_deref(),
            id_middle.as_deref(),
            id_last.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!parts.is_empty()).then(|| parts.join(" "))
    });
    if let Some(full_name) = assembled_full_name {
        identity_fields.push(RawNamedField {
            key: TemplateFieldKind::FullName.storage_key().to_owned(),
            value: Zeroizing::new(full_name),
            protected: false,
            template_kind: Some(TemplateFieldKind::FullName),
        });
    }
    if let Some(id_num) = id_number {
        identity_fields.push(RawNamedField {
            key: TemplateFieldKind::IdNumber.storage_key().to_owned(),
            value: Zeroizing::new(id_num),
            protected: true,
            template_kind: Some(TemplateFieldKind::IdNumber),
        });
    }
    if let Some(dob) = id_birth_date {
        identity_fields.push(RawNamedField {
            key: TemplateFieldKind::BirthDate.storage_key().to_owned(),
            value: Zeroizing::new(dob),
            protected: false,
            template_kind: Some(TemplateFieldKind::BirthDate),
        });
    }
    identity_fields.extend(id_extra);
    if !identity_fields.is_empty() {
        record_slot_value(
            CanonicalSlot::Identity,
            RawValue::NamedFields(identity_fields),
            values,
            seen_slots,
            slot_samples,
        );
    }

    let mut server_fields = Vec::new();
    if let Some(host) = server_host {
        server_fields.push(RawNamedField {
            key: TemplateFieldKind::Host.storage_key().to_owned(),
            value: Zeroizing::new(host),
            protected: false,
            template_kind: Some(TemplateFieldKind::Host),
        });
    }
    if let Some(port) = server_port {
        server_fields.push(RawNamedField {
            key: TemplateFieldKind::Port.storage_key().to_owned(),
            value: Zeroizing::new(port),
            protected: false,
            template_kind: Some(TemplateFieldKind::Port),
        });
    }
    if let Some(pk) = server_private_key {
        server_fields.push(RawNamedField {
            key: TemplateFieldKind::PrivateKey.storage_key().to_owned(),
            value: Zeroizing::new(pk),
            protected: true,
            template_kind: Some(TemplateFieldKind::PrivateKey),
        });
    }
    server_fields.extend(server_extra);
    if !server_fields.is_empty() {
        record_slot_value(
            CanonicalSlot::Server,
            RawValue::NamedFields(server_fields),
            values,
            seen_slots,
            slot_samples,
        );
    }

    if !plain_custom.is_empty() {
        record_slot_value(
            CanonicalSlot::Fields,
            RawValue::NamedFields(plain_custom),
            values,
            seen_slots,
            slot_samples,
        );
    }

    if !sensitive_custom.is_empty() {
        record_slot_value(
            CanonicalSlot::FieldsSensitive,
            RawValue::NamedFields(sensitive_custom),
            values,
            seen_slots,
            slot_samples,
        );
    }
}

fn extract_enpass_attachments(
    attachments: &[Value],
    total_inline_bytes: &mut usize,
) -> Result<(Vec<RawAttachment>, usize), TransferError> {
    let mut inline = Vec::new();
    let mut unbundled = 0usize;

    for (idx, att) in attachments.iter().enumerate() {
        let Some(obj) = att.as_object() else {
            unbundled = unbundled.saturating_add(1);
            continue;
        };
        let Some(data_raw) = trimmed_non_empty(obj.get("data")) else {
            unbundled = unbundled.saturating_add(1);
            continue;
        };
        let Some(decoded) = decode_base64_attachment(data_raw)? else {
            unbundled = unbundled.saturating_add(1);
            continue;
        };
        if decoded.is_empty() {
            unbundled = unbundled.saturating_add(1);
            continue;
        }
        *total_inline_bytes = total_inline_bytes
            .checked_add(decoded.len())
            .ok_or(TransferError::TooLarge)?;
        if *total_inline_bytes > MAX_1PUX_TOTAL_UNCOMPRESSED_BYTES {
            return Err(TransferError::TooLarge);
        }
        let name = trimmed_non_empty(obj.get("name").or_else(|| obj.get("fileName")))
            .map(str::to_owned)
            .unwrap_or_else(|| format!("attachment-{}", idx + 1));
        inline.push(RawAttachment {
            name,
            bytes: decoded,
        });
    }

    Ok((inline, unbundled))
}

fn decode_base64_attachment(raw: &str) -> Result<Option<Zeroizing<Vec<u8>>>, TransferError> {
    let compact: String = raw.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    let stripped = compact.trim_end_matches('=');
    if stripped.is_empty() {
        return Ok(None);
    }
    if stripped.len().saturating_mul(3) / 4 > MAX_1PUX_SINGLE_ATTACHMENT_BYTES {
        return Err(TransferError::TooLarge);
    }
    let decoded = match STANDARD_NO_PAD
        .decode(stripped)
        .or_else(|_| URL_SAFE_NO_PAD.decode(stripped))
    {
        Ok(bytes) => Zeroizing::new(bytes),
        Err(_) => return Ok(None),
    };
    if decoded.len() > MAX_1PUX_SINGLE_ATTACHMENT_BYTES {
        return Err(TransferError::TooLarge);
    }
    Ok(Some(decoded))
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
            } else if slot == CanonicalSlot::Urls {
                Some(Zeroizing::new(first.value.as_str().to_owned()))
            } else {
                Some(Zeroizing::new(format!(
                    "{}: {}",
                    first.key,
                    first.value.as_str()
                )))
            }
        }
        RawValue::Passkeys(_) => Some(Zeroizing::new(REDACTED_SAMPLE.to_owned())),
        RawValue::Attachments(atts) => atts
            .first()
            .map(|att| Zeroizing::new(att.name.as_str().to_owned())),
    }
}

fn normalize_label(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_space = true;
    for ch in raw.trim().chars() {
        if ch.is_whitespace() || ch == '_' || ch == '-' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

fn is_truthy_flag(val: Option<&Value>) -> bool {
    match val {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => {
            n.as_i64().is_some_and(|i| i != 0) || n.as_u64().is_some_and(|u| u != 0)
        }
        Some(Value::String(s)) => {
            matches!(s.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes")
        }
        _ => false,
    }
}

fn extract_field_value(val: Option<&Value>, preserve_exact_strings: bool) -> Option<String> {
    match val? {
        Value::String(s) => {
            if preserve_exact_strings {
                (!s.is_empty()).then(|| s.clone())
            } else {
                let trimmed = s.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_owned())
            }
        }
        other => scalar_trimmed_non_empty(Some(other)).map(Cow::into_owned),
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
    fn detector_is_mutually_exclusive_with_bitwarden_json() {
        let enpass_by_folder = json!({
            "folders": [{ "uuid": "f1", "title": "Personal", "parent_uuid": "" }],
            "items": []
        });
        let enpass_by_fields = json!({
            "items": [{
                "title": "Server",
                "fields": [{ "uid": 10, "label": "Username", "sensitive": 0, "value": "root" }]
            }]
        });
        let bitwarden = json!({
            "encrypted": false,
            "folders": [{ "id": "f1", "name": "Personal" }],
            "items": [{ "type": 1, "name": "Login", "login": { "username": "u" } }]
        });
        let generic = json!({ "items": [{ "foo": "bar" }] });

        assert!(looks_like_enpass_json(&enpass_by_folder));
        assert!(looks_like_enpass_json(&enpass_by_fields));
        assert!(!super::super::bitwarden_json::looks_like_bitwarden_json(
            &enpass_by_folder
        ));
        assert!(!super::super::bitwarden_json::looks_like_bitwarden_json(
            &enpass_by_fields
        ));

        assert!(!looks_like_enpass_json(&bitwarden));
        assert!(super::super::bitwarden_json::looks_like_bitwarden_json(
            &bitwarden
        ));
        assert!(!looks_like_enpass_json(&generic));
    }

    #[test]
    fn folder_tree_preserves_literal_slashes_and_rejects_cycles_and_excess_depth() {
        let literal_slash = json!({
            "folders": [
                { "uuid": "root-1", "title": "Finance / Tax", "parent_uuid": "" },
                { "uuid": "child-1", "title": "2025/2026", "parent_uuid": "root-1" },
                { "uuid": "leaf-1", "title": "Receipts", "parent_uuid": "child-1" }
            ],
            "items": [
                {
                    "uuid": "item-1",
                    "title": "Receipt Portal",
                    "category": "login",
                    "folders": ["leaf-1"],
                    "fields": [
                        { "uid": 1, "type": "username", "label": "Username", "sensitive": 0, "value": "acct" }
                    ]
                }
            ]
        })
        .to_string();

        let source = parse_enpass_json(&literal_slash).expect("parse nested enpass folders");
        assert_eq!(source.kind, SourceKind::EnpassJson);
        assert_eq!(
            find_record_value(&source, &source.records[0], "folders"),
            &RawValue::GroupSegments(vec![
                "Finance / Tax".into(),
                "2025/2026".into(),
                "Receipts".into(),
            ])
        );

        let cyclic = json!({
            "folders": [
                { "uuid": "a", "title": "A", "parent_uuid": "b" },
                { "uuid": "b", "title": "B", "parent_uuid": "a" }
            ],
            "items": [
                { "uuid": "i1", "title": "Item", "folders": ["a"] }
            ]
        })
        .to_string();
        assert_eq!(parse_enpass_json(&cyclic), Err(TransferError::Corrupted));

        let deep_folders: Vec<Value> = (0..=MAX_IMPORT_DEPTH)
            .map(|i| {
                let parent = if i == 0 {
                    String::new()
                } else {
                    format!("f-{}", i - 1)
                };
                json!({
                    "uuid": format!("f-{i}"),
                    "title": format!("Level {i}"),
                    "parent_uuid": parent
                })
            })
            .collect();
        let too_deep = json!({
            "folders": deep_folders,
            "items": [{ "uuid": "i1", "title": "Deep Item", "folders": [format!("f-{MAX_IMPORT_DEPTH}")] }]
        })
        .to_string();
        assert_eq!(
            parse_enpass_json(&too_deep),
            Err(TransferError::ResourceLimit)
        );
    }

    #[test]
    fn dual_username_email_trashed_deleted_archived_sensitive_and_unbundled_attachments_work() {
        let payload = json!({
            "folders": [{ "uuid": "f-root", "title": "Vault", "parent_uuid": "0" }],
            "items": [
                {
                    "uuid": "trashed-item",
                    "title": "Should Be Skipped",
                    "trashed": 1,
                    "fields": [
                        { "uid": 1, "type": "password", "label": "Password", "sensitive": 1, "value": "ignored" }
                    ]
                },
                {
                    "uuid": "login-both",
                    "title": "Dual Account",
                    "subtitle": "alice-sub",
                    "category": "login",
                    "template_type": "login.default",
                    "archived": 1,
                    "trashed": 0,
                    "folders": ["f-root"],
                    "note": "Keep this note",
                    "fields": [
                        { "uid": 1, "type": "username", "label": "Username", "sensitive": 0, "deleted": 0, "value": "alice_handle" },
                        { "uid": 2, "type": "email", "label": "E-mail", "sensitive": 0, "deleted": 0, "value": "alice@example.com" },
                        { "uid": 3, "type": "password", "label": "Password", "sensitive": 1, "deleted": 0, "value": "synthetic-pw-1" },
                        { "uid": 4, "type": "password", "label": "Secondary PIN", "sensitive": 1, "deleted": 0, "value": "synthetic-pin-2" },
                        { "uid": 5, "type": "url", "label": "Website", "sensitive": 0, "deleted": 0, "value": "https://app.example.com" },
                        { "uid": 6, "type": "url", "label": "Alt Website", "sensitive": 0, "deleted": 0, "value": "https://alt.example.com" },
                        { "uid": 7, "type": "totp", "label": "One-time code", "sensitive": 1, "deleted": 0, "value": "JBSWY3DPEHPK3PXP" },
                        { "uid": 8, "type": "text", "label": "Workspace", "sensitive": 0, "deleted": 0, "value": "apac" },
                        { "uid": 9, "type": "text", "label": "API Token", "sensitive": 1, "deleted": 0, "value": "synthetic-token" },
                        { "uid": 10, "type": "text", "label": "Deleted Field", "sensitive": 0, "deleted": 1, "value": "must-not-appear" },
                        { "uid": 11, "type": "text", "label": "Empty Field", "sensitive": 0, "deleted": 0, "value": "   " }
                    ],
                    "attachments": [
                        { "name": "external-backup.key", "kind": "external" }
                    ]
                },
                {
                    "uuid": "login-email-only",
                    "title": "Email Only Login",
                    "category": "login",
                    "trashed": 0,
                    "fields": [
                        { "uid": 1, "type": "email", "label": "E-mail", "sensitive": 0, "deleted": 0, "value": "solo@example.com" }
                    ]
                }
            ]
        })
        .to_string();

        let source = parse_enpass_json(&payload).expect("parse enpass login items");
        assert_eq!(source.records.len(), 2);

        let rec1 = &source.records[0];
        assert_eq!(rec1.record_label, "条目 #1");
        assert_eq!(rec1.template_hint, Some(Template::Login));
        assert_eq!(
            find_record_value(&source, rec1, "username"),
            &RawValue::Text(Zeroizing::new("alice_handle".into()))
        );
        assert_eq!(
            find_record_value(&source, rec1, "email"),
            &RawValue::Text(Zeroizing::new("alice@example.com".into()))
        );
        assert_eq!(
            find_slot(&source, "email").default_target,
            TargetSlot::CustomPlain
        );
        assert_eq!(
            find_slot(&source, "subtitle").default_target,
            TargetSlot::CustomPlain
        );
        assert_eq!(
            find_record_value(&source, rec1, "subtitle"),
            &RawValue::Text(Zeroizing::new("alice-sub".into()))
        );
        assert_eq!(
            find_record_value(&source, rec1, "archived"),
            &RawValue::Tags(vec!["已归档".into()])
        );
        assert_eq!(
            find_record_value(&source, rec1, "url"),
            &RawValue::Text(Zeroizing::new("https://app.example.com".into()))
        );
        match find_record_value(&source, rec1, "urls") {
            RawValue::NamedFields(extra_urls) => {
                assert_eq!(extra_urls.len(), 1);
                assert_eq!(extra_urls[0].key, "URL 2");
                assert_eq!(extra_urls[0].value.as_str(), "https://alt.example.com");
            }
            other => panic!("unexpected urls: {other:?}"),
        }

        match find_record_value(&source, rec1, "fields") {
            RawValue::NamedFields(plain) => {
                assert_eq!(plain.len(), 1);
                assert_eq!(plain[0].key, "Workspace");
                assert_eq!(plain[0].value.as_str(), "apac");
                assert!(!plain[0].protected);
            }
            other => panic!("unexpected plain fields: {other:?}"),
        }

        match find_record_value(&source, rec1, "fields.sensitive") {
            RawValue::NamedFields(sens) => {
                assert_eq!(sens.len(), 2);
                assert_eq!(sens[0].key, "Secondary PIN");
                assert!(sens[0].protected);
                assert_eq!(sens[1].key, "API Token");
                assert!(sens[1].protected);
            }
            other => panic!("unexpected sensitive fields: {other:?}"),
        }

        let sens_slot = find_slot(&source, "fields.sensitive");
        assert_eq!(
            sens_slot.display_sample(TargetSlot::CustomPlain).as_deref(),
            Some(REDACTED_SAMPLE)
        );

        let att_slot = find_slot(&source, "attachments");
        assert_eq!(
            att_slot.unimportable,
            Some(UnimportableReason::AttachmentNotBundled { count: 1 })
        );
        assert!(att_slot.allowed_targets.is_empty());

        let rec2 = &source.records[1];
        assert_eq!(rec2.record_label, "条目 #2");
        assert_eq!(
            find_record_value(&source, rec2, "username"),
            &RawValue::Text(Zeroizing::new("solo@example.com".into()))
        );
        let email_slot_id = find_slot(&source, "email").id;
        assert!(rec2.values.iter().all(|(id, _)| *id != email_slot_id));
    }

    #[test]
    fn all_five_enpass_templates_map_semantic_slots() {
        let payload = json!({
            "items": [
                {
                    "uuid": "1",
                    "title": "Standard Login",
                    "category": "login",
                    "template_type": "login.default",
                    "fields": [
                        { "uid": 1, "type": "username", "label": "Username", "sensitive": 0, "value": "user1" }
                    ]
                },
                {
                    "uuid": "2",
                    "title": "Private Memo",
                    "category": "note",
                    "template_type": "note.default",
                    "note": "Encrypted thoughts"
                },
                {
                    "uuid": "3",
                    "title": "Bank Card",
                    "category": "creditcard",
                    "template_type": "finance.creditcard",
                    "fields": [
                        { "uid": 1, "type": "cardholder", "label": "Cardholder", "sensitive": 0, "value": "Ada Lovelace" },
                        { "uid": 2, "type": "ccnum", "label": "Number", "sensitive": 1, "value": "4111000000001111" },
                        { "uid": 3, "type": "ccexp", "label": "Expiry date", "sensitive": 0, "value": "08/2029" },
                        { "uid": 4, "type": "ccv", "label": "CVC", "sensitive": 1, "value": "321" },
                        { "uid": 5, "type": "pin", "label": "ATM PIN", "sensitive": 1, "value": "9999" },
                        { "uid": 6, "type": "cctyp", "label": "Issuing Bank", "sensitive": 0, "value": "Synthetic Bank" }
                    ]
                },
                {
                    "uuid": "4",
                    "title": "National ID",
                    "category": "identity",
                    "template_type": "identity.default",
                    "fields": [
                        { "uid": 1, "type": "text", "label": "First name", "sensitive": 0, "value": "Ada" },
                        { "uid": 2, "type": "text", "label": "Last name", "sensitive": 0, "value": "Lovelace" },
                        { "uid": 3, "type": "ssn", "label": "ID Number", "sensitive": 1, "value": "ID-18151210" },
                        { "uid": 4, "type": "date", "label": "Birth date", "sensitive": 0, "value": "1815-12-10" },
                        { "uid": 5, "type": "text", "label": "Country", "sensitive": 0, "value": "UK" }
                    ]
                },
                {
                    "uuid": "5",
                    "title": "SSH Bastion",
                    "category": "computer",
                    "template_type": "computer.server",
                    "fields": [
                        { "uid": 1, "type": "username", "label": "Username", "sensitive": 0, "value": "deploy" },
                        { "uid": 2, "type": "text", "label": "Hostname", "sensitive": 0, "value": "bastion.example.internal" },
                        { "uid": 3, "type": "text", "label": "Port", "sensitive": 0, "value": "2222" },
                        { "uid": 4, "type": "multiline", "label": "Private Key", "sensitive": 1, "value": "synthetic-ssh-private-key" }
                    ]
                }
            ]
        })
        .to_string();

        let source = parse_enpass_json(&payload).expect("parse five enpass templates");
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

        match find_record_value(&source, &source.records[2], "creditcard") {
            RawValue::NamedFields(fields) => {
                assert_eq!(fields[0].template_kind, Some(TemplateFieldKind::Cardholder));
                assert_eq!(fields[0].value.as_str(), "Ada Lovelace");
                assert!(!fields[0].protected);

                assert_eq!(fields[1].template_kind, Some(TemplateFieldKind::CardNumber));
                assert!(fields[1].protected);

                assert_eq!(fields[2].template_kind, Some(TemplateFieldKind::ExpiryDate));
                assert_eq!(fields[2].value.as_str(), "08/2029");

                assert_eq!(
                    fields[3].template_kind,
                    Some(TemplateFieldKind::SecurityCode)
                );
                assert!(fields[3].protected);

                assert_eq!(fields[4].key, "ATM PIN");
                assert!(fields[4].protected);
                assert_eq!(fields[5].key, "Issuing Bank");
                assert!(!fields[5].protected);
            }
            other => panic!("unexpected creditcard value: {other:?}"),
        }

        match find_record_value(&source, &source.records[3], "identity") {
            RawValue::NamedFields(fields) => {
                assert_eq!(fields[0].template_kind, Some(TemplateFieldKind::FullName));
                assert_eq!(fields[0].value.as_str(), "Ada Lovelace");
                assert!(!fields[0].protected);

                assert_eq!(fields[1].template_kind, Some(TemplateFieldKind::IdNumber));
                assert_eq!(fields[1].value.as_str(), "ID-18151210");
                assert!(fields[1].protected);

                assert_eq!(fields[2].template_kind, Some(TemplateFieldKind::BirthDate));
                assert_eq!(fields[2].value.as_str(), "1815-12-10");
                assert!(!fields[2].protected);

                assert_eq!(fields[3].key, "Country");
                assert_eq!(fields[3].value.as_str(), "UK");
            }
            other => panic!("unexpected identity value: {other:?}"),
        }

        match find_record_value(&source, &source.records[4], "server") {
            RawValue::NamedFields(fields) => {
                assert_eq!(fields[0].template_kind, Some(TemplateFieldKind::Host));
                assert_eq!(fields[0].value.as_str(), "bastion.example.internal");
                assert_eq!(fields[1].template_kind, Some(TemplateFieldKind::Port));
                assert_eq!(fields[1].value.as_str(), "2222");
                assert_eq!(fields[2].template_kind, Some(TemplateFieldKind::PrivateKey));
                assert!(fields[2].protected);
            }
            other => panic!("unexpected server value: {other:?}"),
        }

        let via_router =
            crate::transfer::parse_import_source(payload.as_bytes(), Some("enpass.json"))
                .expect("dispatch enpass json via parse_import_source");
        assert_eq!(via_router.kind, SourceKind::EnpassJson);
        let mappings = crate::transfer::default_slot_mappings(&via_router.slots);
        let options = crate::transfer::ImportOptions {
            csv_has_header: true,
            destination: crate::transfer::ImportDestination::ExistingHierarchy,
            skip_exact_duplicates: true,
        };
        let db = keepass::Database::new();
        let (preview, plan) = crate::transfer::build_import_preview(
            "enpass.json",
            &via_router,
            &mappings,
            &options,
            "导入 · 2026-12-26",
            &db,
        )
        .expect("build preview for enpass five templates");
        assert_eq!(preview.importable_entries, 5);
        assert!(plan.anomalies.is_empty());
    }
}
