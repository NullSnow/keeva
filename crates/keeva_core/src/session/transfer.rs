//! Session-bound vault import and export orchestration (Wave 2 implementation stub).
use std::sync::Arc;

use keepass::Database;

use super::{
    Core, FileError, Outcome, Reply, State, SystemErrorDetail, Token, Unlocked,
    export_tx::ExportTx, save,
};
use crate::kdbx::writer::WriteError;
use crate::transfer::{
    ExportAudit, ExportFormat, ImportBlockReason, ImportPreview, ResolvedImportPlan, TransferError,
    apply_resolved_import,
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
    pub(super) fn is_current(&self, vault: &Unlocked) -> bool {
        vault.snapshot == self.snapshot
    }

    pub(super) fn apply(&self, database: &mut Database) -> Result<(), WriteError> {
        apply_resolved_import(&self.plan, database).map(|_| ())
    }

    pub(super) fn event(&self, db: &Database) -> Option<save::Event> {
        let (target_group_id, target_group_name) = match &self.plan.destination {
            crate::transfer::ImportDestination::NewGroup { name } => {
                let id = db
                    .root()
                    .groups()
                    .filter(|group| group.name == *name)
                    .last()
                    .map(|group| group.id().uuid().to_string())
                    .unwrap_or_default();
                (id, name.clone())
            }
            crate::transfer::ImportDestination::ExistingHierarchy => {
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

pub(in crate::session) struct PendingImport;

impl PendingImport {
    pub(in crate::session) fn retains(&self, _reference: &str) -> bool {
        false
    }

    pub(in crate::session) fn revoke(self, _state: &mut State, _refs: &mut Vec<String>) {}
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
        let _ = export.format;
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

impl Core {
    pub fn workspace_transfer_status(
        &self,
        session: &str,
    ) -> Result<TransferStatus, TransferApiError> {
        self.with(|state| {
            let (saving, _) = state.import_save_state(session);
            Ok(TransferStatus {
                import_phase: if saving {
                    ImportPhase::Saving
                } else {
                    ImportPhase::Idle
                },
                export_phase: ExportPhase::Idle,
                import_block: None,
                can_import: false,
                can_export: false,
                export_busy: false,
                csv_export_audit: ExportAudit::default(),
            })
        })
    }

    pub fn workspace_commit_import(&self, session: &str) -> Result<Reply, TransferApiError> {
        self.with(|state| {
            let _ = self.retry_import_save(state, session);
            let _ = super::TokenOwner::VaultImport;
            let _ = super::TokenOwner::VaultExport;
            let dummy = ImportOperation {
                reference: 0,
                snapshot: 0,
                plan: Arc::new(ResolvedImportPlan {
                    destination: crate::transfer::ImportDestination::ExistingHierarchy,
                    root_entries: Vec::new(),
                    groups: Vec::new(),
                    importable_entries: 0,
                    importable_groups: 0,
                    importable_attachments: 0,
                    duplicate_count: 0,
                    no_fields_selected: true,
                    anomalies: Vec::new(),
                }),
            };
            if false {
                let _ = self.start_import_save(state, session, dummy);
            }
            Err(TransferApiError::NotReady)
        })
    }

    pub(super) fn report_vault_import_receipt(
        &self,
        _outcome: Outcome,
        _system_error: Option<SystemErrorDetail>,
    ) -> Reply {
        Reply::default()
    }

    pub(super) fn report_vault_export_receipt(
        &self,
        _outcome: Outcome,
        _system_error: Option<SystemErrorDetail>,
    ) -> Reply {
        Reply::default()
    }
}
