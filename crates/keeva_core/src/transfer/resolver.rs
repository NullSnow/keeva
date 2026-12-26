//! Unified slot resolver, duplicate fingerprinting, and KDBX mutation applier (Wave 1 Subagent 4 target).
use keepass::Database;

use crate::kdbx::writer::WriteError;

use super::types::{
    ImportAppliedSummary, ImportOptions, ImportPreview, RawImportSource, ResolvedImportPlan,
    SlotId, SourceSlot, TargetSlot, TransferError,
};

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
        .any(|slot| {
            mappings
                .iter()
                .find(|(id, _)| *id == slot.id)
                .is_some_and(|(_, target)| *target != slot.default_target)
        })
}

pub fn unescape_csv_group_path(_raw: &str) -> Vec<String> {
    Vec::new()
}

pub fn build_import_preview(
    _file_name: &str,
    _source: &RawImportSource,
    _mappings: &[(SlotId, TargetSlot)],
    _options: &ImportOptions,
    _default_new_group_name: &str,
    _existing_db: &Database,
) -> Result<(ImportPreview, ResolvedImportPlan), TransferError> {
    Err(TransferError::EmptySource)
}

pub(crate) fn apply_resolved_import(
    _plan: &ResolvedImportPlan,
    _db: &mut Database,
) -> Result<ImportAppliedSummary, WriteError> {
    Err(WriteError::Edit)
}
