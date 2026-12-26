//! Domain types and invariants for the three-stage vault import/export pipeline.
use std::fmt;

use zeroize::Zeroizing;

use crate::kdbx::ReadError;
use crate::passkey::PasskeyRecord;
use crate::template::{Template, TemplateFieldKind};

pub const MAX_IMPORT_TEXT_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_IMPORT_ARCHIVE_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_1PUX_DATA_JSON_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_1PUX_SINGLE_ATTACHMENT_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_1PUX_TOTAL_UNCOMPRESSED_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_1PUX_ZIP_ENTRIES: usize = 4_096;
pub const MAX_IMPORT_ENTRIES: usize = 20_000;
pub const MAX_IMPORT_GROUPS: usize = 2_000;
pub const MAX_IMPORT_DEPTH: usize = 32;
pub const REDACTED_SAMPLE: &str = "••••••";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Kdbx,
    Csv,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportBlockReason {
    ReadOnly,
    SaveConflict,
    SaveInProgress,
    UnsavedEntryDraft,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferError {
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

impl From<ReadError> for TransferError {
    fn from(error: ReadError) -> Self {
        match error {
            ReadError::TooLarge => Self::TooLarge,
            ReadError::PasswordTooLong | ReadError::ResourceLimit => Self::ResourceLimit,
            ReadError::NotKdbx => Self::UnrecognizedFormat,
            ReadError::UnsupportedVersion => Self::UnsupportedVersion,
            ReadError::WrongPassword => Self::WrongPassword,
            ReadError::InvalidKeyFile => Self::InvalidKeyFile,
            ReadError::Corrupted => Self::Corrupted,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SlotId(pub u16);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    Csv { delimiter: u8, has_header: bool },
    BitwardenJson,
    OnePassword1Pux,
    EnpassJson,
}

impl SourceKind {
    pub const fn is_csv(self) -> bool {
        matches!(self, Self::Csv { .. })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TargetSlot {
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

impl TargetSlot {
    pub const ALL: &'static [Self] = &[
        Self::Title,
        Self::Username,
        Self::Password,
        Self::Url,
        Self::Totp,
        Self::GroupPath,
        Self::Notes,
        Self::Tags,
        Self::BankCardFields,
        Self::IdentityFields,
        Self::ServerFields,
        Self::PasskeyBundle,
        Self::AttachmentBundle,
        Self::CustomPlain,
        Self::CustomProtected,
        Self::Ignore,
    ];

    pub const SCALAR_TARGETS: &'static [Self] = &[
        Self::Title,
        Self::Username,
        Self::Password,
        Self::Url,
        Self::Totp,
        Self::GroupPath,
        Self::Notes,
        Self::Tags,
        Self::CustomPlain,
        Self::CustomProtected,
        Self::Ignore,
    ];

    pub const fn is_single_value(self) -> bool {
        matches!(
            self,
            Self::Title
                | Self::Username
                | Self::Password
                | Self::Url
                | Self::Totp
                | Self::GroupPath
                | Self::BankCardFields
                | Self::IdentityFields
                | Self::ServerFields
                | Self::PasskeyBundle
                | Self::AttachmentBundle
        )
    }

    pub const fn is_secret_target(self) -> bool {
        matches!(
            self,
            Self::Password
                | Self::Totp
                | Self::BankCardFields
                | Self::IdentityFields
                | Self::ServerFields
                | Self::PasskeyBundle
                | Self::CustomProtected
        )
    }

    pub const fn is_content_bearing(self) -> bool {
        !matches!(self, Self::Ignore | Self::GroupPath)
    }

    pub const fn display_name_zh(self) -> &'static str {
        match self {
            Self::Title => "标题",
            Self::Username => "用户名",
            Self::Password => "密码",
            Self::Url => "网址",
            Self::Totp => "二次验证码",
            Self::GroupPath => "分组",
            Self::Notes => "备注",
            Self::Tags => "标签",
            Self::BankCardFields => "银行卡字段",
            Self::IdentityFields => "身份字段",
            Self::ServerFields => "服务器字段",
            Self::PasskeyBundle => "通行密钥",
            Self::AttachmentBundle => "附件",
            Self::CustomPlain => "自定义字段",
            Self::CustomProtected => "受保护字段",
            Self::Ignore => "不导入",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnimportableReason {
    PasskeyMissingPrivateKey { count: usize },
    AttachmentNotBundled { count: usize },
}

impl UnimportableReason {
    pub fn sample_text_zh(self) -> String {
        match self {
            Self::PasskeyMissingPrivateKey { count } => format!("原文件不含私钥 · {count} 条"),
            Self::AttachmentNotBundled { count } => format!("原文件未内联内容 · {count} 条"),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct SourceSlot {
    pub id: SlotId,
    pub source_name: String,
    pub column_index: Option<usize>,
    pub raw_sample: Option<Zeroizing<String>>,
    pub source_secret: bool,
    pub default_target: TargetSlot,
    pub allowed_targets: Vec<TargetSlot>,
    pub unimportable: Option<UnimportableReason>,
}

impl SourceSlot {
    pub fn display_label(&self, is_csv: bool, csv_has_header: bool) -> String {
        if is_csv
            && !csv_has_header
            && let Some(col) = self.column_index
        {
            return format!("第 {col} 列");
        }
        self.source_name.clone()
    }

    pub fn display_sample(&self, current_target: TargetSlot) -> Option<String> {
        if let Some(reason) = self.unimportable {
            return Some(reason.sample_text_zh());
        }
        if current_target == TargetSlot::Ignore {
            return None;
        }
        let sample = self.raw_sample.as_ref()?;
        if sample.trim().is_empty() {
            return None;
        }
        if self.source_secret || current_target.is_secret_target() {
            Some(REDACTED_SAMPLE.to_owned())
        } else {
            Some(sample.as_str().to_owned())
        }
    }
}

impl fmt::Debug for SourceSlot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SourceSlot")
            .field("id", &self.id)
            .field("source_name", &self.source_name)
            .field("column_index", &self.column_index)
            .field("has_sample", &self.raw_sample.is_some())
            .field("source_secret", &self.source_secret)
            .field("default_target", &self.default_target)
            .field("unimportable", &self.unimportable)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct RawNamedField {
    pub key: String,
    pub value: Zeroizing<String>,
    pub protected: bool,
    pub template_kind: Option<TemplateFieldKind>,
}

impl fmt::Debug for RawNamedField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RawNamedField")
            .field("key", &self.key)
            .field("protected", &self.protected)
            .field("template_kind", &self.template_kind)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct RawAttachment {
    pub name: String,
    pub bytes: Zeroizing<Vec<u8>>,
}

impl fmt::Debug for RawAttachment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RawAttachment")
            .field("name", &self.name)
            .field("byte_len", &self.bytes.len())
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum RawValue {
    Text(Zeroizing<String>),
    GroupSegments(Vec<String>),
    Tags(Vec<String>),
    NamedFields(Vec<RawNamedField>),
    Passkeys(Vec<PasskeyRecord>),
    Attachments(Vec<RawAttachment>),
}

impl fmt::Debug for RawValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(_) => f.write_str("RawValue::Text([REDACTED])"),
            Self::GroupSegments(segs) => f
                .debug_tuple("RawValue::GroupSegments")
                .field(&segs.len())
                .finish(),
            Self::Tags(tags) => f.debug_tuple("RawValue::Tags").field(&tags.len()).finish(),
            Self::NamedFields(fields) => f
                .debug_tuple("RawValue::NamedFields")
                .field(&fields.len())
                .finish(),
            Self::Passkeys(pks) => f
                .debug_tuple("RawValue::Passkeys")
                .field(&pks.len())
                .finish(),
            Self::Attachments(atts) => f
                .debug_tuple("RawValue::Attachments")
                .field(&atts.len())
                .finish(),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct RawRecord {
    pub record_label: String,
    pub template_hint: Option<Template>,
    pub values: Vec<(SlotId, RawValue)>,
}

impl fmt::Debug for RawRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RawRecord")
            .field("record_label", &self.record_label)
            .field("template_hint", &self.template_hint)
            .field("value_count", &self.values.len())
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct CsvPhysicalRow {
    pub line_number: usize,
    pub cells: Vec<Zeroizing<String>>,
}

impl fmt::Debug for CsvPhysicalRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CsvPhysicalRow")
            .field("line_number", &self.line_number)
            .field("cell_count", &self.cells.len())
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct CsvRawTable {
    pub delimiter: u8,
    pub column_count: usize,
    pub detected_has_header: bool,
    pub rows: Vec<CsvPhysicalRow>,
}

impl fmt::Debug for CsvRawTable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CsvRawTable")
            .field("delimiter", &(self.delimiter as char))
            .field("column_count", &self.column_count)
            .field("detected_has_header", &self.detected_has_header)
            .field("row_count", &self.rows.len())
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct RawImportSource {
    pub kind: SourceKind,
    pub slots: Vec<SourceSlot>,
    pub records: Vec<RawRecord>,
    pub csv_table: Option<CsvRawTable>,
}

impl fmt::Debug for RawImportSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RawImportSource")
            .field("kind", &self.kind)
            .field("slot_count", &self.slots.len())
            .field("record_count", &self.records.len())
            .field("has_csv_table", &self.csv_table.is_some())
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnomalyKind {
    InvalidFieldIgnored { field_name: String },
    EmptyRecordSkipped { missing_fields: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldAnomaly {
    pub record_label: String,
    pub kind: AnomalyKind,
}

impl FieldAnomaly {
    pub fn detail_zh(&self) -> String {
        match &self.kind {
            AnomalyKind::InvalidFieldIgnored { field_name } => {
                format!("「{field_name}」格式无效，已忽略该字段")
            }
            AnomalyKind::EmptyRecordSkipped { missing_fields } => {
                let names: String = missing_fields
                    .iter()
                    .map(|name| format!("「{name}」"))
                    .collect();
                format!("{names}均为空，已跳过")
            }
        }
    }

    pub fn format_zh(&self) -> String {
        format!("{} · {}", self.record_label, self.detail_zh())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportDestination {
    NewGroup { name: String },
    ExistingHierarchy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportOptions {
    pub csv_has_header: bool,
    pub destination: ImportDestination,
    pub skip_exact_duplicates: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ResolvedCustomField {
    pub name: String,
    pub value: Zeroizing<String>,
    pub protected: bool,
}

impl fmt::Debug for ResolvedCustomField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResolvedCustomField")
            .field("name", &self.name)
            .field("protected", &self.protected)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct ResolvedEntry {
    pub title: String,
    pub username: String,
    pub password: Zeroizing<String>,
    pub url: String,
    pub notes: Zeroizing<String>,
    pub totp_uri: Option<Zeroizing<String>>,
    pub tags: Vec<String>,
    pub template: Option<Template>,
    pub passkey: Option<PasskeyRecord>,
    pub custom_fields: Vec<ResolvedCustomField>,
    pub attachments: Vec<RawAttachment>,
}

impl fmt::Debug for ResolvedEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResolvedEntry")
            .field("template", &self.template)
            .field("has_totp", &self.totp_uri.is_some())
            .field("has_passkey", &self.passkey.is_some())
            .field("tag_count", &self.tags.len())
            .field("custom_field_count", &self.custom_fields.len())
            .field("attachment_count", &self.attachments.len())
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResolvedGroup {
    pub name: String,
    pub entries: Vec<ResolvedEntry>,
    pub groups: Vec<ResolvedGroup>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportAppliedSummary {
    pub target_group_id: String,
    pub target_group_name: String,
    pub imported_entries: usize,
    pub imported_groups: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedImportPlan {
    pub destination: ImportDestination,
    pub root_entries: Vec<ResolvedEntry>,
    pub groups: Vec<ResolvedGroup>,
    pub importable_entries: usize,
    pub importable_groups: usize,
    pub importable_attachments: usize,
    pub duplicate_count: usize,
    pub no_fields_selected: bool,
    pub anomalies: Vec<FieldAnomaly>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedSlotView {
    pub id: SlotId,
    pub label: String,
    pub sample: Option<String>,
    pub target: TargetSlot,
    pub default_target: TargetSlot,
    pub allowed_targets: Vec<TargetSlot>,
    pub unimportable: Option<UnimportableReason>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPreview {
    pub file_name: String,
    pub is_csv: bool,
    pub csv_has_header: bool,
    pub mapping_modified: bool,
    pub slots: Vec<StagedSlotView>,
    pub destination: ImportDestination,
    pub default_new_group_name: String,
    pub skip_exact_duplicates: bool,
    pub duplicate_count: usize,
    pub importable_entries: usize,
    pub importable_attachments: usize,
    pub no_fields_selected: bool,
    pub anomalies: Vec<FieldAnomaly>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExportAudit {
    pub exportable_entries: usize,
    pub omitted_passkeys: usize,
    pub omitted_attachments: usize,
    pub omitted_extended_entries: usize,
}

impl ExportAudit {
    pub const fn has_omissions(&self) -> bool {
        self.omitted_passkeys > 0
            || self.omitted_attachments > 0
            || self.omitted_extended_entries > 0
    }

    pub fn format_csv_warning_zh(&self) -> String {
        let mut parts = Vec::with_capacity(3);
        if self.omitted_passkeys > 0 {
            parts.push(format!("{} 个通行密钥", self.omitted_passkeys));
        }
        if self.omitted_attachments > 0 {
            parts.push(format!("{} 个附件", self.omitted_attachments));
        }
        if self.omitted_extended_entries > 0 {
            parts.push(format!("{} 项扩展字段", self.omitted_extended_entries));
        }
        match parts.as_slice() {
            [] => "所有密码将以明文保存。".to_owned(),
            [only] => format!("所有密码将以明文保存，不含 {only}。"),
            [first, second] => format!("所有密码将以明文保存，不含 {first}与 {second}。"),
            [first, second, third] => {
                format!("所有密码将以明文保存，不含 {first}、{second}与 {third}。")
            }
            _ => unreachable!("at most three omission categories"),
        }
    }
}
