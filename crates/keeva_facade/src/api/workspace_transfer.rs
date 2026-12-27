//! Vault import and export commands, interactive slot mapping, and status projections.
use keeva_core::{
    AnomalyKind, ExportAudit, ExportFormat, ExportPhase, FieldAnomaly, ImportBlockReason,
    ImportDestination, ImportPhase, ImportPreview, SlotId, StagedSlotView, TargetSlot,
    TransferApiError, TransferError, TransferFailure, TransferStatus, UnimportableReason,
    Zeroizing,
};

use crate::runtime::HostRuntime;
use crate::runtime::labels::ResolvedLocale;
use crate::runtime::ui_hub::UiDomain;

use super::session::core;
use super::session_views::FileErrorView;
use super::ui::{dispatch_reply_events, dispatch_reply_wait_events, publish_domain};
use super::workspace_save::{DraftSaveIssueView, last_save_event, save_issue_from_event};

fn current_locale() -> String {
    HostRuntime::global()
        .map(|rt| rt.locale())
        .unwrap_or_default()
}

fn translate_column_label(label: String, locale: ResolvedLocale) -> String {
    if locale.is_zh() {
        return label;
    }
    if let Some(rest) = label.strip_prefix("第 ")
        && let Some(num) = rest.strip_suffix(" 列")
        && !num.is_empty()
        && num.bytes().all(|b| b.is_ascii_digit())
    {
        return format!("Column {num}");
    }
    label
}

fn translate_slot_sample(
    sample: Option<String>,
    unimportable: Option<UnimportableReason>,
    locale: ResolvedLocale,
) -> Option<String> {
    if locale.is_zh() {
        return sample;
    }
    if let Some(reason) = unimportable {
        return Some(match reason {
            UnimportableReason::PasskeyMissingPrivateKey { count } => {
                format!("Private key missing · {count}")
            }
            UnimportableReason::AttachmentNotBundled { count } => {
                format!("Content not bundled · {count}")
            }
        });
    }
    let text = sample?;
    if let Some((first, rest)) = text.rsplit_once(" 等 ")
        && let Some(num) = rest.strip_suffix(" 个文件")
        && !num.is_empty()
        && num.bytes().all(|b| b.is_ascii_digit())
    {
        return Some(format!("{first} and {num} files"));
    }
    Some(text)
}

fn translate_group_name(name: String, locale: ResolvedLocale) -> String {
    if locale.is_zh() {
        return name;
    }
    if let Some(rest) = name.strip_prefix("导入 · ") {
        return format!("Import · {rest}");
    }
    name
}

fn translate_record_label(label: String, locale: ResolvedLocale) -> String {
    if locale.is_zh() {
        return label;
    }
    if let Some(rest) = label.strip_prefix("第 ") {
        if let Some(num) = rest.strip_suffix(" 行")
            && !num.is_empty()
            && num.bytes().all(|b| b.is_ascii_digit())
        {
            return format!("Row {num}");
        }
        if let Some(num) = rest.strip_suffix(" 项")
            && !num.is_empty()
            && num.bytes().all(|b| b.is_ascii_digit())
        {
            return format!("Item {num}");
        }
    }
    if let Some(num) = label.strip_prefix("条目 #")
        && !num.is_empty()
        && num.bytes().all(|b| b.is_ascii_digit())
    {
        return format!("Item #{num}");
    }
    label
}

fn format_csv_warning_en(audit: &ExportAudit) -> String {
    let mut parts = Vec::with_capacity(3);
    if audit.omitted_passkeys > 0 {
        let unit = if audit.omitted_passkeys == 1 {
            "passkey"
        } else {
            "passkeys"
        };
        parts.push(format!("{} {unit}", audit.omitted_passkeys));
    }
    if audit.omitted_attachments > 0 {
        let unit = if audit.omitted_attachments == 1 {
            "attachment"
        } else {
            "attachments"
        };
        parts.push(format!("{} {unit}", audit.omitted_attachments));
    }
    if audit.omitted_extended_entries > 0 {
        let unit = if audit.omitted_extended_entries == 1 {
            "extended field"
        } else {
            "extended fields"
        };
        parts.push(format!("{} {unit}", audit.omitted_extended_entries));
    }
    match parts.as_slice() {
        [] => "All passwords will be saved in plaintext.".to_owned(),
        [only] => format!("All passwords will be saved in plaintext, excluding {only}."),
        [first, second] => {
            format!("All passwords will be saved in plaintext, excluding {first} and {second}.")
        }
        [first, second, third] => format!(
            "All passwords will be saved in plaintext, excluding {first}, {second}, and {third}."
        ),
        _ => unreachable!("at most three omission categories"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormatView {
    Kdbx,
    Csv,
}

impl From<ExportFormat> for ExportFormatView {
    fn from(value: ExportFormat) -> Self {
        match value {
            ExportFormat::Kdbx => Self::Kdbx,
            ExportFormat::Csv => Self::Csv,
        }
    }
}

impl From<ExportFormatView> for ExportFormat {
    fn from(value: ExportFormatView) -> Self {
        match value {
            ExportFormatView::Kdbx => Self::Kdbx,
            ExportFormatView::Csv => Self::Csv,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportBlockReasonView {
    ReadOnly,
    SaveConflict,
    SaveInProgress,
    UnsavedEntryDraft,
}

impl From<ImportBlockReason> for ImportBlockReasonView {
    fn from(value: ImportBlockReason) -> Self {
        match value {
            ImportBlockReason::ReadOnly => Self::ReadOnly,
            ImportBlockReason::SaveConflict => Self::SaveConflict,
            ImportBlockReason::SaveInProgress => Self::SaveInProgress,
            ImportBlockReason::UnsavedEntryDraft => Self::UnsavedEntryDraft,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetSlotView {
    Title,
    Username,
    Password,
    Url,
    Totp,
    GroupPath,
    Notes,
    Tags,
    BankCardFields,
    IdentityFields,
    ServerFields,
    PasskeyBundle,
    AttachmentBundle,
    CustomPlain,
    CustomProtected,
    Ignore,
}

impl From<TargetSlot> for TargetSlotView {
    fn from(value: TargetSlot) -> Self {
        match value {
            TargetSlot::Title => Self::Title,
            TargetSlot::Username => Self::Username,
            TargetSlot::Password => Self::Password,
            TargetSlot::Url => Self::Url,
            TargetSlot::Totp => Self::Totp,
            TargetSlot::GroupPath => Self::GroupPath,
            TargetSlot::Notes => Self::Notes,
            TargetSlot::Tags => Self::Tags,
            TargetSlot::BankCardFields => Self::BankCardFields,
            TargetSlot::IdentityFields => Self::IdentityFields,
            TargetSlot::ServerFields => Self::ServerFields,
            TargetSlot::PasskeyBundle => Self::PasskeyBundle,
            TargetSlot::AttachmentBundle => Self::AttachmentBundle,
            TargetSlot::CustomPlain => Self::CustomPlain,
            TargetSlot::CustomProtected => Self::CustomProtected,
            TargetSlot::Ignore => Self::Ignore,
        }
    }
}

impl From<TargetSlotView> for TargetSlot {
    fn from(value: TargetSlotView) -> Self {
        match value {
            TargetSlotView::Title => Self::Title,
            TargetSlotView::Username => Self::Username,
            TargetSlotView::Password => Self::Password,
            TargetSlotView::Url => Self::Url,
            TargetSlotView::Totp => Self::Totp,
            TargetSlotView::GroupPath => Self::GroupPath,
            TargetSlotView::Notes => Self::Notes,
            TargetSlotView::Tags => Self::Tags,
            TargetSlotView::BankCardFields => Self::BankCardFields,
            TargetSlotView::IdentityFields => Self::IdentityFields,
            TargetSlotView::ServerFields => Self::ServerFields,
            TargetSlotView::PasskeyBundle => Self::PasskeyBundle,
            TargetSlotView::AttachmentBundle => Self::AttachmentBundle,
            TargetSlotView::CustomPlain => Self::CustomPlain,
            TargetSlotView::CustomProtected => Self::CustomProtected,
            TargetSlotView::Ignore => Self::Ignore,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnimportableReasonView {
    PasskeyMissingPrivateKey { count: u64 },
    AttachmentNotBundled { count: u64 },
}

impl From<UnimportableReason> for UnimportableReasonView {
    fn from(value: UnimportableReason) -> Self {
        match value {
            UnimportableReason::PasskeyMissingPrivateKey { count } => {
                Self::PasskeyMissingPrivateKey {
                    count: count as u64,
                }
            }
            UnimportableReason::AttachmentNotBundled { count } => Self::AttachmentNotBundled {
                count: count as u64,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportSlotView {
    pub slot_id: u32,
    pub label: String,
    pub sample: Option<String>,
    pub target: TargetSlotView,
    pub default_target: TargetSlotView,
    pub allowed_targets: Vec<TargetSlotView>,
    pub unimportable: Option<UnimportableReasonView>,
}

impl ImportSlotView {
    pub(crate) fn from_core(value: StagedSlotView, locale: ResolvedLocale) -> Self {
        Self {
            slot_id: u32::from(value.id.0),
            label: translate_column_label(value.label, locale),
            sample: translate_slot_sample(value.sample, value.unimportable, locale),
            target: value.target.into(),
            default_target: value.default_target.into(),
            allowed_targets: value.allowed_targets.into_iter().map(Into::into).collect(),
            unimportable: value.unimportable.map(Into::into),
        }
    }
}

impl From<StagedSlotView> for ImportSlotView {
    fn from(value: StagedSlotView) -> Self {
        Self::from_core(value, ResolvedLocale::ZhHans)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldAnomalyView {
    pub record_label: String,
    pub detail: String,
    pub formatted: String,
}

impl FieldAnomalyView {
    pub(crate) fn from_core(value: FieldAnomaly, locale: ResolvedLocale) -> Self {
        if locale.is_zh() {
            let detail = value.detail_zh();
            let formatted = value.format_zh();
            return Self {
                record_label: value.record_label,
                detail,
                formatted,
            };
        }
        let record_label = translate_record_label(value.record_label, locale);
        let detail = match value.kind {
            AnomalyKind::InvalidFieldIgnored { field_name } => {
                format!("Invalid \"{field_name}\", ignored")
            }
            AnomalyKind::EmptyRecordSkipped { missing_fields } => {
                let names = missing_fields
                    .iter()
                    .map(|name| format!("\"{name}\""))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("Skipped: {names} empty")
            }
        };
        let formatted = format!("{record_label} · {detail}");
        Self {
            record_label,
            detail,
            formatted,
        }
    }
}

impl From<FieldAnomaly> for FieldAnomalyView {
    fn from(value: FieldAnomaly) -> Self {
        Self::from_core(value, ResolvedLocale::ZhHans)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportDestinationView {
    NewGroup { name: String },
    ExistingHierarchy,
}

impl From<ImportDestination> for ImportDestinationView {
    fn from(value: ImportDestination) -> Self {
        match value {
            ImportDestination::NewGroup { name } => Self::NewGroup { name },
            ImportDestination::ExistingHierarchy => Self::ExistingHierarchy,
        }
    }
}

impl From<ImportDestinationView> for ImportDestination {
    fn from(value: ImportDestinationView) -> Self {
        match value {
            ImportDestinationView::NewGroup { name } => Self::NewGroup { name },
            ImportDestinationView::ExistingHierarchy => Self::ExistingHierarchy,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPreviewView {
    pub file_name: String,
    pub is_csv: bool,
    pub csv_has_header: bool,
    pub mapping_modified: bool,
    pub slots: Vec<ImportSlotView>,
    pub destination: ImportDestinationView,
    pub default_new_group_name: String,
    pub skip_exact_duplicates: bool,
    pub duplicate_count: u64,
    pub importable_entries: u64,
    pub importable_attachments: u64,
    pub no_fields_selected: bool,
    pub anomalies: Vec<FieldAnomalyView>,
}

impl ImportPreviewView {
    pub(crate) fn from_core(value: ImportPreview, locale: ResolvedLocale) -> Self {
        let destination = match value.destination {
            ImportDestination::NewGroup { name } => ImportDestinationView::NewGroup {
                name: translate_group_name(name, locale),
            },
            ImportDestination::ExistingHierarchy => ImportDestinationView::ExistingHierarchy,
        };
        Self {
            file_name: value.file_name,
            is_csv: value.is_csv,
            csv_has_header: value.csv_has_header,
            mapping_modified: value.mapping_modified,
            slots: value
                .slots
                .into_iter()
                .map(|slot| ImportSlotView::from_core(slot, locale))
                .collect(),
            destination,
            default_new_group_name: translate_group_name(value.default_new_group_name, locale),
            skip_exact_duplicates: value.skip_exact_duplicates,
            duplicate_count: value.duplicate_count as u64,
            importable_entries: value.importable_entries as u64,
            importable_attachments: value.importable_attachments as u64,
            no_fields_selected: value.no_fields_selected,
            anomalies: value
                .anomalies
                .into_iter()
                .map(|anomaly| FieldAnomalyView::from_core(anomaly, locale))
                .collect(),
        }
    }
}

impl From<ImportPreview> for ImportPreviewView {
    fn from(value: ImportPreview) -> Self {
        Self::from_core(value, ResolvedLocale::ZhHans)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportAuditView {
    pub exportable_entries: u64,
    pub omitted_passkeys: u64,
    pub omitted_attachments: u64,
    pub omitted_extended_entries: u64,
    pub warning_text: String,
}

impl ExportAuditView {
    pub(crate) fn from_core(value: ExportAudit, locale: ResolvedLocale) -> Self {
        let warning_text = if locale.is_zh() {
            value.format_csv_warning_zh()
        } else {
            format_csv_warning_en(&value)
        };
        Self {
            exportable_entries: value.exportable_entries as u64,
            omitted_passkeys: value.omitted_passkeys as u64,
            omitted_attachments: value.omitted_attachments as u64,
            omitted_extended_entries: value.omitted_extended_entries as u64,
            warning_text,
        }
    }
}

impl From<ExportAudit> for ExportAuditView {
    fn from(value: ExportAudit) -> Self {
        Self::from_core(value, ResolvedLocale::ZhHans)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferErrorView {
    KdbxFileUseVaultOpen,
    EncryptedExportUnsupported,
    EmptySource,
    UnrecognizedFormat,
    Corrupted,
    NotUtf8,
    TooLarge,
    TooManyItems,
    ResourceLimit,
    WrongPassword,
    InvalidKeyFile,
    UnsupportedVersion,
    EncodeFailed,
}

impl From<TransferError> for TransferErrorView {
    fn from(value: TransferError) -> Self {
        match value {
            TransferError::KdbxFileUseVaultOpen => Self::KdbxFileUseVaultOpen,
            TransferError::EncryptedExportUnsupported => Self::EncryptedExportUnsupported,
            TransferError::EmptySource => Self::EmptySource,
            TransferError::UnrecognizedFormat => Self::UnrecognizedFormat,
            TransferError::Corrupted => Self::Corrupted,
            TransferError::NotUtf8 => Self::NotUtf8,
            TransferError::TooLarge => Self::TooLarge,
            TransferError::TooManyItems => Self::TooManyItems,
            TransferError::ResourceLimit => Self::ResourceLimit,
            TransferError::WrongPassword => Self::WrongPassword,
            TransferError::InvalidKeyFile => Self::InvalidKeyFile,
            TransferError::UnsupportedVersion => Self::UnsupportedVersion,
            TransferError::EncodeFailed => Self::EncodeFailed,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferFailureView {
    Transfer(TransferErrorView),
    File(FileErrorView),
}

impl From<TransferFailure> for TransferFailureView {
    fn from(value: TransferFailure) -> Self {
        match value {
            TransferFailure::Transfer(err) => Self::Transfer(err.into()),
            TransferFailure::File(err) => Self::File(err.into()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferApiErrorView {
    Stale,
    Busy,
    ReadOnly,
    SaveBlocked,
    UnsavedDraft,
    NotReady,
    WrongPassword,
    InvalidSlot,
    Unsupported,
}

impl From<TransferApiError> for TransferApiErrorView {
    fn from(value: TransferApiError) -> Self {
        match value {
            TransferApiError::Stale => Self::Stale,
            TransferApiError::Busy => Self::Busy,
            TransferApiError::ReadOnly => Self::ReadOnly,
            TransferApiError::SaveBlocked => Self::SaveBlocked,
            TransferApiError::UnsavedDraft => Self::UnsavedDraft,
            TransferApiError::NotReady => Self::NotReady,
            TransferApiError::WrongPassword => Self::WrongPassword,
            TransferApiError::InvalidSlot => Self::InvalidSlot,
            TransferApiError::Unsupported => Self::Unsupported,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportPhaseView {
    Idle,
    Choosing,
    Reading,
    Staged { preview: ImportPreviewView },
    Saving,
}

impl ImportPhaseView {
    pub(crate) fn from_core(value: ImportPhase, locale: ResolvedLocale) -> Self {
        match value {
            ImportPhase::Idle => Self::Idle,
            ImportPhase::Choosing => Self::Choosing,
            ImportPhase::Reading => Self::Reading,
            ImportPhase::Staged { preview } => Self::Staged {
                preview: ImportPreviewView::from_core(*preview, locale),
            },
            ImportPhase::Saving => Self::Saving,
        }
    }
}

impl From<ImportPhase> for ImportPhaseView {
    fn from(value: ImportPhase) -> Self {
        Self::from_core(value, ResolvedLocale::ZhHans)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportPhaseView {
    Idle,
    Choosing,
    Preparing,
    Writing,
}

impl From<ExportPhase> for ExportPhaseView {
    fn from(value: ExportPhase) -> Self {
        match value {
            ExportPhase::Idle => Self::Idle,
            ExportPhase::Choosing => Self::Choosing,
            ExportPhase::Preparing => Self::Preparing,
            ExportPhase::Writing => Self::Writing,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferStatusView {
    pub import_phase: ImportPhaseView,
    pub export_phase: ExportPhaseView,
    pub import_block: Option<ImportBlockReasonView>,
    pub can_import: bool,
    pub can_export: bool,
    pub export_busy: bool,
    pub csv_export_audit: ExportAuditView,
}

impl TransferStatusView {
    pub(crate) fn from_core(value: TransferStatus, locale: ResolvedLocale) -> Self {
        Self {
            import_phase: ImportPhaseView::from_core(value.import_phase, locale),
            export_phase: value.export_phase.into(),
            import_block: value.import_block.map(Into::into),
            can_import: value.can_import,
            can_export: value.can_export,
            export_busy: value.export_busy,
            csv_export_audit: ExportAuditView::from_core(value.csv_export_audit, locale),
        }
    }
}

impl From<TransferStatus> for TransferStatusView {
    fn from(value: TransferStatus) -> Self {
        Self::from_core(value, ResolvedLocale::ZhHans)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportPickOutcomeView {
    Staged { preview: ImportPreviewView },
    Cancelled,
    Failed { error: TransferFailureView },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportCommitOutcomeView {
    Saved {
        imported_entries: u64,
        target_group_name: String,
    },
    Failed {
        issue: DraftSaveIssueView,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultExportOutcomeView {
    Exported { format: ExportFormatView },
    Cancelled,
    Failed { error: TransferFailureView },
}

fn import_pick_outcome(session: &str, events: Vec<keeva_core::Event>) -> ImportPickOutcomeView {
    if let Some(error) = events.into_iter().find_map(|event| match event {
        keeva_core::Event::ImportFailed(err) => Some(err.into()),
        _ => None,
    }) {
        return ImportPickOutcomeView::Failed { error };
    }
    if let Ok(status) = core().workspace_transfer_status(session)
        && let ImportPhase::Staged { preview } = status.import_phase
    {
        let locale = ResolvedLocale::from_tag(&current_locale());
        return ImportPickOutcomeView::Staged {
            preview: ImportPreviewView::from_core(*preview, locale),
        };
    }
    ImportPickOutcomeView::Cancelled
}

fn import_commit_outcome_from_events(events: Vec<keeva_core::Event>) -> ImportCommitOutcomeView {
    match last_save_event(events) {
        Some(keeva_core::save::Event::ImportSaved {
            imported_entries,
            target_group_name,
            ..
        }) => ImportCommitOutcomeView::Saved {
            imported_entries,
            target_group_name,
        },
        other => ImportCommitOutcomeView::Failed {
            issue: save_issue_from_event(other),
        },
    }
}

fn vault_export_outcome_from_events(events: Vec<keeva_core::Event>) -> VaultExportOutcomeView {
    events
        .into_iter()
        .find_map(|event| match event {
            keeva_core::Event::VaultExported(format) => Some(VaultExportOutcomeView::Exported {
                format: format.into(),
            }),
            keeva_core::Event::VaultExportFailed(error) => Some(VaultExportOutcomeView::Failed {
                error: error.into(),
            }),
            _ => None,
        })
        .unwrap_or(VaultExportOutcomeView::Cancelled)
}

#[flutter_rust_bridge::frb(sync)]
pub fn workspace_transfer_status(
    session: String,
) -> Result<TransferStatusView, TransferApiErrorView> {
    let locale = ResolvedLocale::from_tag(&current_locale());
    Ok(TransferStatusView::from_core(
        core().workspace_transfer_status(&session)?,
        locale,
    ))
}

pub fn workspace_import_pick_file(
    session: String,
) -> Result<ImportPickOutcomeView, TransferApiErrorView> {
    let events = dispatch_reply_wait_events(core().workspace_import_pick_file(&session)?);
    Ok(import_pick_outcome(&session, events))
}

pub fn workspace_import_set_slot_target(
    session: String,
    slot_id: u32,
    target: TargetSlotView,
) -> Result<ImportPreviewView, TransferApiErrorView> {
    let id = u16::try_from(slot_id).map_err(|_| TransferApiErrorView::InvalidSlot)?;
    let preview = core().workspace_import_set_slot_target(&session, SlotId(id), target.into())?;
    publish_domain(UiDomain::Workspace);
    let locale = ResolvedLocale::from_tag(&current_locale());
    Ok(ImportPreviewView::from_core(preview, locale))
}

pub fn workspace_import_reset_mappings(
    session: String,
) -> Result<ImportPreviewView, TransferApiErrorView> {
    let preview = core().workspace_import_reset_mappings(&session)?;
    publish_domain(UiDomain::Workspace);
    let locale = ResolvedLocale::from_tag(&current_locale());
    Ok(ImportPreviewView::from_core(preview, locale))
}

pub fn workspace_import_set_csv_has_header(
    session: String,
    has_header: bool,
) -> Result<ImportPreviewView, TransferApiErrorView> {
    let preview = core().workspace_import_set_csv_has_header(&session, has_header)?;
    publish_domain(UiDomain::Workspace);
    let locale = ResolvedLocale::from_tag(&current_locale());
    Ok(ImportPreviewView::from_core(preview, locale))
}

pub fn workspace_import_set_options(
    session: String,
    destination: ImportDestinationView,
    skip_exact_duplicates: bool,
) -> Result<ImportPreviewView, TransferApiErrorView> {
    let preview =
        core().workspace_import_set_options(&session, destination.into(), skip_exact_duplicates)?;
    publish_domain(UiDomain::Workspace);
    let locale = ResolvedLocale::from_tag(&current_locale());
    Ok(ImportPreviewView::from_core(preview, locale))
}

#[flutter_rust_bridge::frb(sync)]
pub fn workspace_import_cancel(session: String) -> Result<(), TransferApiErrorView> {
    dispatch_reply_events(core().workspace_import_cancel(&session)?);
    Ok(())
}

pub fn workspace_commit_import(
    session: String,
    group_name_override: Option<String>,
) -> Result<ImportCommitOutcomeView, TransferApiErrorView> {
    Ok(import_commit_outcome_from_events(
        dispatch_reply_wait_events(core().workspace_commit_import(&session, group_name_override)?),
    ))
}

pub fn workspace_export_vault(
    session: String,
    format: ExportFormatView,
    current_password: Option<String>,
) -> Result<VaultExportOutcomeView, TransferApiErrorView> {
    let current_password = current_password.map(Zeroizing::new);
    Ok(vault_export_outcome_from_events(
        dispatch_reply_wait_events(core().workspace_export_vault(
            &session,
            format.into(),
            current_password,
        )?),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use keeva_core::{AnomalyKind, Event, FileError, save};

    #[test]
    fn transfer_views_map_all_variants_and_audit_copy_without_loss() {
        let audit_view = ExportAuditView::from(ExportAudit {
            exportable_entries: 42,
            omitted_passkeys: 4,
            omitted_attachments: 7,
            omitted_extended_entries: 11,
        });
        assert_eq!(
            audit_view.warning_text,
            "所有密码将以明文保存，不含 4 个通行密钥、7 个附件与 11 项扩展字段。"
        );

        let anomaly = FieldAnomalyView::from(FieldAnomaly {
            record_label: "第 27 行".into(),
            kind: AnomalyKind::InvalidFieldIgnored {
                field_name: "二次验证码".into(),
            },
        });
        assert_eq!(
            anomaly.formatted,
            "第 27 行 · 「二次验证码」格式无效，已忽略该字段"
        );

        for slot in TargetSlot::ALL {
            let view: TargetSlotView = (*slot).into();
            let roundtrip: TargetSlot = view.into();
            assert_eq!(roundtrip, *slot);
        }

        assert_eq!(
            workspace_transfer_status("missing-session".into()).err(),
            Some(TransferApiErrorView::Stale)
        );
    }

    #[test]
    fn transfer_views_localize_for_english_locale() {
        let audit_view = ExportAuditView::from_core(
            ExportAudit {
                exportable_entries: 42,
                omitted_passkeys: 4,
                omitted_attachments: 1,
                omitted_extended_entries: 2,
            },
            ResolvedLocale::En,
        );
        assert_eq!(
            audit_view.warning_text,
            "All passwords will be saved in plaintext, excluding 4 passkeys, 1 attachment, and 2 extended fields."
        );

        let anomaly = FieldAnomalyView::from_core(
            FieldAnomaly {
                record_label: "第 27 行".into(),
                kind: AnomalyKind::InvalidFieldIgnored {
                    field_name: "TOTP".into(),
                },
            },
            ResolvedLocale::En,
        );
        assert_eq!(anomaly.record_label, "Row 27");
        assert_eq!(anomaly.formatted, "Row 27 · Invalid \"TOTP\", ignored");

        let slot = ImportSlotView::from_core(
            StagedSlotView {
                id: SlotId(1),
                label: "第 1 列".into(),
                sample: Some("photo.png 等 2 个文件".into()),
                target: TargetSlot::AttachmentBundle,
                default_target: TargetSlot::AttachmentBundle,
                allowed_targets: vec![TargetSlot::AttachmentBundle],
                unimportable: None,
            },
            ResolvedLocale::En,
        );
        assert_eq!(slot.label, "Column 1");
        assert_eq!(slot.sample.as_deref(), Some("photo.png and 2 files"));

        let preview = ImportPreviewView::from_core(
            ImportPreview {
                file_name: "sample.csv".into(),
                is_csv: true,
                csv_has_header: false,
                mapping_modified: false,
                slots: vec![],
                destination: ImportDestination::NewGroup {
                    name: "导入 · 2026-12-26".into(),
                },
                default_new_group_name: "导入 · 2026-12-26".into(),
                skip_exact_duplicates: true,
                duplicate_count: 0,
                importable_entries: 1,
                importable_attachments: 0,
                no_fields_selected: false,
                anomalies: vec![],
            },
            ResolvedLocale::En,
        );
        assert_eq!(preview.default_new_group_name, "Import · 2026-12-26");
        assert_eq!(
            preview.destination,
            ImportDestinationView::NewGroup {
                name: "Import · 2026-12-26".into(),
            }
        );
    }

    #[test]
    fn transfer_outcome_helpers_fold_events_cleanly() {
        assert_eq!(
            import_pick_outcome(
                "missing-session",
                vec![Event::ImportFailed(TransferFailure::Transfer(
                    TransferError::KdbxFileUseVaultOpen
                ))]
            ),
            ImportPickOutcomeView::Failed {
                error: TransferFailureView::Transfer(TransferErrorView::KdbxFileUseVaultOpen),
            }
        );
        assert_eq!(
            import_pick_outcome("missing-session", vec![Event::ImportChanged]),
            ImportPickOutcomeView::Cancelled
        );
        assert_eq!(
            import_commit_outcome_from_events(vec![Event::Save(save::Event::ImportSaved {
                reference: 9,
                imported_entries: 54,
                imported_groups: 1,
                target_group_id: "g-1".into(),
                target_group_name: "导入 · 2026-12-26".into(),
            })]),
            ImportCommitOutcomeView::Saved {
                imported_entries: 54,
                target_group_name: "导入 · 2026-12-26".into(),
            }
        );
        assert_eq!(
            vault_export_outcome_from_events(vec![Event::VaultExportFailed(
                TransferFailure::File(FileError::PermissionDenied)
            )]),
            VaultExportOutcomeView::Failed {
                error: TransferFailureView::File(FileErrorView::PermissionDenied),
            }
        );
    }
}
