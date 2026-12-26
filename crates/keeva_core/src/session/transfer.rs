//! Session-bound vault import and export orchestration.

use std::sync::Arc;

use keepass::Database;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use super::{
    Core, Effect, Event, FileError, Outcome, Reply, State, SystemErrorDetail, Token, TokenOwner,
    Unlocked,
    export_tx::{ExportTx, ExportTxPhase, PickedOutcome, WriteOutcome},
    save, workspace,
};
use crate::diagnostics::{
    DiagnosticEvent, DiagnosticLevel, DiagnosticOp, DiagnosticOutcome, DiagnosticReason,
    DiagnosticStage, reason_from_file_error,
};
use crate::kdbx::writer::WriteError;
use crate::transfer::{
    ExportAudit, ExportFormat, ImportBlockReason, ImportDestination, ImportOptions, ImportPreview,
    MAX_IMPORT_ARCHIVE_BYTES, RawImportSource, ResolvedImportPlan, SlotId, TargetSlot,
    TransferError, apply_resolved_import, apply_slot_target, audit_csv_export,
    build_import_preview, constant_time_eq_32, csv::rebuild_csv_with_header, default_slot_mappings,
    export_csv, export_kdbx4_with_certified_source, is_mapping_modified, parse_import_source,
    suggested_export_file_name, unique_import_group_name,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferFailure {
    Transfer(TransferError),
    File(FileError),
}

impl From<TransferError> for TransferFailure {
    fn from(error: TransferError) -> Self {
        Self::Transfer(error)
    }
}

impl From<FileError> for TransferFailure {
    fn from(error: FileError) -> Self {
        Self::File(error)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferApiError {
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportPhase {
    Idle,
    Choosing,
    Reading,
    Staged { preview: Box<ImportPreview> },
    Saving,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportPhase {
    Idle,
    Choosing,
    Preparing,
    Writing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferStatus {
    pub import_phase: ImportPhase,
    pub export_phase: ExportPhase,
    pub import_block: Option<ImportBlockReason>,
    pub can_import: bool,
    pub can_export: bool,
    pub export_busy: bool,
    pub csv_export_audit: ExportAudit,
}

#[derive(Clone)]
pub(in crate::session) struct ImportOperation {
    pub(super) reference: Token,
    pub(super) snapshot: Token,
    pub(super) plan: Arc<ResolvedImportPlan>,
}

impl ImportOperation {
    pub(in crate::session) fn revoke(&mut self) {
        self.plan = Arc::new(ResolvedImportPlan {
            destination: self.plan.destination.clone(),
            root_entries: Vec::new(),
            groups: Vec::new(),
            importable_entries: self.plan.importable_entries,
            importable_groups: self.plan.importable_groups,
            importable_attachments: 0,
            duplicate_count: 0,
            no_fields_selected: false,
            anomalies: Vec::new(),
        });
    }

    #[cfg(test)]
    pub(in crate::session) fn has_retained_entries_for_test(&self) -> bool {
        !self.plan.root_entries.is_empty() || !self.plan.groups.is_empty()
    }

    pub(super) fn is_current(&self, vault: &Unlocked) -> bool {
        vault.snapshot == self.snapshot
    }

    pub(super) fn apply(&self, database: &mut Database) -> Result<(), WriteError> {
        apply_resolved_import(&self.plan, database).map(|_| ())
    }

    pub(super) fn event(&self, db: &Database) -> Option<save::Event> {
        let (target_group_id, target_group_name) = match &self.plan.destination {
            ImportDestination::NewGroup { name } => {
                let trimmed = name.trim();
                let id = db
                    .root()
                    .groups()
                    .filter(|group| group.name == trimmed)
                    .last()
                    .map(|group| group.id().uuid().to_string())
                    .unwrap_or_default();
                (id, trimmed.to_owned())
            }
            ImportDestination::ExistingHierarchy => {
                (db.root().id().uuid().to_string(), String::new())
            }
        };
        Some(save::Event::ImportSaved {
            reference: self.reference,
            imported_entries: self.plan.importable_entries as u64,
            imported_groups: self.plan.importable_groups as u64,
            target_group_id,
            target_group_name,
        })
    }
}

pub(super) struct StagedImportState {
    file_name: String,
    source: RawImportSource,
    mappings: Vec<(SlotId, TargetSlot)>,
    user_modified_mappings: bool,
    options: ImportOptions,
    default_new_group_name: String,
    preview: ImportPreview,
    plan: Arc<ResolvedImportPlan>,
}

pub(super) enum ImportInternalPhase {
    ChoosingFile,
    ReadingFile {
        reference: String,
        file_name: String,
    },
    Parsing {
        op_token: Token,
    },
    Staged(Box<StagedImportState>),
}

pub(in crate::session) struct PendingImport {
    token: Token,
    epoch: u64,
    snapshot: Token,
    op_id: u64,
    vault_id: Option<String>,
    phase: ImportInternalPhase,
}

impl PendingImport {
    fn is_busy(&self) -> bool {
        matches!(
            self.phase,
            ImportInternalPhase::ChoosingFile
                | ImportInternalPhase::ReadingFile { .. }
                | ImportInternalPhase::Parsing { .. }
        )
    }

    pub(in crate::session) fn retains(&self, reference: &str) -> bool {
        matches!(
            &self.phase,
            ImportInternalPhase::ReadingFile { reference: active, .. } if active == reference
        )
    }

    pub(in crate::session) fn revoke(self, state: &mut State, refs: &mut Vec<String>) {
        match self.phase {
            ImportInternalPhase::ChoosingFile => {
                state.files.receipt_diagnostics.remember(
                    self.token,
                    DiagnosticOp::VaultImport,
                    self.op_id,
                    self.vault_id,
                );
                state.tokens.retire(self.token, TokenOwner::RetiredFile);
            }
            ImportInternalPhase::ReadingFile { reference, .. } => {
                state.files.receipt_diagnostics.remember(
                    self.token,
                    DiagnosticOp::VaultImport,
                    self.op_id,
                    self.vault_id,
                );
                state.tokens.retire(self.token, TokenOwner::RetiredFile);
                refs.push(reference);
            }
            ImportInternalPhase::Parsing { .. } | ImportInternalPhase::Staged(_) => {}
        }
    }

    fn accepts(&self, token: Token, outcome: &Outcome) -> bool {
        self.token == token
            && matches!(
                (&self.phase, outcome),
                (
                    ImportInternalPhase::ChoosingFile,
                    Outcome::OpenFilePicked { .. }
                ) | (
                    ImportInternalPhase::ReadingFile { .. },
                    Outcome::FileRead { .. }
                )
            )
    }
}

pub(in crate::session) struct PendingVaultExport {
    pub(super) tx: ExportTx,
    pub(super) session: String,
    pub(super) epoch: u64,
    pub(super) snapshot: Token,
    pub(super) format: ExportFormat,
    pub(super) preparing: bool,
}

impl PendingVaultExport {
    pub(in crate::session) fn uses_grant(&self, grant: &str) -> bool {
        self.tx.uses_grant(grant)
    }

    pub(in crate::session) fn revoke(self, state: &mut State, reply: &mut Reply) {
        self.tx.revoke(state, reply);
    }
}

impl State {
    pub(super) fn claim_vault_export_effect(&mut self, token: Token) -> bool {
        let Some(vault) = self.unlocked.as_mut() else {
            return false;
        };
        let Some(export) = vault.pending_vault_export.as_ref() else {
            return false;
        };
        if export.preparing
            || export.tx.token != token
            || export.epoch != self.epoch
            || export.session != vault.workspace
            || export.snapshot != vault.snapshot
        {
            return false;
        }
        vault
            .pending_vault_export
            .as_mut()
            .is_some_and(|export| export.tx.claim(token))
    }
}

fn current_import_block(state: &State, vault: &Unlocked) -> Option<ImportBlockReason> {
    if workspace::write_restriction(state, vault).is_some() {
        Some(ImportBlockReason::ReadOnly)
    } else if state.active_save_block().is_some() {
        Some(ImportBlockReason::SaveConflict)
    } else if state.save_in_progress() {
        Some(ImportBlockReason::SaveInProgress)
    } else if vault.drafts.has_draft() {
        Some(ImportBlockReason::UnsavedEntryDraft)
    } else {
        None
    }
}

fn ensure_writable_for_import<'a>(
    state: &'a State,
    session: &str,
) -> Result<&'a Unlocked, TransferApiError> {
    if state.access.stopped {
        return Err(TransferApiError::Stale);
    }
    let vault = workspace::unlocked(state, session).map_err(|_| TransferApiError::Stale)?;
    if workspace::write_restriction(state, vault).is_some() {
        return Err(TransferApiError::ReadOnly);
    }
    if state.active_save_block().is_some() {
        return Err(TransferApiError::SaveBlocked);
    }
    if vault.drafts.has_draft() {
        return Err(TransferApiError::UnsavedDraft);
    }
    Ok(vault)
}

fn map_save_error(error: save::Error) -> TransferApiError {
    match error {
        save::Error::Busy | save::Error::Conflict => TransferApiError::Busy,
        save::Error::Stale => TransferApiError::Stale,
        save::Error::Unavailable => TransferApiError::ReadOnly,
        save::Error::ExternalModification | save::Error::OutcomeUncertain => {
            TransferApiError::SaveBlocked
        }
        save::Error::Unsupported => TransferApiError::Unsupported,
        _ => TransferApiError::NotReady,
    }
}

fn transfer_reason(error: TransferError) -> DiagnosticReason {
    match error {
        TransferError::UnrecognizedFormat | TransferError::KdbxFileUseVaultOpen => {
            DiagnosticReason::NotKdbx
        }
        TransferError::EmptySource | TransferError::Corrupted | TransferError::NotUtf8 => {
            DiagnosticReason::Corrupted
        }
        TransferError::EncryptedExportUnsupported | TransferError::UnsupportedVersion => {
            DiagnosticReason::UnsupportedVersion
        }
        TransferError::TooLarge => DiagnosticReason::TooLarge,
        TransferError::TooManyItems | TransferError::ResourceLimit => {
            DiagnosticReason::ResourceLimit
        }
        TransferError::WrongPassword => DiagnosticReason::WrongPassword,
        TransferError::InvalidKeyFile => DiagnosticReason::InvalidKeyFile,
        TransferError::EncodeFailed => DiagnosticReason::SaveFailed,
    }
}

fn import_outcome_token(outcome: &Outcome) -> Option<Token> {
    match outcome {
        Outcome::OpenFilePicked { token, .. } | Outcome::FileRead { token, .. } => Some(*token),
        _ => None,
    }
}

fn sanitize_picked_file_name(display_name: Option<&str>, reference: &str) -> String {
    let candidate = display_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| reference.rsplit(['/', '\\']).next().unwrap_or("import"));
    let trimmed = candidate.trim();
    if trimmed.is_empty() {
        "import".to_owned()
    } else {
        trimmed.to_owned()
    }
}

struct ParseJob {
    op_token: Token,
    epoch: u64,
    snapshot: Token,
    session: String,
    op_id: u64,
    vault_id: Option<String>,
    file_name: String,
    bytes: Zeroizing<Vec<u8>>,
    db: Arc<Database>,
    wall_ms: u64,
}

struct ExportEncodeJob {
    epoch: u64,
    snapshot: Token,
    session: String,
    format: ExportFormat,
    grant: keeva_platform::SaveGrant,
    db: Arc<Database>,
    raw_ciphertext: Option<Arc<Zeroizing<Vec<u8>>>>,
    digest: Zeroizing<[u8; 32]>,
    key_file: Option<Zeroizing<String>>,
}

impl Core {
    pub fn workspace_transfer_status(
        &self,
        session: &str,
    ) -> Result<TransferStatus, TransferApiError> {
        self.with(|state| {
            if state.access.stopped {
                return Err(TransferApiError::Stale);
            }
            let vault = workspace::unlocked(state, session).map_err(|_| TransferApiError::Stale)?;
            let (_, import_in_flight) = state.import_save_state(session);
            let import_phase = if import_in_flight {
                ImportPhase::Saving
            } else {
                match vault.pending_import.as_ref().map(|p| &p.phase) {
                    None => ImportPhase::Idle,
                    Some(ImportInternalPhase::ChoosingFile) => ImportPhase::Choosing,
                    Some(
                        ImportInternalPhase::ReadingFile { .. }
                        | ImportInternalPhase::Parsing { .. },
                    ) => ImportPhase::Reading,
                    Some(ImportInternalPhase::Staged(staged)) => ImportPhase::Staged {
                        preview: Box::new(staged.preview.clone()),
                    },
                }
            };
            let export_phase = match vault.pending_vault_export.as_ref() {
                None => ExportPhase::Idle,
                Some(export) if export.preparing => ExportPhase::Preparing,
                Some(export) => match export.tx.phase {
                    ExportTxPhase::Choosing => ExportPhase::Choosing,
                    ExportTxPhase::Writing { .. } => ExportPhase::Writing,
                },
            };
            let import_busy = import_in_flight
                || vault
                    .pending_import
                    .as_ref()
                    .is_some_and(PendingImport::is_busy);
            let export_busy = export_phase != ExportPhase::Idle;
            let import_block = current_import_block(state, vault);
            let can_import = import_block.is_none() && !import_busy && !export_busy;
            let can_export = !state.save_in_progress() && !import_busy && !export_busy;
            let csv_export_audit = audit_csv_export(&vault.database);
            Ok(TransferStatus {
                import_phase,
                export_phase,
                import_block,
                can_import,
                can_export,
                export_busy,
                csv_export_audit,
            })
        })
    }

    pub fn workspace_import_pick_file(&self, session: &str) -> Result<Reply, TransferApiError> {
        self.with(|state| {
            let vault = ensure_writable_for_import(state, session)?;
            if state.save_in_progress()
                || vault.pending_vault_export.is_some()
                || vault
                    .pending_import
                    .as_ref()
                    .is_some_and(PendingImport::is_busy)
            {
                return Err(TransferApiError::Busy);
            }
            let mut reply = Reply::default();
            if let Some(prev) = state
                .unlocked
                .as_mut()
                .and_then(|u| u.pending_import.take())
            {
                let mut refs = Vec::new();
                prev.revoke(state, &mut refs);
                self.release_access_refs(state, refs, &mut reply);
            }
            let op_id = self.diagnostics.next_op_id();
            let vault_id = state.access.target.as_ref().map(|v| v.id.clone());
            self.diagnostics.record(
                DiagnosticEvent::new(
                    DiagnosticLevel::INFO,
                    DiagnosticOp::VaultImport,
                    DiagnosticStage::Request,
                    DiagnosticOutcome::Started,
                    op_id,
                )
                .vault(vault_id.clone()),
            );
            let token = state.tokens.issue(TokenOwner::VaultImport);
            let epoch = state.epoch;
            let snapshot = state.unlocked.as_ref().expect("unlocked").snapshot;
            state.unlocked.as_mut().expect("unlocked").pending_import = Some(PendingImport {
                token,
                epoch,
                snapshot,
                op_id,
                vault_id,
                phase: ImportInternalPhase::ChoosingFile,
            });
            reply.effects.push(Effect::PickOpenFile {
                token,
                extensions: Vec::new(),
            });
            reply.events.push(Event::ImportChanged);
            Ok(reply)
        })
    }

    pub fn workspace_import_set_slot_target(
        &self,
        session: &str,
        slot_id: SlotId,
        target: TargetSlot,
    ) -> Result<ImportPreview, TransferApiError> {
        self.with(|state| {
            ensure_writable_for_import(state, session)?;
            if state.save_in_progress() {
                return Err(TransferApiError::Busy);
            }
            let vault = state.unlocked.as_mut().ok_or(TransferApiError::Stale)?;
            let db = Arc::clone(&vault.database);
            let Some(PendingImport {
                phase: ImportInternalPhase::Staged(staged),
                ..
            }) = vault.pending_import.as_mut()
            else {
                return Err(TransferApiError::NotReady);
            };
            let Some(slot) = staged.source.slots.iter().find(|s| s.id == slot_id) else {
                return Err(TransferApiError::InvalidSlot);
            };
            if slot.unimportable.is_some() || !slot.allowed_targets.contains(&target) {
                return Err(TransferApiError::InvalidSlot);
            }
            if !apply_slot_target(&mut staged.mappings, slot_id, target) {
                return Err(TransferApiError::InvalidSlot);
            }
            staged.user_modified_mappings = true;
            let (mut preview, plan) = build_import_preview(
                &staged.file_name,
                &staged.source,
                &staged.mappings,
                &staged.options,
                &staged.default_new_group_name,
                &db,
            )
            .map_err(|_| TransferApiError::NotReady)?;
            preview.mapping_modified = true;
            staged.preview = preview.clone();
            staged.plan = Arc::new(plan);
            Ok(preview)
        })
    }

    pub fn workspace_import_reset_mappings(
        &self,
        session: &str,
    ) -> Result<ImportPreview, TransferApiError> {
        self.with(|state| {
            ensure_writable_for_import(state, session)?;
            if state.save_in_progress() {
                return Err(TransferApiError::Busy);
            }
            let vault = state.unlocked.as_mut().ok_or(TransferApiError::Stale)?;
            let db = Arc::clone(&vault.database);
            let Some(PendingImport {
                phase: ImportInternalPhase::Staged(staged),
                ..
            }) = vault.pending_import.as_mut()
            else {
                return Err(TransferApiError::NotReady);
            };
            staged.mappings = default_slot_mappings(&staged.source.slots);
            staged.user_modified_mappings = false;
            let (preview, plan) = build_import_preview(
                &staged.file_name,
                &staged.source,
                &staged.mappings,
                &staged.options,
                &staged.default_new_group_name,
                &db,
            )
            .map_err(|_| TransferApiError::NotReady)?;
            staged.preview = preview.clone();
            staged.plan = Arc::new(plan);
            Ok(preview)
        })
    }

    pub fn workspace_import_set_csv_has_header(
        &self,
        session: &str,
        has_header: bool,
    ) -> Result<ImportPreview, TransferApiError> {
        self.with(|state| {
            ensure_writable_for_import(state, session)?;
            if state.save_in_progress() {
                return Err(TransferApiError::Busy);
            }
            let vault = state.unlocked.as_mut().ok_or(TransferApiError::Stale)?;
            let db = Arc::clone(&vault.database);
            let Some(PendingImport {
                phase: ImportInternalPhase::Staged(staged),
                ..
            }) = vault.pending_import.as_mut()
            else {
                return Err(TransferApiError::NotReady);
            };
            let Some(table) = staged.source.csv_table.as_ref() else {
                return Err(TransferApiError::InvalidSlot);
            };
            let was_modified = staged.user_modified_mappings
                || is_mapping_modified(&staged.source.slots, &staged.mappings);
            let new_source = rebuild_csv_with_header(table, has_header)
                .map_err(|_| TransferApiError::NotReady)?;
            if !was_modified {
                staged.mappings = default_slot_mappings(&new_source.slots);
            }
            staged.source = new_source;
            staged.options.csv_has_header = has_header;
            let (mut preview, plan) = build_import_preview(
                &staged.file_name,
                &staged.source,
                &staged.mappings,
                &staged.options,
                &staged.default_new_group_name,
                &db,
            )
            .map_err(|_| TransferApiError::NotReady)?;
            preview.mapping_modified |= staged.user_modified_mappings;
            staged.preview = preview.clone();
            staged.plan = Arc::new(plan);
            Ok(preview)
        })
    }

    pub fn workspace_import_set_options(
        &self,
        session: &str,
        destination: ImportDestination,
        skip_exact_duplicates: bool,
    ) -> Result<ImportPreview, TransferApiError> {
        self.with(|state| {
            ensure_writable_for_import(state, session)?;
            if state.save_in_progress() {
                return Err(TransferApiError::Busy);
            }
            let vault = state.unlocked.as_mut().ok_or(TransferApiError::Stale)?;
            let db = Arc::clone(&vault.database);
            let Some(PendingImport {
                phase: ImportInternalPhase::Staged(staged),
                ..
            }) = vault.pending_import.as_mut()
            else {
                return Err(TransferApiError::NotReady);
            };
            let normalized_dest = match destination {
                ImportDestination::NewGroup { name } => {
                    let trimmed = name.trim();
                    ImportDestination::NewGroup {
                        name: if trimmed.is_empty() {
                            staged.default_new_group_name.clone()
                        } else {
                            trimmed.to_owned()
                        },
                    }
                }
                ImportDestination::ExistingHierarchy => ImportDestination::ExistingHierarchy,
            };
            staged.options.destination = normalized_dest;
            staged.options.skip_exact_duplicates = skip_exact_duplicates;
            let (mut preview, plan) = build_import_preview(
                &staged.file_name,
                &staged.source,
                &staged.mappings,
                &staged.options,
                &staged.default_new_group_name,
                &db,
            )
            .map_err(|_| TransferApiError::NotReady)?;
            preview.mapping_modified |= staged.user_modified_mappings;
            staged.preview = preview.clone();
            staged.plan = Arc::new(plan);
            Ok(preview)
        })
    }

    pub fn workspace_import_cancel(&self, session: &str) -> Result<Reply, TransferApiError> {
        self.with(|state| {
            if state.access.stopped {
                return Err(TransferApiError::Stale);
            }
            let _ = workspace::unlocked(state, session).map_err(|_| TransferApiError::Stale)?;
            let (has_import_save, import_in_flight) = state.import_save_state(session);
            if import_in_flight {
                return Err(TransferApiError::Busy);
            }
            let mut reply = Reply::default();
            let mut emitted_change = false;
            if has_import_save
                && let Some(unresolved) = state
                    .save
                    .pending
                    .take_if(|pending| pending.is_unresolved())
            {
                state.note_save_block(unresolved.library(), save::SaveBlockKind::OutcomeUncertain);
                emitted_change = true;
            }
            if let Some(pending) = state
                .unlocked
                .as_mut()
                .and_then(|u| u.pending_import.take())
            {
                self.diagnostics.record(
                    DiagnosticEvent::new(
                        DiagnosticLevel::INFO,
                        DiagnosticOp::VaultImport,
                        DiagnosticStage::RustDecision,
                        DiagnosticOutcome::Cancelled,
                        pending.op_id,
                    )
                    .vault(pending.vault_id.clone()),
                );
                let mut refs = Vec::new();
                pending.revoke(state, &mut refs);
                self.release_access_refs(state, refs, &mut reply);
                emitted_change = true;
            }
            if emitted_change {
                reply.events.push(Event::ImportChanged);
            }
            Ok(reply)
        })
    }

    pub fn workspace_commit_import(
        &self,
        session: &str,
        group_name_override: Option<String>,
    ) -> Result<Reply, TransferApiError> {
        self.with(|state| {
            ensure_writable_for_import(state, session)?;
            if let Some(reply) = self
                .retry_import_save(state, session)
                .map_err(map_save_error)?
            {
                return Ok(reply);
            }
            if state.save_in_progress() {
                return Err(TransferApiError::Busy);
            }
            let (snapshot, plan) = {
                let vault = state.unlocked.as_mut().ok_or(TransferApiError::Stale)?;
                let snapshot = vault.snapshot;
                let db = Arc::clone(&vault.database);
                let Some(PendingImport {
                    phase: ImportInternalPhase::Staged(staged),
                    ..
                }) = vault.pending_import.as_mut()
                else {
                    return Err(TransferApiError::NotReady);
                };
                if let (Some(raw_override), ImportDestination::NewGroup { .. }) =
                    (group_name_override, &staged.options.destination)
                {
                    let trimmed = raw_override.trim();
                    if trimmed.chars().any(char::is_control) || trimmed.len() > 4096 {
                        return Err(TransferApiError::InvalidSlot);
                    }
                    let final_name = if trimmed.is_empty() {
                        staged.default_new_group_name.clone()
                    } else {
                        trimmed.to_owned()
                    };
                    if staged.options.destination
                        != (ImportDestination::NewGroup {
                            name: final_name.clone(),
                        })
                    {
                        staged.options.destination =
                            ImportDestination::NewGroup { name: final_name };
                        let (mut preview, rebuilt) = build_import_preview(
                            &staged.file_name,
                            &staged.source,
                            &staged.mappings,
                            &staged.options,
                            &staged.default_new_group_name,
                            &db,
                        )
                        .map_err(|_| TransferApiError::NotReady)?;
                        preview.mapping_modified |= staged.user_modified_mappings;
                        staged.preview = preview;
                        staged.plan = Arc::new(rebuilt);
                    }
                }
                if staged.plan.no_fields_selected || staged.plan.importable_entries == 0 {
                    return Err(TransferApiError::NotReady);
                }
                (snapshot, Arc::clone(&staged.plan))
            };
            let reference = state.token();
            let op = ImportOperation {
                reference,
                snapshot,
                plan,
            };
            self.start_import_save(state, session, op)
                .map_err(map_save_error)
        })
    }

    pub fn workspace_export_vault(
        &self,
        session: &str,
        format: ExportFormat,
        current_password: Option<Zeroizing<String>>,
    ) -> Result<Reply, TransferApiError> {
        self.with(|state| {
            if state.access.stopped {
                return Err(TransferApiError::Stale);
            }
            let vault = workspace::unlocked(state, session).map_err(|_| TransferApiError::Stale)?;
            if state.save_in_progress()
                || vault.pending_vault_export.is_some()
                || vault
                    .pending_import
                    .as_ref()
                    .is_some_and(PendingImport::is_busy)
            {
                return Err(TransferApiError::Busy);
            }
            if format == ExportFormat::Csv {
                let Some(password) = current_password else {
                    return Err(TransferApiError::WrongPassword);
                };
                if password.is_empty() {
                    return Err(TransferApiError::WrongPassword);
                }
                let candidate: Zeroizing<[u8; 32]> =
                    Zeroizing::new(Sha256::digest(password.as_bytes()).into());
                if !constant_time_eq_32(&candidate, &vault.digest) {
                    return Err(TransferApiError::WrongPassword);
                }
            }
            let vault_display_name = vault
                .database
                .meta
                .database_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    state
                        .access
                        .target
                        .as_ref()
                        .and_then(|t| t.display_name.as_deref().or(t.file_name.as_deref()))
                });
            let suggested_name =
                suggested_export_file_name(vault_display_name, self.clock.wall_ms(), format);
            let ext = match format {
                ExportFormat::Kdbx => "kdbx",
                ExportFormat::Csv => "csv",
            };
            let op_id = self.diagnostics.next_op_id();
            let vault_id = state.access.target.as_ref().map(|v| v.id.clone());
            self.diagnostics.record(
                DiagnosticEvent::new(
                    DiagnosticLevel::INFO,
                    DiagnosticOp::VaultExport,
                    DiagnosticStage::Request,
                    DiagnosticOutcome::Started,
                    op_id,
                )
                .vault(vault_id.clone()),
            );
            let (tx, effect) = ExportTx::begin(
                state,
                TokenOwner::VaultExport,
                DiagnosticOp::VaultExport,
                op_id,
                vault_id,
                suggested_name,
                vec![ext.to_owned()],
            );
            let epoch = state.epoch;
            let vault = state.unlocked.as_mut().ok_or(TransferApiError::Stale)?;
            let snapshot = vault.snapshot;
            vault.pending_vault_export = Some(PendingVaultExport {
                tx,
                session: session.to_owned(),
                epoch,
                snapshot,
                format,
                preparing: false,
            });
            Ok(Reply {
                http_tasks: Vec::new(),
                effects: vec![effect],
                events: vec![Event::ImportChanged],
            })
        })
    }

    pub(super) fn report_vault_import_receipt(
        &self,
        outcome: Outcome,
        system_error: Option<SystemErrorDetail>,
    ) -> Reply {
        let mut reply = Reply::default();
        let mut parse_job: Option<ParseJob> = None;

        self.with(|state| {
            let Some(token) = import_outcome_token(&outcome) else {
                return;
            };
            let accepted = state.unlocked.as_ref().is_some_and(|vault| {
                vault
                    .pending_import
                    .as_ref()
                    .is_some_and(|pending| pending.accepts(token, &outcome))
            });
            if !accepted {
                self.release_late_file_receipt(state, token, outcome, system_error, &mut reply);
                return;
            }
            state.tokens.remove(token);
            let pending = state
                .unlocked
                .as_mut()
                .and_then(|vault| vault.pending_import.take())
                .expect("accepted pending import");

            if pending.epoch != state.epoch
                || state
                    .unlocked
                    .as_ref()
                    .is_none_or(|vault| vault.snapshot != pending.snapshot)
            {
                if let Outcome::OpenFilePicked {
                    result: Ok(Some(sel)),
                    ..
                } = outcome
                {
                    self.release_access_refs(state, vec![sel.reference], &mut reply);
                } else if let ImportInternalPhase::ReadingFile { reference, .. } = pending.phase {
                    self.release_access_refs(state, vec![reference], &mut reply);
                }
                return;
            }

            match (pending.phase, outcome) {
                (ImportInternalPhase::ChoosingFile, Outcome::OpenFilePicked { result, .. }) => {
                    match result {
                        Ok(Some(selection)) => {
                            self.diagnostics.record(
                                DiagnosticEvent::new(
                                    DiagnosticLevel::INFO,
                                    DiagnosticOp::VaultImport,
                                    DiagnosticStage::OsOutcome,
                                    DiagnosticOutcome::Succeeded,
                                    pending.op_id,
                                )
                                .vault(pending.vault_id.clone()),
                            );
                            let file_name = sanitize_picked_file_name(
                                selection.display_name.as_deref(),
                                &selection.reference,
                            );
                            let read_token = state.tokens.issue(TokenOwner::VaultImport);
                            let reference = selection.reference;
                            state.unlocked.as_mut().expect("unlocked").pending_import =
                                Some(PendingImport {
                                    token: read_token,
                                    epoch: pending.epoch,
                                    snapshot: pending.snapshot,
                                    op_id: pending.op_id,
                                    vault_id: pending.vault_id,
                                    phase: ImportInternalPhase::ReadingFile {
                                        reference: reference.clone(),
                                        file_name,
                                    },
                                });
                            reply.effects.push(Effect::ReadFile {
                                token: read_token,
                                reference,
                                max_bytes: MAX_IMPORT_ARCHIVE_BYTES as u64,
                            });
                            reply.events.push(Event::ImportChanged);
                        }
                        Ok(None) => {
                            self.diagnostics.record(
                                DiagnosticEvent::new(
                                    DiagnosticLevel::INFO,
                                    DiagnosticOp::VaultImport,
                                    DiagnosticStage::OsOutcome,
                                    DiagnosticOutcome::Cancelled,
                                    pending.op_id,
                                )
                                .vault(pending.vault_id),
                            );
                            reply.events.push(Event::ImportChanged);
                        }
                        Err(error) => {
                            self.diagnostics.record(
                                DiagnosticEvent::new(
                                    DiagnosticLevel::ERROR,
                                    DiagnosticOp::VaultImport,
                                    DiagnosticStage::OsOutcome,
                                    DiagnosticOutcome::Failed,
                                    pending.op_id,
                                )
                                .vault(pending.vault_id)
                                .reason(Some(reason_from_file_error(error)))
                                .system_error(system_error),
                            );
                            reply
                                .events
                                .push(Event::ImportFailed(TransferFailure::File(error)));
                            reply.events.push(Event::ImportChanged);
                        }
                    }
                }
                (
                    ImportInternalPhase::ReadingFile {
                        reference,
                        file_name,
                    },
                    Outcome::FileRead { result, .. },
                ) => {
                    self.release_access_refs(state, vec![reference], &mut reply);
                    match result {
                        Ok(file_read) => {
                            let op_token = state.token();
                            let vault = state.unlocked.as_mut().expect("unlocked");
                            let session = vault.workspace.clone();
                            let db = Arc::clone(&vault.database);
                            vault.pending_import = Some(PendingImport {
                                token: op_token,
                                epoch: pending.epoch,
                                snapshot: pending.snapshot,
                                op_id: pending.op_id,
                                vault_id: pending.vault_id.clone(),
                                phase: ImportInternalPhase::Parsing { op_token },
                            });
                            parse_job = Some(ParseJob {
                                op_token,
                                epoch: pending.epoch,
                                snapshot: pending.snapshot,
                                session,
                                op_id: pending.op_id,
                                vault_id: pending.vault_id,
                                file_name,
                                bytes: file_read.bytes,
                                db,
                                wall_ms: self.clock.wall_ms(),
                            });
                        }
                        Err(error) => {
                            self.diagnostics.record(
                                DiagnosticEvent::new(
                                    DiagnosticLevel::ERROR,
                                    DiagnosticOp::VaultImport,
                                    DiagnosticStage::OsOutcome,
                                    DiagnosticOutcome::Failed,
                                    pending.op_id,
                                )
                                .vault(pending.vault_id)
                                .reason(Some(reason_from_file_error(error)))
                                .system_error(system_error),
                            );
                            reply
                                .events
                                .push(Event::ImportFailed(TransferFailure::File(error)));
                            reply.events.push(Event::ImportChanged);
                        }
                    }
                }
                _ => {}
            }
        });

        if let Some(job) = parse_job {
            self.finish_parse_job(job, &mut reply);
        }

        reply
    }

    fn finish_parse_job(&self, job: ParseJob, reply: &mut Reply) {
        let parsed_result =
            parse_import_source(&job.bytes, Some(&job.file_name)).and_then(|source| {
                let default_new_group_name = unique_import_group_name(&job.db, job.wall_ms);
                let csv_has_header = match source.kind {
                    crate::transfer::SourceKind::Csv { has_header, .. } => has_header,
                    _ => true,
                };
                let mappings = default_slot_mappings(&source.slots);
                let options = ImportOptions {
                    csv_has_header,
                    destination: ImportDestination::NewGroup {
                        name: default_new_group_name.clone(),
                    },
                    skip_exact_duplicates: true,
                };
                let (preview, plan) = build_import_preview(
                    &job.file_name,
                    &source,
                    &mappings,
                    &options,
                    &default_new_group_name,
                    &job.db,
                )?;
                Ok(StagedImportState {
                    file_name: job.file_name,
                    source,
                    mappings,
                    user_modified_mappings: false,
                    options,
                    default_new_group_name,
                    preview,
                    plan: Arc::new(plan),
                })
            });

        self.with(|state| {
            if state.epoch != job.epoch {
                return;
            }
            let Some(vault) = state
                .unlocked
                .as_mut()
                .filter(|v| v.workspace == job.session && v.snapshot == job.snapshot)
            else {
                return;
            };
            let matches_job = vault.pending_import.as_ref().is_some_and(|pending| {
                matches!(
                    pending.phase,
                    ImportInternalPhase::Parsing { op_token } if op_token == job.op_token
                )
            });
            if !matches_job {
                return;
            }
            match parsed_result {
                Ok(staged) => {
                    self.diagnostics.record(
                        DiagnosticEvent::new(
                            DiagnosticLevel::INFO,
                            DiagnosticOp::VaultImport,
                            DiagnosticStage::RustDecision,
                            DiagnosticOutcome::Succeeded,
                            job.op_id,
                        )
                        .vault(job.vault_id.clone()),
                    );
                    vault.pending_import = Some(PendingImport {
                        token: job.op_token,
                        epoch: job.epoch,
                        snapshot: job.snapshot,
                        op_id: job.op_id,
                        vault_id: job.vault_id,
                        phase: ImportInternalPhase::Staged(Box::new(staged)),
                    });
                    reply.events.push(Event::ImportChanged);
                }
                Err(err) => {
                    vault.pending_import = None;
                    self.diagnostics.record(
                        DiagnosticEvent::new(
                            DiagnosticLevel::WARN,
                            DiagnosticOp::VaultImport,
                            DiagnosticStage::RustDecision,
                            DiagnosticOutcome::Failed,
                            job.op_id,
                        )
                        .vault(job.vault_id)
                        .reason(Some(transfer_reason(err))),
                    );
                    reply
                        .events
                        .push(Event::ImportFailed(TransferFailure::Transfer(err)));
                    reply.events.push(Event::ImportChanged);
                }
            }
        });
    }

    pub(super) fn report_vault_export_receipt(
        &self,
        outcome: Outcome,
        system_error: Option<SystemErrorDetail>,
    ) -> Reply {
        let mut reply = Reply::default();
        let mut encode_job: Option<ExportEncodeJob> = None;

        self.with(|state| {
            let Some(token) = ExportTx::outcome_token(&outcome) else {
                return;
            };
            let pending = state.unlocked.as_mut().and_then(|vault| {
                vault
                    .pending_vault_export
                    .take_if(|export| !export.preparing && export.tx.accepts(token, &outcome))
            });
            let Some(mut export) = pending else {
                self.release_late_file_receipt(state, token, outcome, system_error, &mut reply);
                return;
            };
            match outcome {
                Outcome::SaveFilePicked { .. } => {
                    match export.tx.settle_pick(
                        self,
                        state,
                        DiagnosticStage::OsOutcome,
                        outcome,
                        system_error,
                    ) {
                        PickedOutcome::Picked(grant) => {
                            let valid = state.epoch == export.epoch
                                && state.unlocked.as_ref().is_some_and(|v| {
                                    v.workspace == export.session && v.snapshot == export.snapshot
                                });
                            if !valid {
                                export.tx.abort_before_write(
                                    self,
                                    state,
                                    grant.token,
                                    DiagnosticReason::StaleSession,
                                    &mut reply,
                                );
                                return;
                            }
                            let vault = state.unlocked.as_mut().expect("active vault");
                            let db = Arc::clone(&vault.database);
                            let raw_ciphertext = vault.raw_ciphertext.clone();
                            let digest = vault.digest.clone();
                            let key_file = vault.key_file.clone();
                            export.preparing = true;
                            encode_job = Some(ExportEncodeJob {
                                epoch: export.epoch,
                                snapshot: export.snapshot,
                                session: export.session.clone(),
                                format: export.format,
                                grant,
                                db,
                                raw_ciphertext,
                                digest,
                                key_file,
                            });
                            vault.pending_vault_export = Some(export);
                            reply.events.push(Event::ImportChanged);
                        }
                        PickedOutcome::Cancelled => {
                            reply.events.push(Event::ImportChanged);
                        }
                        PickedOutcome::Failed(error) => {
                            reply
                                .events
                                .push(Event::VaultExportFailed(TransferFailure::File(error)));
                            reply.events.push(Event::ImportChanged);
                        }
                    }
                }
                Outcome::NewFileWritten { .. } => {
                    let format = export.format;
                    match export.tx.settle_write(
                        self,
                        state,
                        DiagnosticStage::OsOutcome,
                        outcome,
                        system_error,
                        &mut reply,
                    ) {
                        WriteOutcome::Succeeded => {
                            reply.events.push(Event::VaultExported(format));
                            reply.events.push(Event::ImportChanged);
                        }
                        WriteOutcome::OutcomeUncertain(error) | WriteOutcome::Failed(error) => {
                            reply
                                .events
                                .push(Event::VaultExportFailed(TransferFailure::File(error)));
                            reply.events.push(Event::ImportChanged);
                        }
                    }
                }
                _ => {}
            }
        });

        if let Some(job) = encode_job {
            self.finish_export_encode_job(job, &mut reply);
        }

        reply
    }

    fn finish_export_encode_job(&self, job: ExportEncodeJob, reply: &mut Reply) {
        let encoded = match job.format {
            ExportFormat::Csv => Ok(export_csv(&job.db)),
            ExportFormat::Kdbx => export_kdbx4_with_certified_source(
                &job.db,
                job.raw_ciphertext.as_deref().map(|v| v.as_slice()),
                &job.digest,
                job.key_file.as_deref().map(String::as_str),
            ),
        };

        self.with(|state| {
            let live = state.unlocked.as_mut().and_then(|vault| {
                if state.epoch != job.epoch
                    || vault.workspace != job.session
                    || vault.snapshot != job.snapshot
                {
                    return None;
                }
                vault
                    .pending_vault_export
                    .take_if(|export| export.preparing && export.format == job.format)
            });
            let Some(mut export) = live else {
                reply.effects.push(Effect::DiscardSaveGrant {
                    grant: job.grant.token,
                });
                return;
            };
            export.preparing = false;
            match encoded {
                Ok(bytes) => {
                    self.diagnostics.record(
                        DiagnosticEvent::new(
                            DiagnosticLevel::INFO,
                            DiagnosticOp::VaultExport,
                            DiagnosticStage::RustDecision,
                            DiagnosticOutcome::Started,
                            export.tx.op_id,
                        )
                        .vault(export.tx.vault_id.clone()),
                    );
                    let write_token =
                        export
                            .tx
                            .start_write(state, TokenOwner::VaultExport, &job.grant);
                    state
                        .unlocked
                        .as_mut()
                        .expect("active vault")
                        .pending_vault_export = Some(export);
                    reply.effects.push(Effect::WriteNewFile {
                        token: write_token,
                        grant: job.grant.token,
                        bytes,
                    });
                    reply.events.push(Event::ImportChanged);
                }
                Err(error) => {
                    export.tx.abort_before_write(
                        self,
                        state,
                        job.grant.token,
                        transfer_reason(error),
                        reply,
                    );
                    reply
                        .events
                        .push(Event::VaultExportFailed(TransferFailure::Transfer(error)));
                    reply.events.push(Event::ImportChanged);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    use keeva_platform::{
        CreatedFile, Effect, FileIdentity, FileRead, FileSelection, MemoryAppStorage, Outcome,
        SaveGrant,
    };
    use zeroize::Zeroizing;

    use super::*;
    use crate::{AccessIntent, Clock, draft};

    struct ManualClock(AtomicU64);

    impl Clock for ManualClock {
        fn wall_ms(&self) -> u64 {
            self.0.load(Ordering::SeqCst)
        }
        fn monotonic_ms(&self) -> u64 {
            self.0.load(Ordering::SeqCst)
        }
    }

    const PASSWORD: &str = "synthetic-transfer-session-pw";

    fn file_id(value: &str) -> FileIdentity {
        FileIdentity {
            scope: "local".into(),
            value: value.into(),
        }
    }

    fn setup_unlocked_session(initial_ms: u64) -> (Core, Arc<ManualClock>, String, Vec<u8>) {
        let clock = Arc::new(ManualClock(AtomicU64::new(initial_ms)));
        let core = Core::with_config_and_clock(
            crate::CoreConfig::default(),
            Arc::clone(&clock) as Arc<dyn Clock>,
        );
        core.start(Arc::new(MemoryAppStorage::new()));

        let create = core.create_vault("个人密码库", PASSWORD, false);
        let [
            Effect::PickSaveFile {
                token: save_tok, ..
            },
        ] = create.effects.as_slice()
        else {
            panic!("expected PickSaveFile");
        };
        let write_reply = core.report(
            Outcome::SaveFilePicked {
                token: *save_tok,
                result: Ok(Some(SaveGrant {
                    token: "vault-grant".into(),
                    display_name: Some("个人密码库.kdbx".into()),
                    directory: None,
                    destination_identity: None,
                })),
            },
            initial_ms,
        );
        let [
            Effect::WriteNewFile {
                token: write_tok,
                bytes: vault_bytes,
                ..
            },
        ] = write_reply.effects.as_slice()
        else {
            panic!("expected WriteNewFile");
        };
        let vault_raw = vault_bytes.to_vec();
        assert!(core.claim_effect(*write_tok));
        let finish_create = core.report(
            Outcome::NewFileWritten {
                token: *write_tok,
                result: Ok(CreatedFile {
                    reference: "vault-ref".into(),
                    display_name: Some("个人密码库.kdbx".into()),
                    directory: None,
                    identity: Some(file_id("id-1")),
                }),
            },
            initial_ms,
        );
        let [Effect::ReadFile { token: rb_tok, .. }] = finish_create.effects.as_slice() else {
            panic!("expected ReadFile readback");
        };
        let created = core.report(
            Outcome::FileRead {
                token: *rb_tok,
                result: Ok(FileRead {
                    bytes: Zeroizing::new(vault_raw.clone()),
                    identity: Some(file_id("id-1")),
                    writable: Some(true),
                }),
            },
            initial_ms,
        );
        assert!(created.events.contains(&Event::Created));

        let vault_id = core.access_view().target.unwrap().id;
        let unlock = core.submit_access_at(
            AccessIntent::UnlockWithPassword {
                id: vault_id,
                secret: Zeroizing::new(PASSWORD.to_owned()),
            },
            initial_ms,
        );
        let [
            Effect::ReadFile {
                token: open_tok, ..
            },
        ] = unlock.effects.as_slice()
        else {
            panic!("expected unlock ReadFile");
        };
        let unlocked = core.report(
            Outcome::FileRead {
                token: *open_tok,
                result: Ok(FileRead {
                    bytes: Zeroizing::new(vault_raw.clone()),
                    identity: Some(file_id("id-1")),
                    writable: Some(true),
                }),
            },
            initial_ms,
        );
        assert!(unlocked.events.contains(&Event::Unlocked));
        let session = core.workspace_start(1).unwrap().session;
        (core, clock, session, vault_raw)
    }

    #[test]
    fn unsaved_draft_blocks_import_and_kdbx_magic_reports_open_guidance() {
        // 2026-12-26T23:59:00Z
        let (core, _clock, session, vault_raw) = setup_unlocked_session(1_798_329_540_000);

        let draft_view = core
            .begin_draft(
                &session,
                draft::Target::New {
                    template: draft::Template::Login,
                    group: None,
                },
            )
            .unwrap();
        let status = core.workspace_transfer_status(&session).unwrap();
        assert_eq!(
            status.import_block,
            Some(ImportBlockReason::UnsavedEntryDraft)
        );
        assert!(!status.can_import);
        assert!(status.can_export);
        assert_eq!(
            core.workspace_import_pick_file(&session).unwrap_err(),
            TransferApiError::UnsavedDraft
        );

        core.discard_draft(&session, &draft_view.revision).unwrap();
        let status = core.workspace_transfer_status(&session).unwrap();
        assert_eq!(status.import_block, None);
        assert!(status.can_import);

        // Picking a .kdbx file returns KdbxFileUseVaultOpen
        let pick = core.workspace_import_pick_file(&session).unwrap();
        let [
            Effect::PickOpenFile {
                token: pick_tok, ..
            },
        ] = pick.effects.as_slice()
        else {
            panic!("expected PickOpenFile");
        };
        let picked = core.report_now(Outcome::OpenFilePicked {
            token: *pick_tok,
            result: Ok(Some(FileSelection {
                reference: "other-ref".into(),
                display_name: Some("Other.kdbx".into()),
                directory: None,
                writable: Some(true),
            })),
        });
        let [
            Effect::ReadFile {
                token: read_tok, ..
            },
        ] = picked.effects.as_slice()
        else {
            panic!("expected ReadFile");
        };
        let read_reply = core.report_now(Outcome::FileRead {
            token: *read_tok,
            result: Ok(FileRead {
                bytes: Zeroizing::new(vault_raw),
                identity: None,
                writable: Some(true),
            }),
        });
        assert!(
            read_reply
                .events
                .contains(&Event::ImportFailed(TransferFailure::Transfer(
                    TransferError::KdbxFileUseVaultOpen
                )))
        );
        assert_eq!(
            core.workspace_transfer_status(&session)
                .unwrap()
                .import_phase,
            ImportPhase::Idle
        );
    }

    #[test]
    fn staged_csv_supports_slot_exclusivity_header_toggle_midnight_lock_and_commit() {
        // 2026-12-26T23:59:50Z (10s before UTC midnight)
        let (core, clock, session, mut vault_raw) = setup_unlocked_session(1_798_329_590_000);

        let csv_payload = b"name,url,username,password,timeLastUsed\nCloudflare,https://dash.cloudflare.com,ops@example.com,synthetic-cf-pw,1735190400\n\n   ,  , , , \nGitHub,https://github.com,dev@example.com,synthetic-gh-pw,1735190500\n";

        let pick = core.workspace_import_pick_file(&session).unwrap();
        let [
            Effect::PickOpenFile {
                token: pick_tok, ..
            },
        ] = pick.effects.as_slice()
        else {
            panic!("expected PickOpenFile");
        };
        let picked = core.report_now(Outcome::OpenFilePicked {
            token: *pick_tok,
            result: Ok(Some(FileSelection {
                reference: "csv-ref".into(),
                display_name: Some("Chrome 密码.csv".into()),
                directory: None,
                writable: Some(true),
            })),
        });
        let [
            Effect::ReadFile {
                token: read_tok, ..
            },
        ] = picked.effects.as_slice()
        else {
            panic!("expected ReadFile");
        };
        let staged_reply = core.report_now(Outcome::FileRead {
            token: *read_tok,
            result: Ok(FileRead {
                bytes: Zeroizing::new(csv_payload.to_vec()),
                identity: None,
                writable: Some(true),
            }),
        });
        assert!(staged_reply.events.contains(&Event::ImportChanged));

        let status = core.workspace_transfer_status(&session).unwrap();
        let ImportPhase::Staged { preview } = status.import_phase else {
            panic!("expected Staged phase");
        };
        assert_eq!(preview.file_name, "Chrome 密码.csv");
        assert_eq!(preview.default_new_group_name, "导入 · 2026-12-26");
        assert_eq!(preview.importable_entries, 2);
        assert!(!preview.mapping_modified);
        // Secret password sample must be masked
        assert_eq!(
            preview.slots[3].sample.as_deref(),
            Some(crate::transfer::REDACTED_SAMPLE)
        );

        // 1-to-1 single-slot displacement: assigning slot 4 (timeLastUsed) to Username displaces slot 2 to Ignore
        let updated = core
            .workspace_import_set_slot_target(&session, SlotId(4), TargetSlot::Username)
            .unwrap();
        assert!(updated.mapping_modified);
        assert_eq!(updated.slots[4].target, TargetSlot::Username);
        assert_eq!(updated.slots[2].target, TargetSlot::Ignore);

        // Reset restores defaults
        let reset = core.workspace_import_reset_mappings(&session).unwrap();
        assert!(!reset.mapping_modified);
        assert_eq!(reset.slots[2].target, TargetSlot::Username);
        assert_eq!(reset.slots[4].target, TargetSlot::Ignore);

        // Toggle csv_has_header off includes row 1 as data (3 rows total) and labels columns 第 N 列
        let no_hdr = core
            .workspace_import_set_csv_has_header(&session, false)
            .unwrap();
        assert!(!no_hdr.csv_has_header);
        assert_eq!(no_hdr.slots[0].label, "第 1 列");
        assert_eq!(no_hdr.importable_entries, 3);

        // Toggle csv_has_header back on
        let with_hdr = core
            .workspace_import_set_csv_has_header(&session, true)
            .unwrap();
        assert_eq!(with_hdr.importable_entries, 2);

        // Cross UTC midnight into 2026-12-27 before committing: locked group name must NOT drift!
        clock.0.store(1_798_329_660_000, Ordering::SeqCst);

        let commit = core.workspace_commit_import(&session, None).unwrap();
        let [Effect::ReadFile { token: pre_tok, .. }] = commit.effects.as_slice() else {
            panic!("expected precheck ReadFile");
        };
        let replace = core.report_now(Outcome::FileRead {
            token: *pre_tok,
            result: Ok(FileRead {
                bytes: Zeroizing::new(vault_raw.clone()),
                identity: Some(file_id("id-1")),
                writable: Some(true),
            }),
        });
        let [
            Effect::AtomicReplace {
                token: rep_tok,
                bytes: new_bytes,
                ..
            },
        ] = replace.effects.as_slice()
        else {
            panic!("expected AtomicReplace");
        };
        vault_raw = new_bytes.to_vec();
        assert!(core.claim_effect(*rep_tok));
        let rb = core.report_now(Outcome::FileReplaced {
            token: *rep_tok,
            result: Ok(Some(file_id("id-2"))),
        });
        let [Effect::ReadFile { token: rb_tok, .. }] = rb.effects.as_slice() else {
            panic!("expected readback ReadFile");
        };
        let done = core.report_now(Outcome::FileRead {
            token: *rb_tok,
            result: Ok(FileRead {
                bytes: Zeroizing::new(vault_raw),
                identity: Some(file_id("id-2")),
                writable: Some(true),
            }),
        });
        let saved_name = done.events.iter().find_map(|e| match e {
            Event::Save(save::Event::ImportSaved {
                imported_entries,
                target_group_name,
                ..
            }) => Some((*imported_entries, target_group_name.clone())),
            _ => None,
        });
        assert_eq!(saved_name, Some((2, "导入 · 2026-12-26".to_owned())));
        assert_eq!(
            core.workspace_transfer_status(&session)
                .unwrap()
                .import_phase,
            ImportPhase::Idle
        );
    }

    #[test]
    fn kdbx_backup_requires_no_password_while_csv_export_verifies_master_password() {
        let (core, _clock, session, _vault_raw) = setup_unlocked_session(1_798_329_540_000);

        // CSV export rejects missing or wrong password upfront without opening save picker
        assert_eq!(
            core.workspace_export_vault(&session, ExportFormat::Csv, None)
                .unwrap_err(),
            TransferApiError::WrongPassword
        );
        assert_eq!(
            core.workspace_export_vault(
                &session,
                ExportFormat::Csv,
                Some(Zeroizing::new("wrong-pw".into())),
            )
            .unwrap_err(),
            TransferApiError::WrongPassword
        );

        // KDBX backup needs no password and suggests {vault_name}-{YYYY-MM-DD}.kdbx
        let kdbx_start = core
            .workspace_export_vault(&session, ExportFormat::Kdbx, None)
            .unwrap();
        let [
            Effect::PickSaveFile {
                token: pick_tok,
                suggested_name,
                ..
            },
        ] = kdbx_start.effects.as_slice()
        else {
            panic!("expected PickSaveFile");
        };
        assert_eq!(suggested_name, "个人密码库-2026-12-26.kdbx");

        let write_step = core.report_now(Outcome::SaveFilePicked {
            token: *pick_tok,
            result: Ok(Some(SaveGrant {
                token: "backup-grant".into(),
                display_name: Some("个人密码库-2026-12-26.kdbx".into()),
                directory: None,
                destination_identity: None,
            })),
        });
        let [
            Effect::WriteNewFile {
                token: write_tok,
                bytes: exported_kdbx,
                ..
            },
        ] = write_step.effects.as_slice()
        else {
            panic!("expected WriteNewFile");
        };
        assert!(crate::read(exported_kdbx, PASSWORD).is_ok());
        assert!(core.claim_effect(*write_tok));
        let done = core.report_now(Outcome::NewFileWritten {
            token: *write_tok,
            result: Ok(CreatedFile {
                reference: "backup-ref".into(),
                display_name: None,
                directory: None,
                identity: None,
            }),
        });
        assert!(
            done.events
                .contains(&Event::VaultExported(ExportFormat::Kdbx))
        );
        assert!(done.events.contains(&Event::ImportChanged));
    }

    #[test]
    fn lock_during_in_flight_import_save_scrubs_retained_secrets() {
        let (core, _clock, session, vault_raw) = setup_unlocked_session(1_798_329_540_000);
        let kp = crate::passkey::crypto::generate_p256_keypair().expect("synthetic p256");
        let pem_escaped = kp.private_key_pem.replace('\n', "\\n");
        let bw_payload = format!(
            r#"{{
              "encrypted": false,
              "items": [{{
                "type": 1,
                "name": "Cloudflare",
                "notes": "synthetic-secret-recovery-note",
                "login": {{
                  "username": "ops@example.invalid",
                  "password": "synthetic-imported-password-plaintext",
                  "totp": "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ",
                  "fido2Credentials": [{{
                    "credentialId": "Y3JlZC1pZC0xMjM0",
                    "keyType": "public-key",
                    "keyAlgorithm": "ECDSA",
                    "keyCurve": "P-256",
                    "keyValue": "{pem_escaped}",
                    "rpId": "cloudflare.com",
                    "userHandle": "dXNlci1oYW5kbGUtMQ",
                    "userName": "ops@example.invalid"
                  }}]
                }},
                "fields": [{{ "name": "SecretPin", "value": "synthetic-pin-9988", "type": 1 }}]
              }}]
            }}"#
        );

        let pick = core.workspace_import_pick_file(&session).unwrap();
        let [
            Effect::PickOpenFile {
                token: pick_tok, ..
            },
        ] = pick.effects.as_slice()
        else {
            panic!("expected PickOpenFile");
        };
        let picked = core.report_now(Outcome::OpenFilePicked {
            token: *pick_tok,
            result: Ok(Some(FileSelection {
                reference: "bw-ref".into(),
                display_name: Some("bw.json".into()),
                directory: None,
                writable: Some(true),
            })),
        });
        let [
            Effect::ReadFile {
                token: read_tok, ..
            },
        ] = picked.effects.as_slice()
        else {
            panic!("expected ReadFile");
        };
        core.report_now(Outcome::FileRead {
            token: *read_tok,
            result: Ok(FileRead {
                bytes: Zeroizing::new(bw_payload.into_bytes()),
                identity: None,
                writable: Some(true),
            }),
        });

        let commit = core.workspace_commit_import(&session, None).unwrap();
        let [Effect::ReadFile { token: pre_tok, .. }] = commit.effects.as_slice() else {
            panic!("expected precheck ReadFile");
        };
        let replace = core.report_now(Outcome::FileRead {
            token: *pre_tok,
            result: Ok(FileRead {
                bytes: Zeroizing::new(vault_raw),
                identity: Some(file_id("id-1")),
                writable: Some(true),
            }),
        });
        let [Effect::AtomicReplace { token: rep_tok, .. }] = replace.effects.as_slice() else {
            panic!("expected AtomicReplace");
        };
        assert!(core.claim_effect(*rep_tok));

        core.lock();

        let retained = core.with(|state| {
            assert!(state.unlocked.is_none());
            state
                .save
                .pending
                .as_ref()
                .expect("claimed local write retains pending tracking")
                .has_retained_import_secrets_for_test()
        });
        assert!(!retained);
    }

    #[test]
    fn unresolved_import_readback_allows_cancel_and_header_toggle_preserves_user_mappings() {
        let (core, _clock, session, vault_raw) = setup_unlocked_session(1_798_329_540_000);
        let firefox_csv =
            b"url,username,password\nhttps://ff.example.invalid,fox,synthetic-ff-pw\n";

        let pick = core.workspace_import_pick_file(&session).unwrap();
        let [
            Effect::PickOpenFile {
                token: pick_tok, ..
            },
        ] = pick.effects.as_slice()
        else {
            panic!("expected PickOpenFile");
        };
        let picked = core.report_now(Outcome::OpenFilePicked {
            token: *pick_tok,
            result: Ok(Some(FileSelection {
                reference: "ff-ref".into(),
                display_name: Some("firefox.csv".into()),
                directory: None,
                writable: Some(true),
            })),
        });
        let [
            Effect::ReadFile {
                token: read_tok, ..
            },
        ] = picked.effects.as_slice()
        else {
            panic!("expected ReadFile");
        };
        core.report_now(Outcome::FileRead {
            token: *read_tok,
            result: Ok(FileRead {
                bytes: Zeroizing::new(firefox_csv.to_vec()),
                identity: None,
                writable: Some(true),
            }),
        });

        let modified = core
            .workspace_import_set_slot_target(&session, SlotId(0), TargetSlot::Title)
            .unwrap();
        assert!(modified.mapping_modified);
        let toggled_off = core
            .workspace_import_set_csv_has_header(&session, false)
            .unwrap();
        let toggled_on = core
            .workspace_import_set_csv_has_header(&session, true)
            .unwrap();
        assert!(toggled_off.mapping_modified && toggled_on.mapping_modified);
        assert_eq!(toggled_on.slots[0].target, TargetSlot::Title);

        let export_start = core
            .workspace_export_vault(&session, ExportFormat::Kdbx, None)
            .unwrap();
        assert!(export_start.events.contains(&Event::ImportChanged));
        let [Effect::PickSaveFile { token: exp_tok, .. }] = export_start.effects.as_slice() else {
            panic!("expected PickSaveFile");
        };
        let export_cancel = core.report_now(Outcome::SaveFilePicked {
            token: *exp_tok,
            result: Ok(None),
        });
        assert!(export_cancel.events.contains(&Event::ImportChanged));

        let commit = core.workspace_commit_import(&session, None).unwrap();
        let [Effect::ReadFile { token: pre_tok, .. }] = commit.effects.as_slice() else {
            panic!("expected precheck ReadFile");
        };
        let replace = core.report_now(Outcome::FileRead {
            token: *pre_tok,
            result: Ok(FileRead {
                bytes: Zeroizing::new(vault_raw),
                identity: Some(file_id("id-1")),
                writable: Some(true),
            }),
        });
        let [Effect::AtomicReplace { token: rep_tok, .. }] = replace.effects.as_slice() else {
            panic!("expected AtomicReplace");
        };
        assert!(core.claim_effect(*rep_tok));
        let rb = core.report_now(Outcome::FileReplaced {
            token: *rep_tok,
            result: Ok(Some(file_id("id-2"))),
        });
        let [Effect::ReadFile { token: rb_tok, .. }] = rb.effects.as_slice() else {
            panic!("expected readback ReadFile");
        };
        let failed_rb = core.report_now(Outcome::FileRead {
            token: *rb_tok,
            result: Err(FileError::Io),
        });
        assert!(failed_rb.events.contains(&Event::Save(save::Event::Failed(
            save::Error::ReadbackUnavailable
        ))));

        let status_before_cancel = core.workspace_transfer_status(&session).unwrap();
        assert!(matches!(
            status_before_cancel.import_phase,
            ImportPhase::Staged { .. }
        ));

        let cancel_reply = core.workspace_import_cancel(&session).unwrap();
        assert!(cancel_reply.events.contains(&Event::ImportChanged));
        let status_after_cancel = core.workspace_transfer_status(&session).unwrap();
        assert_eq!(status_after_cancel.import_phase, ImportPhase::Idle);
        assert!(status_after_cancel.can_export);
    }

    #[test]
    fn kdbx4_backup_preserves_unmodeled_outer_header_bytes_losslessly() {
        use argon2::Argon2;
        use hmac::{Hmac, KeyInit, Mac};
        use keepass::{
            DatabaseKey,
            config::{DatabaseVersion, KdfConfig},
            db::fields,
        };
        use sha2::Sha512;

        fn dict_val<'a>(data: &'a [u8], wanted: &[u8]) -> &'a [u8] {
            let mut rest = &data[2..];
            while rest[0] != 0 {
                let len1 = u32::from_le_bytes(rest[1..5].try_into().unwrap()) as usize;
                let (name, next) = rest[5..].split_at(len1);
                let len2 = u32::from_le_bytes(next[..4].try_into().unwrap()) as usize;
                let (value, next_pair) = next[4..].split_at(len2);
                if name == wanted {
                    return value;
                }
                rest = next_pair;
            }
            panic!("missing KDF dictionary parameter");
        }

        let mut source = Database::new();
        source.config.version = DatabaseVersion::KDB4(1);
        source.config.kdf_config = KdfConfig::Argon2id {
            iterations: 1,
            memory: 8 * 1024,
            parallelism: 1,
            version: argon2::Version::V0x13,
        };
        source
            .root_mut()
            .add_entry()
            .set_unprotected(fields::TITLE, "Unmodeled Header Entry");
        let mut original = Vec::new();
        source
            .save(&mut original, DatabaseKey::new().with_password(PASSWORD))
            .unwrap();

        let mut master_seed = &[][..];
        let mut salt = &[][..];
        let mut offset = 12;
        loop {
            let size = u32::from_le_bytes(original[offset + 1..offset + 5].try_into().unwrap());
            let next = offset + 5 + size as usize;
            let value = &original[offset + 5..next];
            match original[offset] {
                0 => break,
                4 => master_seed = value,
                11 => salt = dict_val(value, b"S"),
                _ => {}
            }
            offset = next;
        }
        let mut modified = original[..offset].to_vec();
        let custom_comment = b"unmodeled-outer-comment";
        modified.push(1);
        modified.extend_from_slice(&(custom_comment.len() as u32).to_le_bytes());
        modified.extend_from_slice(custom_comment);
        let footer = offset
            + 5
            + u32::from_le_bytes(original[offset + 1..offset + 5].try_into().unwrap()) as usize;
        modified.extend_from_slice(&original[offset..footer]);

        let pw_digest: [u8; 32] = Sha256::digest(PASSWORD.as_bytes()).into();
        let composite = Zeroizing::new(Sha256::digest(pw_digest).to_vec());
        let transformed = {
            let params = argon2::Params::new(8, 1, 1, Some(32)).unwrap();
            let mut blocks = vec![argon2::Block::default(); params.block_count()];
            let mut out = Zeroizing::new([0_u8; 32]);
            Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
                .hash_password_into_with_memory(&composite, salt, &mut *out, &mut blocks)
                .unwrap();
            out
        };
        let mut block_key = Sha512::new();
        block_key.update(master_seed);
        block_key.update(*transformed);
        block_key.update([1]);
        let mut header_key = Sha512::new();
        header_key.update(u64::MAX.to_le_bytes());
        header_key.update(block_key.finalize());
        let mut mac = Hmac::<Sha256>::new_from_slice(&header_key.finalize()).unwrap();
        mac.update(&modified);
        modified.extend(Sha256::digest(&modified));
        modified.extend(mac.finalize().into_bytes());
        modified.extend_from_slice(&original[footer + 64..]);

        let clock = Arc::new(ManualClock(AtomicU64::new(1_798_329_540_000)));
        let core = Core::with_config_and_clock(
            crate::remote::CoreConfig::default(),
            clock as Arc<dyn Clock>,
        );
        core.start(Arc::new(MemoryAppStorage::new()));
        let pick = core.submit_access_at(AccessIntent::OpenFile, 1_798_329_540_000);
        let [
            Effect::PickOpenFile {
                token: pick_tok, ..
            },
        ] = pick.effects.as_slice()
        else {
            panic!("expected PickOpenFile");
        };
        let picked = core.report_now(Outcome::OpenFilePicked {
            token: *pick_tok,
            result: Ok(Some(FileSelection {
                reference: "unmodeled-ref".into(),
                display_name: Some("unmodeled.kdbx".into()),
                directory: None,
                writable: Some(true),
            })),
        });
        let [
            Effect::ReadFile {
                token: inspect_tok, ..
            },
        ] = picked.effects.as_slice()
        else {
            panic!("expected inspect ReadFile");
        };
        core.report_now(Outcome::FileRead {
            token: *inspect_tok,
            result: Ok(FileRead {
                bytes: Zeroizing::new(modified.clone()),
                identity: Some(file_id("id-unmodeled")),
                writable: Some(true),
            }),
        });
        let vault_id = core.access_view().target.unwrap().id;
        let unlock = core.submit_access_at(
            AccessIntent::UnlockWithPassword {
                id: vault_id,
                secret: Zeroizing::new(PASSWORD.to_owned()),
            },
            1_798_329_540_000,
        );
        let [
            Effect::ReadFile {
                token: open_tok, ..
            },
        ] = unlock.effects.as_slice()
        else {
            panic!("expected unlock ReadFile");
        };
        core.report_now(Outcome::FileRead {
            token: *open_tok,
            result: Ok(FileRead {
                bytes: Zeroizing::new(modified),
                identity: Some(file_id("id-unmodeled")),
                writable: Some(true),
            }),
        });
        let session = core.workspace_start(1).unwrap().session;

        let export_start = core
            .workspace_export_vault(&session, ExportFormat::Kdbx, None)
            .unwrap();
        let [Effect::PickSaveFile { token: exp_tok, .. }] = export_start.effects.as_slice() else {
            panic!("expected PickSaveFile");
        };
        let write_reply = core.report_now(Outcome::SaveFilePicked {
            token: *exp_tok,
            result: Ok(Some(SaveGrant {
                token: "backup-grant".into(),
                display_name: Some("backup.kdbx".into()),
                directory: None,
                destination_identity: None,
            })),
        });
        let [
            Effect::WriteNewFile {
                bytes: exported, ..
            },
        ] = write_reply.effects.as_slice()
        else {
            panic!("expected WriteNewFile");
        };
        assert!(
            exported
                .windows(custom_comment.len())
                .any(|w| w == custom_comment)
        );
    }
}
