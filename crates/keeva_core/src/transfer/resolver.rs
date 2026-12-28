use std::collections::HashSet;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use keepass::{
    Database,
    db::{EntryRef, GroupId, GroupRef, Value, fields},
};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::{
    kdbx::{
        MAX_BINARIES, MAX_BINARY_BYTES, MAX_ENTRIES, MAX_GROUPS, check_database_limits,
        writer::WriteError,
    },
    passkey::{
        PasskeyRecord,
        crypto::decode_private_key_pem,
        schema::{is_passkey_field, read_summary, write_record},
    },
    template::{STANDARD_LABELS, Template, TemplateFieldKind},
    totp::prepare_configuration,
    view::{bin, reserved_field},
};

use super::types::{
    AnomalyKind, FieldAnomaly, ImportAppliedSummary, ImportDestination, ImportOptions,
    ImportPreview, MAX_IMPORT_DEPTH, MAX_IMPORT_ENTRIES, MAX_IMPORT_GROUPS, RawAttachment,
    RawImportSource, RawNamedField, RawRecord, RawValue, ResolvedCustomField, ResolvedEntry,
    ResolvedGroup, ResolvedImportPlan, SlotId, SourceSlot, StagedSlotView, TargetSlot,
    TransferError,
};

const MAX_GROUP_NAME_BYTES: usize = 4096;
const TEMPLATE_STORAGE_KEYS: [&str; 10] = [
    "Cardholder",
    "CardNumber",
    "ExpiryDate",
    "SecurityCode",
    "FullName",
    "IdNumber",
    "BirthDate",
    "Host",
    "Port",
    "PrivateKey",
];

pub fn default_slot_mappings(slots: &[SourceSlot]) -> Vec<(SlotId, TargetSlot)> {
    slots
        .iter()
        .filter(|slot| slot.unimportable.is_none())
        .map(|slot| (slot.id, slot.default_target))
        .collect()
}

pub fn apply_slot_target(
    mappings: &mut [(SlotId, TargetSlot)],
    slot_id: SlotId,
    new_target: TargetSlot,
) -> bool {
    if !mappings.iter().any(|(id, _)| *id == slot_id) {
        return false;
    }
    if new_target.is_single_value() {
        for (other_id, target) in mappings.iter_mut() {
            if *other_id != slot_id && *target == new_target {
                *target = TargetSlot::Ignore;
            }
        }
    }
    if let Some((_, slot_target)) = mappings.iter_mut().find(|(id, _)| *id == slot_id) {
        *slot_target = new_target;
        true
    } else {
        false
    }
}

pub fn is_mapping_modified(slots: &[SourceSlot], mappings: &[(SlotId, TargetSlot)]) -> bool {
    slots
        .iter()
        .filter(|slot| slot.unimportable.is_none())
        .any(|slot| effective_slot_target(slot, mappings) != slot.default_target)
}

fn effective_slot_target(slot: &SourceSlot, mappings: &[(SlotId, TargetSlot)]) -> TargetSlot {
    if slot.unimportable.is_some() {
        return TargetSlot::Ignore;
    }
    let candidate = mappings
        .iter()
        .find(|(id, _)| *id == slot.id)
        .map_or(slot.default_target, |(_, target)| *target);
    if slot.allowed_targets.contains(&candidate) {
        candidate
    } else {
        TargetSlot::Ignore
    }
}

pub fn unescape_csv_group_path(raw: &str) -> Vec<String> {
    let mut segments = Vec::new();
    let mut current = String::new();
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => match chars.next() {
                Some('/') => current.push('/'),
                Some('\\') => current.push('\\'),
                Some(other) => {
                    current.push('\\');
                    current.push(other);
                }
                None => current.push('\\'),
            },
            '/' => {
                let cleaned = clean_singleline_text(&current);
                if !cleaned.is_empty() {
                    segments.push(cleaned);
                }
                current.clear();
            }
            other => current.push(other),
        }
    }
    let cleaned = clean_singleline_text(&current);
    if !cleaned.is_empty() {
        segments.push(cleaned);
    }
    segments
}

pub fn build_import_preview(
    file_name: &str,
    source: &RawImportSource,
    mappings: &[(SlotId, TargetSlot)],
    options: &ImportOptions,
    default_new_group_name: &str,
    existing_db: &Database,
) -> Result<(ImportPreview, ResolvedImportPlan), TransferError> {
    let is_csv = source.kind.is_csv();
    let mut staged_slots = Vec::with_capacity(source.slots.len());
    let mut active_slots: Vec<(&SourceSlot, TargetSlot, String)> =
        Vec::with_capacity(source.slots.len());

    for slot in &source.slots {
        let label = slot.display_label(is_csv, options.csv_has_header);
        if slot.unimportable.is_some() {
            staged_slots.push(StagedSlotView {
                id: slot.id,
                label,
                sample: slot.display_sample(TargetSlot::Ignore),
                target: TargetSlot::Ignore,
                default_target: TargetSlot::Ignore,
                allowed_targets: Vec::new(),
                unimportable: slot.unimportable,
            });
        } else {
            let current_target = effective_slot_target(slot, mappings);
            let sample = slot.display_sample(current_target);
            staged_slots.push(StagedSlotView {
                id: slot.id,
                label: label.clone(),
                sample,
                target: current_target,
                default_target: slot.default_target,
                allowed_targets: slot.allowed_targets.clone(),
                unimportable: None,
            });
            active_slots.push((slot, current_target, label));
        }
    }

    let mapping_modified = staged_slots
        .iter()
        .any(|slot| slot.unimportable.is_none() && slot.target != slot.default_target);

    let no_fields_selected = !active_slots
        .iter()
        .any(|(_, target, _)| target.is_content_bearing());

    if no_fields_selected {
        let plan = ResolvedImportPlan {
            destination: options.destination.clone(),
            root_entries: Vec::new(),
            groups: Vec::new(),
            importable_entries: 0,
            importable_groups: 0,
            importable_attachments: 0,
            duplicate_count: 0,
            no_fields_selected: true,
            anomalies: Vec::new(),
        };
        let preview = ImportPreview {
            file_name: file_name.to_owned(),
            is_csv,
            csv_has_header: options.csv_has_header,
            mapping_modified,
            slots: staged_slots,
            destination: options.destination.clone(),
            default_new_group_name: default_new_group_name.to_owned(),
            skip_exact_duplicates: options.skip_exact_duplicates,
            duplicate_count: 0,
            importable_entries: 0,
            importable_attachments: 0,
            no_fields_selected: true,
            anomalies: Vec::new(),
        };
        return Ok((preview, plan));
    }

    if source.records.len() > MAX_IMPORT_ENTRIES {
        return Err(TransferError::TooManyItems);
    }

    let missing_field_labels = compute_missing_field_labels(&active_slots);
    let mut seen_fingerprints = collect_existing_fingerprints(existing_db);

    let mut root_entries = Vec::new();
    let mut groups: Vec<ResolvedGroup> = Vec::new();
    let mut importable_entries = 0_usize;
    let mut importable_groups = 0_usize;
    let mut importable_attachments = 0_usize;
    let mut duplicate_count = 0_usize;
    let mut candidate_entries = 0_usize;
    let mut anomalies = Vec::new();

    for record in &source.records {
        let evaluated =
            evaluate_record(record, &active_slots, &missing_field_labels, &mut anomalies)?;
        for (group_path, entry) in evaluated {
            candidate_entries += 1;
            if candidate_entries > MAX_IMPORT_ENTRIES {
                return Err(TransferError::TooManyItems);
            }
            let fp = fingerprint_resolved_entry(&entry);
            let is_duplicate = !seen_fingerprints.insert(fp);
            if is_duplicate {
                duplicate_count += 1;
                if options.skip_exact_duplicates {
                    continue;
                }
            }
            importable_entries += 1;
            importable_attachments += entry.attachments.len();
            insert_into_plan_tree(
                &mut root_entries,
                &mut groups,
                &mut importable_groups,
                &group_path,
                entry,
            )?;
        }
    }

    let plan = ResolvedImportPlan {
        destination: options.destination.clone(),
        root_entries,
        groups,
        importable_entries,
        importable_groups,
        importable_attachments,
        duplicate_count,
        no_fields_selected: false,
        anomalies: anomalies.clone(),
    };
    let preview = ImportPreview {
        file_name: file_name.to_owned(),
        is_csv,
        csv_has_header: options.csv_has_header,
        mapping_modified,
        slots: staged_slots,
        destination: options.destination.clone(),
        default_new_group_name: default_new_group_name.to_owned(),
        skip_exact_duplicates: options.skip_exact_duplicates,
        duplicate_count,
        importable_entries,
        importable_attachments,
        no_fields_selected: false,
        anomalies,
    };
    Ok((preview, plan))
}

struct NoteContribution {
    label: String,
    value: Zeroizing<String>,
    is_named_field: bool,
    is_native_notes_slot: bool,
}

fn evaluate_record(
    record: &RawRecord,
    active_slots: &[(&SourceSlot, TargetSlot, String)],
    missing_field_labels: &[String],
    anomalies: &mut Vec<FieldAnomaly>,
) -> Result<Vec<(Vec<String>, ResolvedEntry)>, TransferError> {
    let mut entry = ResolvedEntry::default();
    let mut group_path: Vec<String> = Vec::new();
    let mut note_parts: Vec<NoteContribution> = Vec::new();
    let mut extra_passkeys: Vec<PasskeyRecord> = Vec::new();

    for &(slot, target, ref slot_label) in active_slots {
        if target == TargetSlot::Ignore {
            continue;
        }
        for (val_slot_id, raw_val) in &record.values {
            if *val_slot_id != slot.id {
                continue;
            }
            apply_raw_value_to_target(
                record,
                slot,
                target,
                slot_label,
                raw_val,
                &mut entry,
                &mut group_path,
                &mut note_parts,
                &mut extra_passkeys,
                anomalies,
            )?;
        }
    }

    entry.notes = merge_note_contributions(note_parts);

    if is_resolved_entry_empty(&entry) {
        anomalies.push(FieldAnomaly {
            record_label: record.record_label.clone(),
            kind: AnomalyKind::EmptyRecordSkipped {
                missing_fields: missing_field_labels.to_vec(),
            },
        });
        return Ok(Vec::new());
    }

    if entry.template.is_none() {
        entry.template = Some(record.template_hint.unwrap_or(Template::Login));
    }

    let mut results = Vec::with_capacity(1 + extra_passkeys.len());
    let companion_title = entry.title.clone();
    let companion_username = entry.username.clone();
    let companion_url = entry.url.clone();
    let companion_tags = entry.tags.clone();

    results.push((group_path.clone(), entry));

    for pk in extra_passkeys {
        let title = if companion_title.is_empty() {
            pk.rp_id.clone()
        } else {
            companion_title.clone()
        };
        let username = if !pk.username.is_empty() {
            pk.username.clone()
        } else {
            companion_username.clone()
        };
        let companion = ResolvedEntry {
            title,
            username,
            password: Zeroizing::new(String::new()),
            url: companion_url.clone(),
            notes: Zeroizing::new(String::new()),
            totp_uri: None,
            tags: companion_tags.clone(),
            template: Some(Template::Login),
            passkey: Some(pk),
            custom_fields: Vec::new(),
            attachments: Vec::new(),
        };
        results.push((group_path.clone(), companion));
    }

    Ok(results)
}

#[allow(clippy::too_many_arguments)]
fn apply_raw_value_to_target(
    record: &RawRecord,
    slot: &SourceSlot,
    target: TargetSlot,
    slot_label: &str,
    raw_val: &RawValue,
    entry: &mut ResolvedEntry,
    group_path: &mut Vec<String>,
    note_parts: &mut Vec<NoteContribution>,
    extra_passkeys: &mut Vec<PasskeyRecord>,
    anomalies: &mut Vec<FieldAnomaly>,
) -> Result<(), TransferError> {
    match target {
        TargetSlot::Ignore => {}
        TargetSlot::GroupPath => {
            let parsed = match raw_val {
                RawValue::GroupSegments(segs) => segs
                    .iter()
                    .map(|seg| clean_singleline_text(seg))
                    .filter(|seg| !seg.is_empty())
                    .collect(),
                RawValue::Text(text) => unescape_csv_group_path(text.as_str()),
                RawValue::Tags(tags) => tags
                    .iter()
                    .map(|tag| clean_singleline_text(tag))
                    .filter(|tag| !tag.is_empty())
                    .collect(),
                _ => Vec::new(),
            };
            if parsed.len() > MAX_IMPORT_DEPTH {
                return Err(TransferError::ResourceLimit);
            }
            if !parsed.is_empty() {
                *group_path = parsed;
            }
        }
        TargetSlot::Title => {
            if let Some(text) = raw_value_as_scalar_text(raw_val) {
                let cleaned = clean_singleline_text(&text);
                if !cleaned.is_empty() {
                    entry.title = cleaned;
                }
            }
        }
        TargetSlot::Username => {
            if let Some(text) = raw_value_as_scalar_text(raw_val) {
                let cleaned = clean_singleline_text(&text);
                if !cleaned.is_empty() {
                    entry.username = cleaned;
                }
            }
        }
        TargetSlot::Password => {
            if let Some(text) = raw_value_as_scalar_text(raw_val)
                && !text.trim().is_empty()
            {
                entry.password = text;
            }
        }
        TargetSlot::Url => {
            if let Some(text) = raw_value_as_scalar_text(raw_val) {
                let cleaned = clean_singleline_text(&text);
                if !cleaned.is_empty() {
                    entry.url = cleaned;
                }
            }
        }
        TargetSlot::Totp => {
            if let Some(text) = raw_value_as_scalar_text(raw_val) {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    match prepare_configuration(trimmed) {
                        Some(normalized_uri) => entry.totp_uri = Some(normalized_uri),
                        None => anomalies.push(FieldAnomaly {
                            record_label: record.record_label.clone(),
                            kind: AnomalyKind::InvalidFieldIgnored {
                                field_name: TargetSlot::Totp.display_name_zh().to_owned(),
                            },
                        }),
                    }
                }
            }
        }
        TargetSlot::Notes => match raw_val {
            RawValue::NamedFields(fields) => {
                for field in fields {
                    let cleaned = clean_multiline_note(&field.value);
                    if !cleaned.is_empty() {
                        note_parts.push(NoteContribution {
                            label: clean_singleline_text(&field.key),
                            value: cleaned,
                            is_named_field: true,
                            is_native_notes_slot: false,
                        });
                    }
                }
            }
            _ => {
                if let Some(text) = raw_value_as_scalar_text(raw_val) {
                    let cleaned = clean_multiline_note(&text);
                    if !cleaned.is_empty() {
                        note_parts.push(NoteContribution {
                            label: clean_singleline_text(slot_label),
                            value: cleaned,
                            is_named_field: false,
                            is_native_notes_slot: slot.default_target == TargetSlot::Notes,
                        });
                    }
                }
            }
        },
        TargetSlot::Tags => match raw_val {
            RawValue::Tags(tags) | RawValue::GroupSegments(tags) => {
                for raw_tag in tags {
                    push_split_tags(&mut entry.tags, raw_tag);
                }
            }
            _ => {
                if let Some(text) = raw_value_as_scalar_text(raw_val) {
                    push_split_tags(&mut entry.tags, text.as_str());
                }
            }
        },
        TargetSlot::BankCardFields => {
            apply_template_bundle(Template::BankCard, slot_label, raw_val, entry, note_parts)
        }
        TargetSlot::IdentityFields => {
            apply_template_bundle(Template::Identity, slot_label, raw_val, entry, note_parts)
        }
        TargetSlot::ServerFields => {
            apply_template_bundle(Template::Server, slot_label, raw_val, entry, note_parts)
        }
        TargetSlot::PasskeyBundle => {
            if let RawValue::Passkeys(passkeys) = raw_val {
                for pk in passkeys {
                    if let Some(valid_pk) = validate_and_canonicalize_passkey(pk) {
                        if entry.passkey.is_none() {
                            entry.passkey = Some(valid_pk);
                        } else {
                            extra_passkeys.push(valid_pk);
                        }
                    } else {
                        anomalies.push(FieldAnomaly {
                            record_label: record.record_label.clone(),
                            kind: AnomalyKind::InvalidFieldIgnored {
                                field_name: TargetSlot::PasskeyBundle.display_name_zh().to_owned(),
                            },
                        });
                    }
                }
            }
        }
        TargetSlot::AttachmentBundle => {
            if let RawValue::Attachments(attachments) = raw_val {
                for att in attachments {
                    let name = allocate_attachment_name(&entry.attachments, &att.name);
                    entry.attachments.push(RawAttachment {
                        name,
                        bytes: att.bytes.clone(),
                    });
                }
            }
        }
        TargetSlot::CustomPlain | TargetSlot::CustomProtected => {
            let protected = target == TargetSlot::CustomProtected;
            match raw_val {
                RawValue::NamedFields(fields) => {
                    for field in fields {
                        let cleaned = clean_custom_value(&field.value, protected);
                        if !cleaned.is_empty() {
                            insert_custom_field(
                                &mut entry.custom_fields,
                                &field.key,
                                cleaned,
                                protected,
                            );
                        }
                    }
                }
                _ => {
                    if let Some(text) = raw_value_as_scalar_text(raw_val) {
                        let cleaned = clean_custom_value(&text, protected);
                        if !cleaned.is_empty() {
                            insert_custom_field(
                                &mut entry.custom_fields,
                                slot_label,
                                cleaned,
                                protected,
                            );
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn apply_template_bundle(
    target_template: Template,
    slot_label: &str,
    raw_val: &RawValue,
    entry: &mut ResolvedEntry,
    note_parts: &mut Vec<NoteContribution>,
) {
    match raw_val {
        RawValue::NamedFields(fields) => {
            let has_any = fields.iter().any(|field| !field.value.trim().is_empty());
            if !has_any {
                return;
            }
            entry.template = Some(target_template);
            for field in fields {
                apply_single_template_field(target_template, field, entry, note_parts);
            }
        }
        _ => {
            if let Some(text) = raw_value_as_scalar_text(raw_val) {
                let cleaned = clean_custom_value(&text, false);
                if !cleaned.is_empty() {
                    entry.template = Some(target_template);
                    insert_custom_field(&mut entry.custom_fields, slot_label, cleaned, false);
                }
            }
        }
    }
}

fn apply_single_template_field(
    target_template: Template,
    field: &RawNamedField,
    entry: &mut ResolvedEntry,
    note_parts: &mut Vec<NoteContribution>,
) {
    if field.value.trim().is_empty() {
        return;
    }
    let matched_spec = field.template_kind.and_then(|kind| {
        target_template
            .field_specs()
            .iter()
            .find(|spec| spec.kind == kind)
    });
    if let Some(spec) = matched_spec {
        match spec.kind {
            TemplateFieldKind::Title => {
                let cleaned = clean_singleline_text(&field.value);
                if !cleaned.is_empty() {
                    if entry.title.is_empty() {
                        entry.title = cleaned;
                    } else {
                        insert_custom_field(
                            &mut entry.custom_fields,
                            &field.key,
                            Zeroizing::new(cleaned),
                            false,
                        );
                    }
                }
            }
            TemplateFieldKind::Username => {
                let cleaned = clean_singleline_text(&field.value);
                if !cleaned.is_empty() {
                    if entry.username.is_empty() {
                        entry.username = cleaned;
                    } else {
                        insert_custom_field(
                            &mut entry.custom_fields,
                            &field.key,
                            Zeroizing::new(cleaned),
                            false,
                        );
                    }
                }
            }
            TemplateFieldKind::Password => {
                if entry.password.is_empty() {
                    entry.password = field.value.clone();
                } else {
                    insert_custom_field(
                        &mut entry.custom_fields,
                        &field.key,
                        field.value.clone(),
                        true,
                    );
                }
            }
            TemplateFieldKind::Url => {
                let cleaned = clean_singleline_text(&field.value);
                if !cleaned.is_empty() {
                    if entry.url.is_empty() {
                        entry.url = cleaned;
                    } else {
                        insert_custom_field(
                            &mut entry.custom_fields,
                            &field.key,
                            Zeroizing::new(cleaned),
                            false,
                        );
                    }
                }
            }
            TemplateFieldKind::Notes => {
                let cleaned = clean_multiline_note(&field.value);
                if !cleaned.is_empty() {
                    note_parts.push(NoteContribution {
                        label: clean_singleline_text(&field.key),
                        value: cleaned,
                        is_named_field: true,
                        is_native_notes_slot: false,
                    });
                }
            }
            TemplateFieldKind::Cardholder
            | TemplateFieldKind::CardNumber
            | TemplateFieldKind::ExpiryDate
            | TemplateFieldKind::SecurityCode
            | TemplateFieldKind::FullName
            | TemplateFieldKind::IdNumber
            | TemplateFieldKind::BirthDate
            | TemplateFieldKind::Host
            | TemplateFieldKind::Port
            | TemplateFieldKind::PrivateKey => {
                let cleaned = clean_custom_value(&field.value, spec.protected);
                if !cleaned.is_empty() {
                    let already_present = entry
                        .custom_fields
                        .iter()
                        .any(|cf| cf.name.eq_ignore_ascii_case(spec.storage_key));
                    if !already_present {
                        entry.custom_fields.push(ResolvedCustomField {
                            name: spec.storage_key.to_owned(),
                            value: cleaned,
                            protected: spec.protected,
                        });
                    } else {
                        insert_custom_field(
                            &mut entry.custom_fields,
                            &field.key,
                            cleaned,
                            spec.protected,
                        );
                    }
                }
            }
        }
    } else {
        let cleaned = clean_custom_value(&field.value, field.protected);
        if !cleaned.is_empty() {
            insert_custom_field(
                &mut entry.custom_fields,
                &field.key,
                cleaned,
                field.protected,
            );
        }
    }
}

fn validate_and_canonicalize_passkey(pk: &PasskeyRecord) -> Option<PasskeyRecord> {
    let rp_id = pk.rp_id.trim();
    let username = pk.username.trim();
    if rp_id.is_empty()
        || username.is_empty()
        || pk.credential_id.is_empty()
        || pk.user_handle.is_empty()
        || pk.private_key_pem.trim().is_empty()
        || decode_private_key_pem(&pk.private_key_pem).is_err()
    {
        return None;
    }
    let user_display_name = pk
        .user_display_name
        .as_deref()
        .map(clean_singleline_text)
        .filter(|name| !name.is_empty());
    Some(PasskeyRecord {
        credential_id_b64: URL_SAFE_NO_PAD.encode(&pk.credential_id),
        credential_id: pk.credential_id.clone(),
        rp_id: rp_id.to_ascii_lowercase(),
        user_handle_b64: URL_SAFE_NO_PAD.encode(&pk.user_handle),
        user_handle: pk.user_handle.clone(),
        username: clean_singleline_text(username),
        user_display_name,
        private_key_pem: Zeroizing::new(pk.private_key_pem.trim().to_owned()),
    })
}

fn allocate_attachment_name(existing: &[RawAttachment], raw_name: &str) -> String {
    let cleaned = clean_singleline_text(raw_name);
    let base = if cleaned.is_empty() {
        "attachment".to_owned()
    } else {
        cleaned
    };
    if !existing.iter().any(|att| att.name == base) {
        return base;
    }
    let mut suffix = 2_usize;
    loop {
        let candidate = format!("{base} ({suffix})");
        if !existing.iter().any(|att| att.name == candidate) {
            return candidate;
        }
        suffix += 1;
    }
}

fn is_reserved_custom_key(name: &str) -> bool {
    reserved_field(name)
        || STANDARD_LABELS
            .iter()
            .any(|label| name.eq_ignore_ascii_case(label))
        || TEMPLATE_STORAGE_KEYS
            .iter()
            .any(|key| name.eq_ignore_ascii_case(key))
}

fn insert_custom_field(
    fields: &mut Vec<ResolvedCustomField>,
    raw_key: &str,
    value: Zeroizing<String>,
    protected: bool,
) {
    let cleaned_key = clean_singleline_text(raw_key);
    let base = if cleaned_key.is_empty() {
        "导入字段".to_owned()
    } else if is_reserved_custom_key(&cleaned_key) {
        format!("导入 · {cleaned_key}")
    } else {
        cleaned_key
    };

    let name = allocate_unique_custom_key(fields, base);
    fields.push(ResolvedCustomField {
        name,
        value,
        protected,
    });
}

fn allocate_unique_custom_key(existing: &[ResolvedCustomField], base: String) -> String {
    let base_folded = base.to_lowercase();
    if !existing
        .iter()
        .any(|field| field.name.to_lowercase() == base_folded)
    {
        return base;
    }
    let mut suffix = 2_usize;
    loop {
        let candidate = format!("{base} ({suffix})");
        let folded = candidate.to_lowercase();
        if !existing
            .iter()
            .any(|field| field.name.to_lowercase() == folded)
        {
            return candidate;
        }
        suffix += 1;
    }
}

fn raw_value_as_scalar_text(raw_val: &RawValue) -> Option<Zeroizing<String>> {
    match raw_val {
        RawValue::Text(text) => Some(text.clone()),
        RawValue::GroupSegments(segs) => {
            let parts: Vec<String> = segs
                .iter()
                .map(|seg| clean_singleline_text(seg))
                .filter(|seg| !seg.is_empty())
                .collect();
            (!parts.is_empty()).then(|| Zeroizing::new(parts.join(" / ")))
        }
        RawValue::Tags(tags) => {
            let parts: Vec<String> = tags
                .iter()
                .map(|tag| clean_singleline_text(tag))
                .filter(|tag| !tag.is_empty())
                .collect();
            (!parts.is_empty()).then(|| Zeroizing::new(parts.join(", ")))
        }
        RawValue::NamedFields(fields) => {
            let mut joined = Zeroizing::new(String::new());
            for field in fields {
                if field.value.trim().is_empty() {
                    continue;
                }
                if !joined.is_empty() {
                    joined.push('\n');
                }
                let key = clean_singleline_text(&field.key);
                if !key.is_empty() {
                    joined.push_str(&key);
                    joined.push_str(": ");
                }
                joined.push_str(field.value.trim());
            }
            (!joined.is_empty()).then_some(joined)
        }
        RawValue::Passkeys(_) | RawValue::Attachments(_) => None,
    }
}

fn clean_singleline_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_space = false;
    for ch in raw.chars() {
        let mapped = if ch.is_control() { ' ' } else { ch };
        if mapped == ' ' && ch.is_control() {
            if !prev_space && !out.is_empty() {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(mapped);
            prev_space = mapped == ' ';
        }
    }
    out.trim().to_owned()
}

fn normalize_xml_multiline(raw: &str) -> Zeroizing<String> {
    let mut out = Zeroizing::new(String::with_capacity(raw.len()));
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                let _ = chars.next();
            }
            out.push('\n');
        } else if ch == '\n' || ch == '\t' || !ch.is_control() {
            out.push(ch);
        }
    }
    out
}

fn clean_multiline_note(raw: &str) -> Zeroizing<String> {
    let normalized = normalize_xml_multiline(raw);
    let trimmed_end = normalized.trim_end_matches('\n');
    if trimmed_end.trim().is_empty() {
        Zeroizing::new(String::new())
    } else {
        Zeroizing::new(trimmed_end.to_owned())
    }
}

fn clean_custom_value(raw: &str, protected: bool) -> Zeroizing<String> {
    if raw.trim().is_empty() {
        return Zeroizing::new(String::new());
    }
    if protected {
        Zeroizing::new(raw.trim().to_owned())
    } else {
        let normalized = normalize_xml_multiline(raw);
        Zeroizing::new(normalized.trim().to_owned())
    }
}

fn merge_note_contributions(parts: Vec<NoteContribution>) -> Zeroizing<String> {
    if parts.is_empty() {
        return Zeroizing::new(String::new());
    }
    if parts.len() == 1 && !parts[0].is_named_field {
        return parts[0].value.clone();
    }
    let mut out = Zeroizing::new(String::new());
    for (idx, part) in parts.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let omit_label = idx == 0 && !part.is_named_field && part.is_native_notes_slot;
        if !omit_label && !part.label.is_empty() {
            out.push_str(&part.label);
            out.push_str(": ");
        }
        out.push_str(part.value.as_str());
    }
    out
}

fn push_split_tags(tags: &mut Vec<String>, raw: &str) {
    for candidate in raw.split([';', ',', '\t']) {
        let cleaned = clean_singleline_text(candidate);
        if !cleaned.is_empty() && !tags.iter().any(|existing| existing == &cleaned) {
            tags.push(cleaned);
        }
    }
}

fn is_resolved_entry_empty(entry: &ResolvedEntry) -> bool {
    entry.title.is_empty()
        && entry.username.is_empty()
        && entry.password.is_empty()
        && entry.url.is_empty()
        && entry.notes.is_empty()
        && entry.totp_uri.is_none()
        && entry.tags.is_empty()
        && entry.passkey.is_none()
        && entry.custom_fields.is_empty()
        && entry.attachments.is_empty()
}

fn compute_missing_field_labels(active_slots: &[(&SourceSlot, TargetSlot, String)]) -> Vec<String> {
    let primary: Vec<String> = [
        TargetSlot::Title,
        TargetSlot::Username,
        TargetSlot::Password,
    ]
    .into_iter()
    .filter(|candidate| {
        active_slots
            .iter()
            .any(|(_, target, _)| target == candidate)
    })
    .map(|target| target.display_name_zh().to_owned())
    .collect();
    if !primary.is_empty() {
        return primary;
    }

    TargetSlot::ALL
        .iter()
        .copied()
        .filter(|candidate| {
            candidate.is_content_bearing()
                && active_slots
                    .iter()
                    .any(|(_, target, _)| *target == *candidate)
        })
        .take(3)
        .map(|target| target.display_name_zh().to_owned())
        .collect()
}

fn insert_into_plan_tree(
    root_entries: &mut Vec<ResolvedEntry>,
    groups: &mut Vec<ResolvedGroup>,
    importable_groups: &mut usize,
    group_path: &[String],
    entry: ResolvedEntry,
) -> Result<(), TransferError> {
    if group_path.is_empty() {
        root_entries.push(entry);
        return Ok(());
    }
    if group_path.len() > MAX_IMPORT_DEPTH {
        return Err(TransferError::ResourceLimit);
    }
    let mut current_level = groups;
    for (depth, seg) in group_path.iter().enumerate() {
        let pos = if let Some(idx) = current_level.iter().position(|group| group.name == *seg) {
            idx
        } else {
            *importable_groups += 1;
            if *importable_groups > MAX_IMPORT_GROUPS {
                return Err(TransferError::TooManyItems);
            }
            current_level.push(ResolvedGroup {
                name: seg.clone(),
                entries: Vec::new(),
                groups: Vec::new(),
            });
            current_level.len() - 1
        };
        if depth + 1 == group_path.len() {
            current_level[pos].entries.push(entry);
            return Ok(());
        }
        current_level = &mut current_level[pos].groups;
    }
    Ok(())
}

fn collect_existing_fingerprints(db: &Database) -> HashSet<[u8; 32]> {
    let bin_id = bin(db);
    let mut set = HashSet::new();
    walk_non_bin_entries(&db.root(), bin_id, &mut |entry| {
        set.insert(fingerprint_existing_entry(&entry));
    });
    set
}

fn walk_non_bin_entries(
    group: &GroupRef<'_>,
    bin_id: Option<GroupId>,
    visit: &mut impl FnMut(EntryRef<'_>),
) {
    if Some(group.id()) == bin_id {
        return;
    }
    for entry in group.entries() {
        visit(entry);
    }
    for child in group.groups() {
        if Some(child.id()) != bin_id {
            walk_non_bin_entries(&child, bin_id, visit);
        }
    }
}

fn is_standard_or_internal_kdbx_key(key: &str) -> bool {
    key.eq_ignore_ascii_case(fields::TITLE)
        || key.eq_ignore_ascii_case(fields::USERNAME)
        || key.eq_ignore_ascii_case(fields::PASSWORD)
        || key.eq_ignore_ascii_case(fields::URL)
        || key.eq_ignore_ascii_case(fields::NOTES)
        || key.eq_ignore_ascii_case(fields::OTP)
        || key.eq_ignore_ascii_case("Keeva.Type")
        || is_passkey_field(key)
}

fn entry_field_ci<'a>(entry: &'a EntryRef<'_>, canonical_key: &str) -> Option<&'a str> {
    if let Some(val) = entry.get(canonical_key) {
        return Some(val);
    }
    entry
        .fields
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(canonical_key))
        .map(|(_, val)| val.as_str())
}

fn effective_fingerprint_template_key(
    template: Option<Template>,
    username: &str,
    password: &str,
    url: &str,
    totp: Option<&str>,
    has_passkey: bool,
    custom_fields: &[(&str, &str, bool)],
) -> &'static str {
    match template {
        Some(
            t @ (Template::BankCard
            | Template::Identity
            | Template::Server
            | Template::MarkdownNote),
        ) => t.key(),
        None | Some(Template::Login | Template::SecureNote) => {
            if username.is_empty()
                && password.is_empty()
                && url.is_empty()
                && totp.is_none()
                && !has_passkey
                && custom_fields.is_empty()
            {
                "note_only"
            } else {
                template.unwrap_or(Template::Login).key()
            }
        }
    }
}

fn fingerprint_existing_entry(entry: &EntryRef<'_>) -> [u8; 32] {
    let raw_template = Template::from_entry(entry);
    let title = entry_field_ci(entry, fields::TITLE).unwrap_or("").trim();
    let username = entry_field_ci(entry, fields::USERNAME).unwrap_or("").trim();
    let password = entry_field_ci(entry, fields::PASSWORD).unwrap_or("");
    let url = normalize_url_for_fingerprint(entry_field_ci(entry, fields::URL).unwrap_or(""));
    let notes = entry_field_ci(entry, fields::NOTES).unwrap_or("").trim();

    let normalized_totp = entry_field_ci(entry, fields::OTP)
        .map(str::trim)
        .filter(|raw| !raw.is_empty())
        .map(|raw| prepare_configuration(raw).unwrap_or_else(|| Zeroizing::new(raw.to_owned())));

    let passkey_pair = read_summary(entry).map(|summary| (summary.rp_id, summary.credential_id));

    let mut custom_fields: Vec<(&str, &str, bool)> = entry
        .fields
        .iter()
        .filter(|(key, val)| !is_standard_or_internal_kdbx_key(key) && !val.get().trim().is_empty())
        .map(|(key, val)| (key.as_str(), val.get().as_str(), val.is_protected()))
        .collect();
    custom_fields.sort_unstable();

    let template_key = effective_fingerprint_template_key(
        raw_template,
        username,
        password,
        url,
        normalized_totp.as_deref().map(String::as_str),
        passkey_pair.is_some(),
        &custom_fields,
    );

    let mut attachments: Vec<(&str, [u8; 32])> = entry
        .attachments_named()
        .map(|(name, att)| (name, Sha256::digest(att.data.get().as_slice()).into()))
        .collect();
    attachments.sort_unstable_by(|a, b| a.0.cmp(b.0).then_with(|| a.1.cmp(&b.1)));

    compute_entry_fingerprint(
        template_key,
        title,
        username,
        password,
        url,
        notes,
        normalized_totp.as_deref().map(String::as_str),
        passkey_pair
            .as_ref()
            .map(|(rp, cred)| (rp.as_str(), cred.as_str())),
        &custom_fields,
        &attachments,
    )
}

fn fingerprint_resolved_entry(entry: &ResolvedEntry) -> [u8; 32] {
    let title = entry.title.trim();
    let username = entry.username.trim();
    let password = entry.password.as_str();
    let url = normalize_url_for_fingerprint(&entry.url);
    let notes = entry.notes.trim();

    let normalized_totp = entry
        .totp_uri
        .as_deref()
        .map(String::as_str)
        .map(str::trim)
        .filter(|raw| !raw.is_empty());

    let passkey_pair = entry.passkey.as_ref().map(|pk| {
        let cred = if !pk.credential_id.is_empty() {
            URL_SAFE_NO_PAD.encode(&pk.credential_id)
        } else {
            pk.credential_id_b64.trim().trim_end_matches('=').to_owned()
        };
        (pk.rp_id.trim().to_ascii_lowercase(), cred)
    });

    let mut custom_fields: Vec<(&str, &str, bool)> = entry
        .custom_fields
        .iter()
        .filter(|cf| !is_standard_or_internal_kdbx_key(&cf.name) && !cf.value.trim().is_empty())
        .map(|cf| (cf.name.as_str(), cf.value.as_str(), cf.protected))
        .collect();
    custom_fields.sort_unstable();

    let template_key = effective_fingerprint_template_key(
        entry.template,
        username,
        password,
        url,
        normalized_totp,
        passkey_pair.is_some(),
        &custom_fields,
    );

    let mut attachments: Vec<(&str, [u8; 32])> = entry
        .attachments
        .iter()
        .map(|att| {
            (
                att.name.as_str(),
                Sha256::digest(att.bytes.as_slice()).into(),
            )
        })
        .collect();
    attachments.sort_unstable_by(|a, b| a.0.cmp(b.0).then_with(|| a.1.cmp(&b.1)));

    compute_entry_fingerprint(
        template_key,
        title,
        username,
        password,
        url,
        notes,
        normalized_totp,
        passkey_pair
            .as_ref()
            .map(|(rp, cred)| (rp.as_str(), cred.as_str())),
        &custom_fields,
        &attachments,
    )
}

fn normalize_url_for_fingerprint(url: &str) -> &str {
    url.trim().trim_end_matches('/')
}

#[allow(clippy::too_many_arguments)]
fn compute_entry_fingerprint(
    template_key: &str,
    title: &str,
    username: &str,
    password: &str,
    url: &str,
    notes: &str,
    totp: Option<&str>,
    passkey: Option<(&str, &str)>,
    custom_fields: &[(&str, &str, bool)],
    attachments: &[(&str, [u8; 32])],
) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hash_str(&mut hasher, template_key);
    hash_str(&mut hasher, title);
    hash_str(&mut hasher, username);
    hash_str(&mut hasher, password);
    hash_str(&mut hasher, url);
    hash_str(&mut hasher, notes);
    match totp {
        Some(uri) => {
            hasher.update([1_u8]);
            hash_str(&mut hasher, uri);
        }
        None => hasher.update([0_u8]),
    }
    match passkey {
        Some((rp_id, credential_id)) => {
            hasher.update([1_u8]);
            hash_str(&mut hasher, rp_id);
            hash_str(&mut hasher, credential_id);
        }
        None => hasher.update([0_u8]),
    }
    hasher.update((custom_fields.len() as u64).to_le_bytes());
    for &(key, value, is_protected) in custom_fields {
        hash_str(&mut hasher, key);
        hash_str(&mut hasher, value);
        hasher.update([u8::from(is_protected)]);
    }
    hasher.update((attachments.len() as u64).to_le_bytes());
    for &(name, ref digest) in attachments {
        hash_str(&mut hasher, name);
        hasher.update(digest);
    }
    hasher.finalize().into()
}

fn hash_str(hasher: &mut Sha256, value: &str) {
    hasher.update((value.len() as u64).to_le_bytes());
    hasher.update(value.as_bytes());
}

#[derive(Default)]
struct PlanFootprint {
    entries: usize,
    groups: usize,
    attachments: usize,
    attachment_bytes: usize,
}

fn validate_group_name(raw: &str) -> Result<&str, WriteError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_GROUP_NAME_BYTES
        || trimmed.chars().any(char::is_control)
    {
        return Err(WriteError::Edit);
    }
    Ok(trimmed)
}

fn measure_entries_footprint(
    entries: &[ResolvedEntry],
    footprint: &mut PlanFootprint,
) -> Result<(), WriteError> {
    footprint.entries = footprint
        .entries
        .checked_add(entries.len())
        .ok_or(WriteError::ResourceLimit)?;
    for entry in entries {
        footprint.attachments = footprint
            .attachments
            .checked_add(entry.attachments.len())
            .ok_or(WriteError::ResourceLimit)?;
        for att in &entry.attachments {
            footprint.attachment_bytes = footprint
                .attachment_bytes
                .checked_add(att.bytes.len())
                .ok_or(WriteError::ResourceLimit)?;
        }
    }
    Ok(())
}

fn measure_and_validate_groups(
    groups: &[ResolvedGroup],
    depth: usize,
    footprint: &mut PlanFootprint,
) -> Result<(), WriteError> {
    if !groups.is_empty() && depth > MAX_IMPORT_DEPTH {
        return Err(WriteError::ResourceLimit);
    }
    for group in groups {
        validate_group_name(&group.name)?;
        footprint.groups = footprint
            .groups
            .checked_add(1)
            .ok_or(WriteError::ResourceLimit)?;
        measure_entries_footprint(&group.entries, footprint)?;
        measure_and_validate_groups(&group.groups, depth + 1, footprint)?;
    }
    Ok(())
}

fn count_missing_hierarchy_groups(
    existing_parent: Option<GroupRef<'_>>,
    bin_id: Option<GroupId>,
    planned_groups: &[ResolvedGroup],
) -> Result<usize, WriteError> {
    let mut created = 0_usize;
    for sub in planned_groups {
        let trimmed = sub.name.trim();
        let matched = existing_parent.as_ref().and_then(|parent| {
            parent
                .groups()
                .find(|child| Some(child.id()) != bin_id && child.name == trimmed)
        });
        if matched.is_none() {
            created = created.checked_add(1).ok_or(WriteError::ResourceLimit)?;
        }
        let child_created = count_missing_hierarchy_groups(matched, bin_id, &sub.groups)?;
        created = created
            .checked_add(child_created)
            .ok_or(WriteError::ResourceLimit)?;
    }
    Ok(created)
}

pub(crate) fn apply_resolved_import(
    plan: &ResolvedImportPlan,
    db: &mut Database,
) -> Result<ImportAppliedSummary, WriteError> {
    check_database_limits(db).map_err(|_| WriteError::ResourceLimit)?;

    let mut footprint = PlanFootprint::default();
    measure_entries_footprint(&plan.root_entries, &mut footprint)?;
    measure_and_validate_groups(&plan.groups, 1, &mut footprint)?;

    let bin_id = bin(db);
    let prospective_new_groups = match &plan.destination {
        ImportDestination::NewGroup { name } => {
            validate_group_name(name)?;
            footprint
                .groups
                .checked_add(1)
                .ok_or(WriteError::ResourceLimit)?
        }
        ImportDestination::ExistingHierarchy => {
            count_missing_hierarchy_groups(Some(db.root()), bin_id, &plan.groups)?
        }
    };

    let total_entries = db
        .num_entries()
        .checked_add(footprint.entries)
        .ok_or(WriteError::ResourceLimit)?;
    let total_groups = db
        .num_groups()
        .checked_add(prospective_new_groups)
        .ok_or(WriteError::ResourceLimit)?;
    let total_binaries = db
        .num_attachments()
        .checked_add(footprint.attachments)
        .ok_or(WriteError::ResourceLimit)?;
    let existing_binary_bytes = db
        .iter_all_attachments()
        .try_fold(0_usize, |acc, att| acc.checked_add(att.data.len()))
        .ok_or(WriteError::ResourceLimit)?;
    let total_binary_bytes = existing_binary_bytes
        .checked_add(footprint.attachment_bytes)
        .ok_or(WriteError::ResourceLimit)?;

    if total_entries > MAX_ENTRIES
        || total_groups > MAX_GROUPS
        || total_binaries > MAX_BINARIES
        || total_binary_bytes > MAX_BINARY_BYTES
    {
        return Err(WriteError::ResourceLimit);
    }

    let summary = match &plan.destination {
        ImportDestination::NewGroup { name } => {
            let trimmed = validate_group_name(name)?.to_owned();
            let group_id = {
                let mut root = db.root_mut();
                let mut new_group = root.add_group();
                new_group.name = trimmed.clone();
                new_group.id()
            };
            insert_entries_under_group(db, group_id, &plan.root_entries)?;
            let created_subgroups = insert_new_subgroups(db, group_id, &plan.groups)?;
            ImportAppliedSummary {
                target_group_id: group_id.uuid().to_string(),
                target_group_name: trimmed,
                imported_entries: footprint.entries,
                imported_groups: created_subgroups + 1,
            }
        }
        ImportDestination::ExistingHierarchy => {
            let root_id = db.root().id();
            insert_entries_under_group(db, root_id, &plan.root_entries)?;
            let created_groups = merge_subgroups_into_existing(db, root_id, bin_id, &plan.groups)?;
            ImportAppliedSummary {
                target_group_id: root_id.uuid().to_string(),
                target_group_name: String::new(),
                imported_entries: footprint.entries,
                imported_groups: created_groups,
            }
        }
    };

    check_database_limits(db).map_err(|_| WriteError::ResourceLimit)?;
    Ok(summary)
}

fn insert_new_subgroups(
    db: &mut Database,
    parent_id: GroupId,
    groups: &[ResolvedGroup],
) -> Result<usize, WriteError> {
    let mut created = 0_usize;
    for sub in groups {
        let child_id = {
            let mut parent = db.group_mut(parent_id).ok_or(WriteError::Edit)?;
            let mut child = parent.add_group();
            child.name = sub.name.trim().to_owned();
            child.id()
        };
        created += 1;
        insert_entries_under_group(db, child_id, &sub.entries)?;
        created += insert_new_subgroups(db, child_id, &sub.groups)?;
    }
    Ok(created)
}

fn merge_subgroups_into_existing(
    db: &mut Database,
    parent_id: GroupId,
    bin_id: Option<GroupId>,
    groups: &[ResolvedGroup],
) -> Result<usize, WriteError> {
    let mut created = 0_usize;
    for sub in groups {
        let trimmed = sub.name.trim();
        let existing_id = db.group(parent_id).and_then(|parent| {
            parent
                .groups()
                .find(|child| Some(child.id()) != bin_id && child.name == trimmed)
                .map(|child| child.id())
        });
        let child_id = if let Some(id) = existing_id {
            id
        } else {
            created += 1;
            let mut parent = db.group_mut(parent_id).ok_or(WriteError::Edit)?;
            let mut child = parent.add_group();
            child.name = trimmed.to_owned();
            child.id()
        };
        insert_entries_under_group(db, child_id, &sub.entries)?;
        created += merge_subgroups_into_existing(db, child_id, bin_id, &sub.groups)?;
    }
    Ok(created)
}

fn insert_entries_under_group(
    db: &mut Database,
    group_id: GroupId,
    entries: &[ResolvedEntry],
) -> Result<(), WriteError> {
    let mut group = db.group_mut(group_id).ok_or(WriteError::Edit)?;
    for item in entries {
        let mut entry = group.add_entry();
        entry.set_unprotected(fields::TITLE, item.title.as_str());
        if !item.username.is_empty() {
            entry.set_unprotected(fields::USERNAME, item.username.as_str());
        }
        if !item.password.is_empty() {
            entry.set_protected(fields::PASSWORD, item.password.as_str());
        }
        if !item.url.is_empty() {
            entry.set_unprotected(fields::URL, item.url.as_str());
        }
        if !item.notes.is_empty() {
            entry.set_unprotected(fields::NOTES, item.notes.as_str());
        }
        if let Some(uri) = &item.totp_uri
            && !uri.is_empty()
        {
            entry.set_protected(fields::OTP, uri.as_str());
        }
        entry.set_unprotected("Keeva.Type", item.template.unwrap_or(Template::Login).key());
        if let Some(pk) = &item.passkey {
            write_record(&mut entry, pk);
        }
        for cf in &item.custom_fields {
            if cf.protected {
                entry.set_protected(cf.name.as_str(), cf.value.as_str());
            } else {
                entry.set_unprotected(cf.name.as_str(), cf.value.as_str());
            }
        }
        entry.tags = item.tags.clone();
        for att in &item.attachments {
            entry.add_attachment(att.name.clone(), Value::protected(att.bytes.to_vec()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        kdbx::writer::CertifiedSource,
        passkey::crypto::generate_p256_keypair,
        transfer::types::{SourceKind, UnimportableReason},
    };
    use keepass::{
        DatabaseKey,
        config::{DatabaseVersion, KdfConfig},
    };

    fn fast_db() -> Database {
        let mut db = Database::new();
        db.config.version = DatabaseVersion::KDB4(1);
        db.config.kdf_config = KdfConfig::Aes { rounds: 10 };
        db
    }

    fn scalar_slot(
        id: u16,
        name: &str,
        col: Option<usize>,
        default_target: TargetSlot,
    ) -> SourceSlot {
        SourceSlot {
            id: SlotId(id),
            source_name: name.to_owned(),
            column_index: col,
            raw_sample: Some(Zeroizing::new(format!("sample-{name}"))),
            source_secret: default_target.is_secret_target(),
            default_target,
            allowed_targets: TargetSlot::SCALAR_TARGETS.to_vec(),
            unimportable: None,
        }
    }

    fn bundle_slot(id: u16, name: &str, default_target: TargetSlot) -> SourceSlot {
        SourceSlot {
            id: SlotId(id),
            source_name: name.to_owned(),
            column_index: None,
            raw_sample: Some(Zeroizing::new("bundle-sample".to_owned())),
            source_secret: default_target.is_secret_target(),
            default_target,
            allowed_targets: vec![
                default_target,
                TargetSlot::Notes,
                TargetSlot::CustomPlain,
                TargetSlot::CustomProtected,
                TargetSlot::Ignore,
            ],
            unimportable: None,
        }
    }

    fn text_val(s: &str) -> RawValue {
        RawValue::Text(Zeroizing::new(s.to_owned()))
    }

    fn default_options() -> ImportOptions {
        ImportOptions {
            csv_has_header: true,
            destination: ImportDestination::NewGroup {
                name: "导入 · 2026-04-17".to_owned(),
            },
            skip_exact_duplicates: true,
        }
    }

    fn synthetic_passkey(rp_id: &str, username: &str, cred_byte: u8) -> PasskeyRecord {
        let kp = generate_p256_keypair().expect("synthetic p256 key");
        let cred = vec![cred_byte; 16];
        let handle = vec![cred_byte ^ 0x55; 16];
        PasskeyRecord {
            credential_id_b64: URL_SAFE_NO_PAD.encode(&cred),
            credential_id: cred,
            rp_id: rp_id.to_owned(),
            user_handle_b64: URL_SAFE_NO_PAD.encode(&handle),
            user_handle: handle,
            username: username.to_owned(),
            user_display_name: Some("Synthetic User".to_owned()),
            private_key_pem: kp.private_key_pem,
        }
    }

    #[test]
    fn single_value_slot_mutual_exclusion_vs_multi_slot_targets() {
        let slots = vec![
            scalar_slot(0, "title", Some(1), TargetSlot::Title),
            scalar_slot(1, "alt_title", Some(2), TargetSlot::CustomPlain),
            scalar_slot(2, "notes", Some(3), TargetSlot::Notes),
            scalar_slot(3, "comment", Some(4), TargetSlot::CustomPlain),
            SourceSlot {
                id: SlotId(4),
                source_name: "passkey_placeholder".to_owned(),
                column_index: None,
                raw_sample: None,
                source_secret: false,
                default_target: TargetSlot::Ignore,
                allowed_targets: Vec::new(),
                unimportable: Some(UnimportableReason::PasskeyMissingPrivateKey { count: 2 }),
            },
        ];

        let mut mappings = default_slot_mappings(&slots);
        assert_eq!(mappings.len(), 4);
        assert!(!is_mapping_modified(&slots, &mappings));
        assert!(!apply_slot_target(
            &mut mappings,
            SlotId(99),
            TargetSlot::Title
        ));

        assert!(apply_slot_target(
            &mut mappings,
            SlotId(1),
            TargetSlot::Title
        ));
        assert_eq!(mappings[0], (SlotId(0), TargetSlot::Ignore));
        assert_eq!(mappings[1], (SlotId(1), TargetSlot::Title));
        assert!(is_mapping_modified(&slots, &mappings));

        assert!(apply_slot_target(
            &mut mappings,
            SlotId(3),
            TargetSlot::Notes
        ));
        assert_eq!(mappings[2], (SlotId(2), TargetSlot::Notes));
        assert_eq!(mappings[3], (SlotId(3), TargetSlot::Notes));

        let source = RawImportSource {
            kind: SourceKind::Csv {
                delimiter: b',',
                has_header: true,
            },
            slots,
            records: vec![RawRecord {
                record_label: "第 2 行".to_owned(),
                template_hint: None,
                values: vec![
                    (SlotId(0), text_val("Old Title")),
                    (SlotId(1), text_val("Chosen Title")),
                    (SlotId(2), text_val("Primary note\r\n")),
                    (SlotId(3), text_val("Secondary detail")),
                ],
            }],
            csv_table: None,
        };

        let db = fast_db();
        let (preview, plan) = build_import_preview(
            "items.csv",
            &source,
            &mappings,
            &default_options(),
            "导入 · 2026-04-17",
            &db,
        )
        .expect("preview");

        assert!(preview.mapping_modified);
        assert_eq!(
            preview.slots[4].sample.as_deref(),
            Some("原文件不含私钥 · 2 条")
        );
        assert!(preview.slots[4].allowed_targets.is_empty());
        assert_eq!(plan.importable_entries, 1);
        assert_eq!(plan.root_entries[0].title, "Chosen Title");
        assert_eq!(
            plan.root_entries[0].notes.as_str(),
            "Primary note\ncomment: Secondary detail"
        );
    }

    #[test]
    fn unescape_csv_group_path_decodes_escaped_slashes_and_backslashes() {
        assert_eq!(
            unescape_csv_group_path("Work/CI\\/CD"),
            vec!["Work".to_owned(), "CI/CD".to_owned()]
        );
        assert_eq!(
            unescape_csv_group_path("A\\\\/B"),
            vec!["A\\".to_owned(), "B".to_owned()]
        );
        assert_eq!(
            unescape_csv_group_path(" / Top / Sub\\/Group / "),
            vec!["Top".to_owned(), "Sub/Group".to_owned()]
        );
        assert!(unescape_csv_group_path(" / / ").is_empty());
    }

    #[test]
    fn group_segments_preserve_literal_slashes_and_enforce_max_depth() {
        let slots = vec![
            scalar_slot(0, "folder", None, TargetSlot::GroupPath),
            scalar_slot(1, "title", None, TargetSlot::Title),
        ];
        let mappings = default_slot_mappings(&slots);
        let deep: Vec<String> = (0..=MAX_IMPORT_DEPTH).map(|i| format!("g{i}")).collect();
        let too_deep = RawImportSource {
            kind: SourceKind::BitwardenJson,
            slots: slots.clone(),
            records: vec![RawRecord {
                record_label: "第 1 项".to_owned(),
                template_hint: None,
                values: vec![
                    (SlotId(0), RawValue::GroupSegments(deep)),
                    (SlotId(1), text_val("Item")),
                ],
            }],
            csv_table: None,
        };
        assert_eq!(
            build_import_preview(
                "bw.json",
                &too_deep,
                &mappings,
                &default_options(),
                "导入 · 2026-04-17",
                &fast_db()
            ),
            Err(TransferError::ResourceLimit)
        );

        let literal_slash = RawImportSource {
            kind: SourceKind::BitwardenJson,
            slots,
            records: vec![RawRecord {
                record_label: "第 1 项".to_owned(),
                template_hint: None,
                values: vec![
                    (
                        SlotId(0),
                        RawValue::GroupSegments(vec!["R&D/Infra".to_owned()]),
                    ),
                    (SlotId(1), text_val("Vault Item")),
                ],
            }],
            csv_table: None,
        };
        let (_, plan) = build_import_preview(
            "bw.json",
            &literal_slash,
            &mappings,
            &default_options(),
            "导入 · 2026-04-17",
            &fast_db(),
        )
        .expect("literal slash group segment");
        assert_eq!(plan.groups.len(), 1);
        assert_eq!(plan.groups[0].name, "R&D/Infra");
        assert!(plan.groups[0].groups.is_empty());
    }

    #[test]
    fn reserved_key_avoidance_rewrites_reserved_and_duplicate_custom_keys() {
        let slots = vec![
            scalar_slot(0, "main_title", Some(1), TargetSlot::Title),
            scalar_slot(1, "Title", Some(2), TargetSlot::CustomPlain),
            scalar_slot(2, "Password", Some(3), TargetSlot::CustomProtected),
            scalar_slot(3, "otp", Some(4), TargetSlot::CustomPlain),
            scalar_slot(4, "Keeva.Type", Some(5), TargetSlot::CustomPlain),
            scalar_slot(
                5,
                "KPEX_PASSKEY_PRIVATE_KEY_PEM",
                Some(6),
                TargetSlot::CustomProtected,
            ),
            scalar_slot(6, "CardNumber", Some(7), TargetSlot::CustomProtected),
            scalar_slot(7, "Phone", Some(8), TargetSlot::CustomPlain),
            scalar_slot(8, "phone", Some(9), TargetSlot::CustomPlain),
            scalar_slot(9, "", Some(10), TargetSlot::CustomPlain),
        ];
        let mappings = default_slot_mappings(&slots);
        let source = RawImportSource {
            kind: SourceKind::BitwardenJson,
            slots,
            records: vec![RawRecord {
                record_label: "第 1 项".to_owned(),
                template_hint: None,
                values: vec![
                    (SlotId(0), text_val("Real Title")),
                    (SlotId(1), text_val("Legacy Title")),
                    (SlotId(2), text_val("synthetic-second-pw")),
                    (SlotId(3), text_val("raw-otp-note")),
                    (SlotId(4), text_val("injected-type")),
                    (SlotId(5), text_val("injected-pem")),
                    (SlotId(6), text_val("0000")),
                    (SlotId(7), text_val("111")),
                    (SlotId(8), text_val("222")),
                    (SlotId(9), text_val("unnamed")),
                ],
            }],
            csv_table: None,
        };

        let (_, plan) = build_import_preview(
            "bw.json",
            &source,
            &mappings,
            &default_options(),
            "导入 · 2026-04-17",
            &fast_db(),
        )
        .expect("reserved avoidance preview");
        let entry = &plan.root_entries[0];
        let names_and_prot: Vec<(&str, bool)> = entry
            .custom_fields
            .iter()
            .map(|cf| (cf.name.as_str(), cf.protected))
            .collect();
        assert_eq!(
            names_and_prot,
            vec![
                ("导入 · Title", false),
                ("导入 · Password", true),
                ("导入 · otp", false),
                ("导入 · Keeva.Type", false),
                ("导入 · KPEX_PASSKEY_PRIVATE_KEY_PEM", true),
                ("导入 · CardNumber", true),
                ("Phone", false),
                ("phone (2)", false),
                ("导入字段", false),
            ]
        );
    }

    #[test]
    fn invalid_totp_is_ignored_with_field_anomaly_and_empty_record_is_skipped() {
        let slots = vec![
            scalar_slot(0, "title", Some(1), TargetSlot::Title),
            scalar_slot(1, "username", Some(2), TargetSlot::Username),
            scalar_slot(2, "password", Some(3), TargetSlot::Password),
            scalar_slot(3, "url", Some(4), TargetSlot::Url),
            scalar_slot(4, "totp", Some(5), TargetSlot::Totp),
        ];
        let mappings = default_slot_mappings(&slots);
        let source = RawImportSource {
            kind: SourceKind::Csv {
                delimiter: b',',
                has_header: true,
            },
            slots,
            records: vec![
                RawRecord {
                    record_label: "第 19 行".to_owned(),
                    template_hint: None,
                    values: vec![
                        (SlotId(0), text_val("  ")),
                        (SlotId(1), text_val("")),
                        (SlotId(2), text_val("   ")),
                    ],
                },
                RawRecord {
                    record_label: "第 27 行".to_owned(),
                    template_hint: None,
                    values: vec![
                        (SlotId(0), text_val("GitHub")),
                        (SlotId(1), text_val("alice")),
                        (SlotId(2), text_val(" padded-synthetic-pw ")),
                        (SlotId(4), text_val("not-a-valid-totp!!!")),
                    ],
                },
            ],
            csv_table: None,
        };

        let (preview, plan) = build_import_preview(
            "import.csv",
            &source,
            &mappings,
            &default_options(),
            "导入 · 2026-04-17",
            &fast_db(),
        )
        .expect("anomalies preview");

        assert_eq!(preview.importable_entries, 1);
        assert_eq!(plan.root_entries[0].title, "GitHub");
        assert_eq!(
            plan.root_entries[0].password.as_str(),
            " padded-synthetic-pw "
        );
        assert!(plan.root_entries[0].totp_uri.is_none());
        assert_eq!(preview.anomalies.len(), 2);
        assert_eq!(
            preview.anomalies[0].format_zh(),
            "第 19 行 · 「标题」「用户名」「密码」均为空，已跳过"
        );
        assert_eq!(
            preview.anomalies[1].format_zh(),
            "第 27 行 · 「二次验证码」格式无效，已忽略该字段"
        );
    }

    #[test]
    fn no_fields_selected_triggers_when_only_ignore_or_group_path_are_mapped() {
        let slots = vec![
            scalar_slot(0, "group", Some(1), TargetSlot::GroupPath),
            scalar_slot(1, "title", Some(2), TargetSlot::Title),
        ];
        let mappings = vec![
            (SlotId(0), TargetSlot::GroupPath),
            (SlotId(1), TargetSlot::Ignore),
        ];
        let source = RawImportSource {
            kind: SourceKind::Csv {
                delimiter: b',',
                has_header: true,
            },
            slots,
            records: vec![RawRecord {
                record_label: "第 2 行".to_owned(),
                template_hint: None,
                values: vec![
                    (SlotId(0), text_val("Work")),
                    (SlotId(1), text_val("Ignored Title")),
                ],
            }],
            csv_table: None,
        };

        let (preview, plan) = build_import_preview(
            "only_group.csv",
            &source,
            &mappings,
            &default_options(),
            "导入 · 2026-04-17",
            &fast_db(),
        )
        .expect("no fields selected");
        assert!(preview.no_fields_selected);
        assert!(plan.no_fields_selected);
        assert_eq!(preview.importable_entries, 0);
        assert!(preview.anomalies.is_empty());
    }

    #[test]
    fn exact_duplicate_detection_matches_active_vault_ignores_recycle_bin_and_toggles() {
        let mut db = fast_db();
        let bin_uuid = {
            let mut root = db.root_mut();
            let mut work = root.add_group();
            work.name = "Work".to_owned();
            let mut existing = work.add_entry();
            existing.set_unprotected(fields::TITLE, "Acme");
            existing.set_unprotected(fields::USERNAME, "alice");
            existing.set_protected(fields::PASSWORD, "synthetic-secret-1");
            existing.set_unprotected(fields::URL, "https://acme.example.com/");
            existing.set_protected(fields::OTP, "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");

            let mut trash = root.add_group();
            trash.name = "Recycle Bin".to_owned();
            let mut recycled = trash.add_entry();
            recycled.set_unprotected(fields::TITLE, "RecycledService");
            recycled.set_unprotected(fields::USERNAME, "bob");
            recycled.set_protected(fields::PASSWORD, "synthetic-recycled-pw");
            trash.id().uuid()
        };
        db.meta.recyclebin_uuid = Some(bin_uuid);

        let slots = vec![
            scalar_slot(0, "title", Some(1), TargetSlot::Title),
            scalar_slot(1, "username", Some(2), TargetSlot::Username),
            scalar_slot(2, "password", Some(3), TargetSlot::Password),
            scalar_slot(3, "url", Some(4), TargetSlot::Url),
            scalar_slot(4, "totp", Some(5), TargetSlot::Totp),
        ];
        let mappings = default_slot_mappings(&slots);
        let source = RawImportSource {
            kind: SourceKind::Csv {
                delimiter: b',',
                has_header: true,
            },
            slots,
            records: vec![
                RawRecord {
                    record_label: "第 2 行".to_owned(),
                    template_hint: None,
                    values: vec![
                        (SlotId(0), text_val("Acme")),
                        (SlotId(1), text_val("alice")),
                        (SlotId(2), text_val("synthetic-secret-1")),
                        (SlotId(3), text_val("https://acme.example.com")),
                        (
                            SlotId(4),
                            text_val(
                                "otpauth://totp/Keeva?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ",
                            ),
                        ),
                    ],
                },
                RawRecord {
                    record_label: "第 3 行".to_owned(),
                    template_hint: None,
                    values: vec![
                        (SlotId(0), text_val("Acme")),
                        (SlotId(1), text_val("alice")),
                        (SlotId(2), text_val("synthetic-secret-DIFFERENT")),
                        (SlotId(3), text_val("https://acme.example.com")),
                    ],
                },
                RawRecord {
                    record_label: "第 4 行".to_owned(),
                    template_hint: None,
                    values: vec![
                        (SlotId(0), text_val("RecycledService")),
                        (SlotId(1), text_val("bob")),
                        (SlotId(2), text_val("synthetic-recycled-pw")),
                    ],
                },
                RawRecord {
                    record_label: "第 5 行".to_owned(),
                    template_hint: None,
                    values: vec![
                        (SlotId(0), text_val("RecycledService")),
                        (SlotId(1), text_val("bob")),
                        (SlotId(2), text_val("synthetic-recycled-pw")),
                    ],
                },
            ],
            csv_table: None,
        };

        let mut opts = default_options();
        opts.skip_exact_duplicates = true;
        let (preview_skip, plan_skip) = build_import_preview(
            "dup.csv",
            &source,
            &mappings,
            &opts,
            "导入 · 2026-04-17",
            &db,
        )
        .expect("skip duplicates");
        assert_eq!(preview_skip.duplicate_count, 2);
        assert_eq!(preview_skip.importable_entries, 2);
        assert_eq!(plan_skip.root_entries.len(), 2);

        opts.skip_exact_duplicates = false;
        let (preview_keep, plan_keep) = build_import_preview(
            "dup.csv",
            &source,
            &mappings,
            &opts,
            "导入 · 2026-04-17",
            &db,
        )
        .expect("keep duplicates");
        assert_eq!(preview_keep.duplicate_count, 2);
        assert_eq!(preview_keep.importable_entries, 4);
        assert_eq!(plan_keep.root_entries.len(), 4);
    }

    #[test]
    fn apply_resolved_import_supports_all_templates_passkeys_attachments_and_certified_kdbx4() {
        use sha2::{Digest, Sha256};

        let slots = vec![
            scalar_slot(0, "group", None, TargetSlot::GroupPath),
            scalar_slot(1, "title", None, TargetSlot::Title),
            scalar_slot(2, "username", None, TargetSlot::Username),
            scalar_slot(3, "password", None, TargetSlot::Password),
            scalar_slot(4, "notes", None, TargetSlot::Notes),
            scalar_slot(5, "tags", None, TargetSlot::Tags),
            bundle_slot(6, "card", TargetSlot::BankCardFields),
            bundle_slot(7, "identity", TargetSlot::IdentityFields),
            bundle_slot(8, "server", TargetSlot::ServerFields),
            SourceSlot {
                id: SlotId(9),
                source_name: "passkeys".to_owned(),
                column_index: None,
                raw_sample: None,
                source_secret: true,
                default_target: TargetSlot::PasskeyBundle,
                allowed_targets: vec![TargetSlot::PasskeyBundle, TargetSlot::Ignore],
                unimportable: None,
            },
            SourceSlot {
                id: SlotId(10),
                source_name: "attachments".to_owned(),
                column_index: None,
                raw_sample: None,
                source_secret: false,
                default_target: TargetSlot::AttachmentBundle,
                allowed_targets: vec![TargetSlot::AttachmentBundle, TargetSlot::Ignore],
                unimportable: None,
            },
        ];
        let mappings = default_slot_mappings(&slots);

        let pk1 = synthetic_passkey("github.com", "alice", 0x10);
        let pk2 = synthetic_passkey("github.com", "alice-alt", 0x20);
        let mut invalid_pk = pk1.clone();
        invalid_pk.private_key_pem = Zeroizing::new("not-a-pem".to_owned());

        let source = RawImportSource {
            kind: SourceKind::OnePassword1Pux,
            slots,
            records: vec![
                RawRecord {
                    record_label: "Login+Passkeys".to_owned(),
                    template_hint: Some(Template::Login),
                    values: vec![
                        (
                            SlotId(0),
                            RawValue::GroupSegments(vec!["Engineering".to_owned()]),
                        ),
                        (SlotId(1), text_val("GitHub")),
                        (SlotId(2), text_val("alice")),
                        (SlotId(3), text_val("synthetic-gh-pass")),
                        (
                            SlotId(5),
                            RawValue::Tags(vec!["dev".to_owned(), "已归档".to_owned()]),
                        ),
                        (SlotId(9), RawValue::Passkeys(vec![pk1, invalid_pk, pk2])),
                        (
                            SlotId(10),
                            RawValue::Attachments(vec![
                                RawAttachment {
                                    name: String::new(),
                                    bytes: Zeroizing::new(vec![1, 2, 3]),
                                },
                                RawAttachment {
                                    name: String::new(),
                                    bytes: Zeroizing::new(vec![4, 5, 6]),
                                },
                            ]),
                        ),
                    ],
                },
                RawRecord {
                    record_label: "Note".to_owned(),
                    template_hint: Some(Template::SecureNote),
                    values: vec![
                        (SlotId(1), text_val("Recovery Plan")),
                        (SlotId(4), text_val("Step 1\r\nStep 2")),
                    ],
                },
                RawRecord {
                    record_label: "Card".to_owned(),
                    template_hint: Some(Template::BankCard),
                    values: vec![
                        (
                            SlotId(0),
                            RawValue::GroupSegments(vec!["Finance".to_owned()]),
                        ),
                        (SlotId(1), text_val("Corporate Visa")),
                        (
                            SlotId(6),
                            RawValue::NamedFields(vec![
                                RawNamedField {
                                    key: "Cardholder".to_owned(),
                                    value: Zeroizing::new("Alice Smith".to_owned()),
                                    protected: false,
                                    template_kind: Some(TemplateFieldKind::Cardholder),
                                },
                                RawNamedField {
                                    key: "CardNumber".to_owned(),
                                    value: Zeroizing::new("4111222233334444".to_owned()),
                                    protected: false,
                                    template_kind: Some(TemplateFieldKind::CardNumber),
                                },
                                RawNamedField {
                                    key: "PIN".to_owned(),
                                    value: Zeroizing::new("9876".to_owned()),
                                    protected: true,
                                    template_kind: None,
                                },
                            ]),
                        ),
                    ],
                },
                RawRecord {
                    record_label: "Identity".to_owned(),
                    template_hint: Some(Template::Identity),
                    values: vec![
                        (SlotId(1), text_val("Passport")),
                        (
                            SlotId(7),
                            RawValue::NamedFields(vec![
                                RawNamedField {
                                    key: "FullName".to_owned(),
                                    value: Zeroizing::new("Alice Smith".to_owned()),
                                    protected: false,
                                    template_kind: Some(TemplateFieldKind::FullName),
                                },
                                RawNamedField {
                                    key: "IdNumber".to_owned(),
                                    value: Zeroizing::new("SYNTHETIC-ID-001".to_owned()),
                                    protected: true,
                                    template_kind: Some(TemplateFieldKind::IdNumber),
                                },
                            ]),
                        ),
                    ],
                },
                RawRecord {
                    record_label: "Server".to_owned(),
                    template_hint: Some(Template::Server),
                    values: vec![
                        (
                            SlotId(0),
                            RawValue::GroupSegments(vec!["Recycle Bin".to_owned()]),
                        ),
                        (SlotId(1), text_val("Prod Bastion")),
                        (
                            SlotId(8),
                            RawValue::NamedFields(vec![
                                RawNamedField {
                                    key: "Host".to_owned(),
                                    value: Zeroizing::new("10.20.30.40".to_owned()),
                                    protected: false,
                                    template_kind: Some(TemplateFieldKind::Host),
                                },
                                RawNamedField {
                                    key: "Port".to_owned(),
                                    value: Zeroizing::new("22".to_owned()),
                                    protected: false,
                                    template_kind: Some(TemplateFieldKind::Port),
                                },
                                RawNamedField {
                                    key: "PrivateKey".to_owned(),
                                    value: Zeroizing::new("synthetic-ssh-key".to_owned()),
                                    protected: true,
                                    template_kind: Some(TemplateFieldKind::PrivateKey),
                                },
                            ]),
                        ),
                    ],
                },
            ],
            csv_table: None,
        };

        let mut base_db = fast_db();
        let bin_id = {
            let mut root = base_db.root_mut();
            let mut eng = root.add_group();
            eng.name = "Engineering".to_owned();
            eng.add_entry()
                .set_unprotected(fields::TITLE, "Preexisting");

            let mut trash = root.add_group();
            trash.name = "Recycle Bin".to_owned();
            trash.id()
        };
        base_db.meta.recyclebin_uuid = Some(bin_id.uuid());

        let (preview_new, plan_new) = build_import_preview(
            "vault.1pux",
            &source,
            &mappings,
            &default_options(),
            "导入 · 2026-04-17",
            &base_db,
        )
        .expect("new group preview");

        assert_eq!(preview_new.importable_entries, 6);
        assert_eq!(preview_new.importable_attachments, 2);
        assert_eq!(preview_new.anomalies.len(), 1);
        assert_eq!(
            preview_new.anomalies[0].format_zh(),
            "Login+Passkeys · 「通行密钥」格式无效，已忽略该字段"
        );

        let mut db_new = base_db.clone();
        let summary_new = apply_resolved_import(&plan_new, &mut db_new).expect("apply new group");
        assert_eq!(summary_new.target_group_name, "导入 · 2026-04-17");
        assert_eq!(summary_new.imported_entries, 6);
        assert_eq!(summary_new.imported_groups, 4);

        let mut hier_opts = default_options();
        hier_opts.destination = ImportDestination::ExistingHierarchy;
        let (_, plan_hier) = build_import_preview(
            "vault.1pux",
            &source,
            &mappings,
            &hier_opts,
            "导入 · 2026-04-17",
            &base_db,
        )
        .expect("hierarchy preview");

        let password = "synthetic-certified-pw";
        let digest: [u8; 32] = Sha256::digest(password.as_bytes()).into();
        let mut initial_encrypted = Vec::new();
        base_db
            .save(
                &mut initial_encrypted,
                DatabaseKey::new().with_password_digest(digest),
            )
            .expect("save base kdbx");

        let certified =
            CertifiedSource::open(&initial_encrypted, &digest, None).expect("certify base");
        let mut captured_summary = None;
        let candidate = certified
            .prepare(|db| {
                let s = apply_resolved_import(&plan_hier, db)?;
                captured_summary = Some(s);
                Ok(())
            })
            .expect("certified round-trip after apply_resolved_import");

        let summary_hier = captured_summary.expect("summary set");
        assert_eq!(summary_hier.imported_entries, 6);
        assert_eq!(summary_hier.imported_groups, 2);

        let (_, Some(verified_db)) = candidate.into_parts() else {
            panic!("verified db expected");
        };
        assert_eq!(verified_db.group(bin_id).expect("bin").entries().count(), 0);
        let verified_root = verified_db.root();
        let active_rb_named = verified_root
            .groups()
            .find(|g| g.id() != bin_id && g.name == "Recycle Bin")
            .expect("active group named Recycle Bin created outside actual recycle bin");
        assert_eq!(active_rb_named.entries().count(), 1);

        let eng_group = verified_root
            .groups()
            .find(|g| g.name == "Engineering")
            .expect("reused Engineering");
        assert_eq!(eng_group.entries().count(), 3);

        let finance_group = verified_root
            .groups()
            .find(|g| g.name == "Finance")
            .expect("created Finance");
        let card_entry = finance_group.entries().next().expect("card entry");
        assert_eq!(Template::from_entry(&card_entry), Some(Template::BankCard));
        assert!(
            card_entry
                .fields
                .get("CardNumber")
                .expect("CardNumber")
                .is_protected()
        );
        assert!(card_entry.fields.get("PIN").expect("PIN").is_protected());

        let (reimport_preview, _) = build_import_preview(
            "vault.1pux",
            &source,
            &mappings,
            &default_options(),
            "导入 · 2026-04-17",
            &verified_db,
        )
        .expect("reimport against verified db");
        assert_eq!(reimport_preview.duplicate_count, 6);
        assert_eq!(reimport_preview.importable_entries, 0);
    }

    #[test]
    fn multi_slot_tags_custom_fields_and_headerless_csv_labels_merge_without_loss() {
        let slots = vec![
            scalar_slot(0, "col_url", Some(1), TargetSlot::Url),
            scalar_slot(1, "col_tags_a", Some(2), TargetSlot::Tags),
            scalar_slot(2, "col_tags_b", Some(3), TargetSlot::Tags),
            scalar_slot(3, "col_plain", Some(4), TargetSlot::CustomPlain),
            scalar_slot(4, "col_secret", Some(5), TargetSlot::CustomProtected),
        ];
        let mappings = default_slot_mappings(&slots);
        let source = RawImportSource {
            kind: SourceKind::Csv {
                delimiter: b',',
                has_header: false,
            },
            slots,
            records: vec![
                RawRecord {
                    record_label: "第 1 行".to_owned(),
                    template_hint: None,
                    values: vec![
                        (SlotId(0), text_val("https://ops.example.com")),
                        (SlotId(1), text_val("prod; infra, Dev")),
                        (
                            SlotId(2),
                            RawValue::Tags(vec!["infra".to_owned(), "dev".to_owned()]),
                        ),
                        (SlotId(3), text_val("us-east-1")),
                        (SlotId(4), text_val("synthetic-pin-4455")),
                    ],
                },
                RawRecord {
                    record_label: "第 2 行".to_owned(),
                    template_hint: None,
                    values: vec![(SlotId(0), text_val("   "))],
                },
            ],
            csv_table: None,
        };

        let mut opts = default_options();
        opts.csv_has_header = false;
        let (preview, plan) = build_import_preview(
            "headerless.csv",
            &source,
            &mappings,
            &opts,
            "导入 · 2026-04-17",
            &fast_db(),
        )
        .expect("headerless csv preview");

        assert_eq!(preview.slots[3].label, "第 4 列");
        assert_eq!(preview.slots[4].sample.as_deref(), Some("••••••"));
        assert_eq!(plan.root_entries.len(), 1);
        let entry = &plan.root_entries[0];
        assert_eq!(
            entry.tags,
            vec![
                "prod".to_owned(),
                "infra".to_owned(),
                "Dev".to_owned(),
                "dev".to_owned(),
            ]
        );
        assert_eq!(entry.custom_fields[0].name, "第 4 列");
        assert!(!entry.custom_fields[0].protected);
        assert_eq!(entry.custom_fields[1].name, "第 5 列");
        assert!(entry.custom_fields[1].protected);
        assert_eq!(
            preview.anomalies[0].format_zh(),
            "第 2 行 · 「网址」「标签」「自定义字段」均为空，已跳过"
        );
    }

    #[test]
    fn duplicate_fingerprinting_distinguishes_custom_fields_and_attachment_contents() {
        let mut db = fast_db();
        {
            let mut root = db.root_mut();
            let mut entry = root.add_entry();
            entry.set_unprotected(fields::TITLE, "SSH Key");
            entry.set_unprotected("Region", "eu-west-1");
            entry.add_attachment(
                "id_ed25519.pub",
                Value::protected(b"ssh-ed25519 AAA".to_vec()),
            );
        }

        let slots = vec![
            scalar_slot(0, "title", None, TargetSlot::Title),
            scalar_slot(1, "Region", None, TargetSlot::CustomPlain),
            SourceSlot {
                id: SlotId(2),
                source_name: "files".to_owned(),
                column_index: None,
                raw_sample: None,
                source_secret: false,
                default_target: TargetSlot::AttachmentBundle,
                allowed_targets: vec![TargetSlot::AttachmentBundle, TargetSlot::Ignore],
                unimportable: None,
            },
        ];
        let mappings = default_slot_mappings(&slots);
        let source = RawImportSource {
            kind: SourceKind::OnePassword1Pux,
            slots,
            records: vec![
                RawRecord {
                    record_label: "ExactMatch".to_owned(),
                    template_hint: None,
                    values: vec![
                        (SlotId(0), text_val("SSH Key")),
                        (SlotId(1), text_val("eu-west-1")),
                        (
                            SlotId(2),
                            RawValue::Attachments(vec![RawAttachment {
                                name: "id_ed25519.pub".to_owned(),
                                bytes: Zeroizing::new(b"ssh-ed25519 AAA".to_vec()),
                            }]),
                        ),
                    ],
                },
                RawRecord {
                    record_label: "DifferentCustomValue".to_owned(),
                    template_hint: None,
                    values: vec![
                        (SlotId(0), text_val("SSH Key")),
                        (SlotId(1), text_val("ap-northeast-1")),
                        (
                            SlotId(2),
                            RawValue::Attachments(vec![RawAttachment {
                                name: "id_ed25519.pub".to_owned(),
                                bytes: Zeroizing::new(b"ssh-ed25519 AAA".to_vec()),
                            }]),
                        ),
                    ],
                },
                RawRecord {
                    record_label: "DifferentAttachmentBytes".to_owned(),
                    template_hint: None,
                    values: vec![
                        (SlotId(0), text_val("SSH Key")),
                        (SlotId(1), text_val("eu-west-1")),
                        (
                            SlotId(2),
                            RawValue::Attachments(vec![RawAttachment {
                                name: "id_ed25519.pub".to_owned(),
                                bytes: Zeroizing::new(b"ssh-ed25519 BBB".to_vec()),
                            }]),
                        ),
                    ],
                },
            ],
            csv_table: None,
        };

        let (preview, _) = build_import_preview(
            "keys.1pux",
            &source,
            &mappings,
            &default_options(),
            "导入 · 2026-04-17",
            &db,
        )
        .expect("custom and attachment diff preview");
        assert_eq!(preview.duplicate_count, 1);
        assert_eq!(preview.importable_entries, 2);
    }

    #[test]
    fn apply_resolved_import_rejects_invalid_group_names_without_mutating_database() {
        let mut db = fast_db();
        let initial_groups = db.num_groups();
        let bad_plan = ResolvedImportPlan {
            destination: ImportDestination::NewGroup {
                name: "bad\nname".to_owned(),
            },
            root_entries: vec![ResolvedEntry {
                title: "Item".to_owned(),
                ..ResolvedEntry::default()
            }],
            groups: Vec::new(),
            importable_entries: 1,
            importable_groups: 0,
            importable_attachments: 0,
            duplicate_count: 0,
            no_fields_selected: false,
            anomalies: Vec::new(),
        };
        assert_eq!(
            apply_resolved_import(&bad_plan, &mut db),
            Err(WriteError::Edit)
        );
        assert_eq!(db.num_groups(), initial_groups);
        assert_eq!(db.num_entries(), 0);
    }
}
