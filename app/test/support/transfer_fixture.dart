import 'package:keeva/src/rust/api/access.dart';
import 'package:keeva/src/rust/api/ui.dart';
import 'package:keeva/src/rust/api/workspace.dart';
import 'package:keeva/src/rust/api/workspace_save.dart';
import 'package:keeva/src/rust/api/workspace_transfer.dart';

import 'credentials_fixture.dart';

class _FixtureSlotSpec {
  const _FixtureSlotSpec({
    required this.slotId,
    required this.sourceName,
    required this.defaultTarget,
    this.columnIndex,
    this.rawSample,
    this.sourceSecret = false,
    this.allowedTargets = TransferFixture.scalarTargets,
    this.unimportable,
  });

  final int slotId;
  final String sourceName;
  final int? columnIndex;
  final String? rawSample;
  final bool sourceSecret;
  final TargetSlotView defaultTarget;
  final List<TargetSlotView> allowedTargets;
  final UnimportableReasonView? unimportable;
}

class _FixtureSourcePreset {
  const _FixtureSourcePreset({
    required this.fileName,
    required this.isCsv,
    required this.defaultCsvHasHeader,
    required this.baseTotalEntries,
    required this.baseDuplicates,
    required this.baseAttachments,
    required this.defaultNewGroupName,
    required this.slots,
    required this.anomalies,
  });

  final String fileName;
  final bool isCsv;
  final bool defaultCsvHasHeader;
  final int baseTotalEntries;
  final int baseDuplicates;
  final int baseAttachments;
  final String defaultNewGroupName;
  final List<_FixtureSlotSpec> slots;
  final List<FieldAnomalyView> anomalies;
}

class TransferFixture extends CredentialsFixture {
  TransferFixture() {
    _loadPreset(_chromeCsvPreset, staged: false);
  }

  static const syntheticMasterPassword = 'synthetic-master-pw';
  static const maskedSample = '••••••';
  static const defaultImportGroupName = '导入 · 2026-12-26';

  static const scalarTargets = <TargetSlotView>[
    TargetSlotView.title,
    TargetSlotView.username,
    TargetSlotView.password,
    TargetSlotView.url,
    TargetSlotView.totp,
    TargetSlotView.groupPath,
    TargetSlotView.notes,
    TargetSlotView.tags,
    TargetSlotView.customPlain,
    TargetSlotView.customProtected,
    TargetSlotView.ignore,
  ];

  static const _chromeCsvPreset = _FixtureSourcePreset(
    fileName: 'Chrome 密码.csv',
    isCsv: true,
    defaultCsvHasHeader: true,
    baseTotalEntries: 58,
    baseDuplicates: 4,
    baseAttachments: 0,
    defaultNewGroupName: defaultImportGroupName,
    slots: [
      _FixtureSlotSpec(
        slotId: 0,
        sourceName: 'name',
        columnIndex: 1,
        rawSample: 'Cloudflare',
        defaultTarget: TargetSlotView.title,
      ),
      _FixtureSlotSpec(
        slotId: 1,
        sourceName: 'url',
        columnIndex: 2,
        rawSample: 'dash.cloudflare.com',
        defaultTarget: TargetSlotView.url,
      ),
      _FixtureSlotSpec(
        slotId: 2,
        sourceName: 'username',
        columnIndex: 3,
        rawSample: 'ops@example.test',
        defaultTarget: TargetSlotView.username,
      ),
      _FixtureSlotSpec(
        slotId: 3,
        sourceName: 'password',
        columnIndex: 4,
        rawSample: 'synthetic-entry-pw',
        sourceSecret: true,
        defaultTarget: TargetSlotView.password,
      ),
      _FixtureSlotSpec(
        slotId: 4,
        sourceName: 'otpauth',
        columnIndex: 5,
        rawSample: 'otpauth://totp/Example',
        sourceSecret: true,
        defaultTarget: TargetSlotView.totp,
      ),
      _FixtureSlotSpec(
        slotId: 5,
        sourceName: 'timeLastUsed',
        columnIndex: 6,
        rawSample: '1735190400',
        defaultTarget: TargetSlotView.ignore,
      ),
    ],
    anomalies: [
      FieldAnomalyView(
        recordLabel: '第 19 行',
        detail: '「标题」「用户名」「密码」均为空，已跳过',
        formatted: '第 19 行 · 「标题」「用户名」「密码」均为空，已跳过',
      ),
      FieldAnomalyView(
        recordLabel: '第 27 行',
        detail: '「二次验证码」格式无效，已忽略该字段',
        formatted: '第 27 行 · 「二次验证码」格式无效，已忽略该字段',
      ),
    ],
  );

  static final _onePassword1PuxPreset = _FixtureSourcePreset(
    fileName: 'Personal.1pux',
    isCsv: false,
    defaultCsvHasHeader: false,
    baseTotalEntries: 96,
    baseDuplicates: 3,
    baseAttachments: 7,
    defaultNewGroupName: defaultImportGroupName,
    slots: [
      const _FixtureSlotSpec(
        slotId: 0,
        sourceName: 'title',
        rawSample: 'Apple Account',
        defaultTarget: TargetSlotView.title,
      ),
      const _FixtureSlotSpec(
        slotId: 1,
        sourceName: 'vault',
        rawSample: 'Private',
        defaultTarget: TargetSlotView.groupPath,
      ),
      const _FixtureSlotSpec(
        slotId: 2,
        sourceName: 'username',
        rawSample: 'me@example.test',
        defaultTarget: TargetSlotView.username,
      ),
      const _FixtureSlotSpec(
        slotId: 3,
        sourceName: 'password',
        rawSample: 'synthetic-entry-pw',
        sourceSecret: true,
        defaultTarget: TargetSlotView.password,
      ),
      const _FixtureSlotSpec(
        slotId: 4,
        sourceName: 'url',
        rawSample: 'account.example.test',
        defaultTarget: TargetSlotView.url,
      ),
      const _FixtureSlotSpec(
        slotId: 5,
        sourceName: 'totp',
        rawSample: 'otpauth://totp/Example',
        sourceSecret: true,
        defaultTarget: TargetSlotView.totp,
      ),
      const _FixtureSlotSpec(
        slotId: 6,
        sourceName: 'creditCard',
        rawSample: 'synthetic-card',
        sourceSecret: true,
        defaultTarget: TargetSlotView.bankCardFields,
        allowedTargets: [
          TargetSlotView.bankCardFields,
          TargetSlotView.notes,
          TargetSlotView.customPlain,
          TargetSlotView.customProtected,
          TargetSlotView.ignore,
        ],
      ),
      const _FixtureSlotSpec(
        slotId: 7,
        sourceName: 'files/*',
        rawSample: 'recovery.pdf 等 7 个文件',
        defaultTarget: TargetSlotView.attachmentBundle,
        allowedTargets: [
          TargetSlotView.attachmentBundle,
          TargetSlotView.ignore,
        ],
      ),
      const _FixtureSlotSpec(
        slotId: 8,
        sourceName: 'sections.concealed',
        rawSample: 'synthetic-pin',
        sourceSecret: true,
        defaultTarget: TargetSlotView.customProtected,
      ),
      const _FixtureSlotSpec(
        slotId: 9,
        sourceName: 'archived',
        rawSample: '已归档',
        defaultTarget: TargetSlotView.tags,
      ),
      _FixtureSlotSpec(
        slotId: 10,
        sourceName: 'passkey',
        defaultTarget: TargetSlotView.ignore,
        allowedTargets: const [TargetSlotView.ignore],
        unimportable: UnimportableReasonView.passkeyMissingPrivateKey(
          count: BigInt.from(5),
        ),
      ),
    ],
    anomalies: const [],
  );

  static ExportAuditView plainExportAudit() => ExportAuditView(
    exportableEntries: BigInt.from(42),
    omittedPasskeys: BigInt.zero,
    omittedAttachments: BigInt.zero,
    omittedExtendedEntries: BigInt.zero,
    warningText: '所有密码将以明文保存。',
  );

  static ExportAuditView lossyExportAudit() => ExportAuditView(
    exportableEntries: BigInt.from(42),
    omittedPasskeys: BigInt.from(4),
    omittedAttachments: BigInt.from(7),
    omittedExtendedEntries: BigInt.from(11),
    warningText: '所有密码将以明文保存，不含 4 个通行密钥、7 个附件与 11 项扩展字段。',
  );

  static ImportPreviewView chromeCsvPreview() =>
      _buildPreviewFromPreset(_chromeCsvPreset);

  static ImportPreviewView onePassword1PuxPreview() =>
      _buildPreviewFromPreset(_onePassword1PuxPreset);

  static ImportPreviewView _buildPreviewFromPreset(
    _FixtureSourcePreset preset,
  ) {
    final fixture = TransferFixture().._loadPreset(preset, staged: true);
    return fixture.currentPreview;
  }

  static bool _isSingleValue(TargetSlotView target) => switch (target) {
    TargetSlotView.title ||
    TargetSlotView.username ||
    TargetSlotView.password ||
    TargetSlotView.url ||
    TargetSlotView.totp ||
    TargetSlotView.groupPath ||
    TargetSlotView.bankCardFields ||
    TargetSlotView.identityFields ||
    TargetSlotView.serverFields ||
    TargetSlotView.passkeyBundle ||
    TargetSlotView.attachmentBundle => true,
    TargetSlotView.notes ||
    TargetSlotView.tags ||
    TargetSlotView.customPlain ||
    TargetSlotView.customProtected ||
    TargetSlotView.ignore => false,
  };

  static bool _isSecretTarget(TargetSlotView target) => switch (target) {
    TargetSlotView.password ||
    TargetSlotView.totp ||
    TargetSlotView.bankCardFields ||
    TargetSlotView.identityFields ||
    TargetSlotView.serverFields ||
    TargetSlotView.passkeyBundle ||
    TargetSlotView.customProtected => true,
    TargetSlotView.title ||
    TargetSlotView.username ||
    TargetSlotView.url ||
    TargetSlotView.groupPath ||
    TargetSlotView.notes ||
    TargetSlotView.tags ||
    TargetSlotView.attachmentBundle ||
    TargetSlotView.customPlain ||
    TargetSlotView.ignore => false,
  };

  static bool _isContentBearing(TargetSlotView target) =>
      target != TargetSlotView.ignore && target != TargetSlotView.groupPath;

  String masterPassword = syntheticMasterPassword;
  ImportBlockReasonView? importBlockOverride;
  ImportPhaseView idleImportPhaseOverride = const ImportPhaseView.idle();
  ExportPhaseView exportPhase = ExportPhaseView.idle;
  bool canExportOverride = true;
  bool exportBusyOverride = false;
  ExportAuditView csvExportAudit = lossyExportAudit();

  ImportPickOutcomeView? nextPickOutcome;
  TransferApiErrorView? nextPickApiError;
  DraftSaveIssueView? nextCommitIssue;
  TransferApiErrorView? nextCommitApiError;
  VaultExportOutcomeView? nextExportOutcome;
  TransferApiErrorView? nextExportApiError;

  int pickFileCalls = 0;
  int cancelImportCalls = 0;
  int resetMappingCalls = 0;
  final slotTargetCalls = <({int slotId, TargetSlotView target})>[];
  final csvHeaderCalls = <bool>[];
  final optionCalls =
      <({ImportDestinationView destination, bool skipExactDuplicates})>[];
  final commitCalls = <({String session, String? groupNameOverride})>[];
  final exportCalls =
      <
        ({
          String session,
          ExportFormatView format,
          bool hasCurrentPassword,
          bool passwordMatched,
        })
      >[];

  late _FixtureSourcePreset _preset;
  bool _staged = false;
  bool _csvHasHeader = true;
  final _mappings = <int, TargetSlotView>{};
  ImportDestinationView _destination = const ImportDestinationView.newGroup(
    name: defaultImportGroupName,
  );
  bool _skipExactDuplicates = true;

  void resetTransfer() {
    resetCredentials();
    workspaceWriteRestriction = null;
    saveBlock = null;
    masterPassword = syntheticMasterPassword;
    importBlockOverride = null;
    idleImportPhaseOverride = const ImportPhaseView.idle();
    exportPhase = ExportPhaseView.idle;
    canExportOverride = true;
    exportBusyOverride = false;
    csvExportAudit = lossyExportAudit();
    nextPickOutcome = null;
    nextPickApiError = null;
    nextCommitIssue = null;
    nextCommitApiError = null;
    nextExportOutcome = null;
    nextExportApiError = null;
    pickFileCalls = 0;
    cancelImportCalls = 0;
    resetMappingCalls = 0;
    slotTargetCalls.clear();
    csvHeaderCalls.clear();
    optionCalls.clear();
    commitCalls.clear();
    exportCalls.clear();
    _loadPreset(_chromeCsvPreset, staged: false);
  }

  void useChromeCsvPreset({bool staged = false}) =>
      _loadPreset(_chromeCsvPreset, staged: staged);

  void useOnePassword1PuxPreset({bool staged = false}) =>
      _loadPreset(_onePassword1PuxPreset, staged: staged);

  void setReadOnly(bool readOnly) {
    workspaceWriteRestriction = readOnly
        ? WriteRestrictionView.filePermission
        : null;
    if (recent.isNotEmpty) {
      final current = recent.first;
      final updated = VaultSummary(
        sourceKind: current.sourceKind,
        id: current.id,
        displayName: current.displayName,
        fileName: current.fileName,
        directory: current.directory,
        kdbxMinor: current.kdbxMinor,
        readOnly: readOnly,
        keyFileName: current.keyFileName,
        canRevealInFileManager: current.canRevealInFileManager,
      );
      recent = [updated, ...recent.skip(1)];
      if (target != null) target = updated;
    } else if (target case final current?) {
      target = VaultSummary(
        sourceKind: current.sourceKind,
        id: current.id,
        displayName: current.displayName,
        fileName: current.fileName,
        directory: current.directory,
        kdbxMinor: current.kdbxMinor,
        readOnly: readOnly,
        keyFileName: current.keyFileName,
        canRevealInFileManager: current.canRevealInFileManager,
      );
    }
    uiHub.bumpAll();
  }

  void _loadPreset(_FixtureSourcePreset preset, {required bool staged}) {
    _preset = preset;
    _staged = staged;
    _csvHasHeader = preset.defaultCsvHasHeader;
    _mappings
      ..clear()
      ..addEntries(
        preset.slots.map((slot) => MapEntry(slot.slotId, slot.defaultTarget)),
      );
    _destination = ImportDestinationView.newGroup(
      name: preset.defaultNewGroupName,
    );
    _skipExactDuplicates = true;
  }

  String _slotLabel(_FixtureSlotSpec slot) {
    if (_preset.isCsv && !_csvHasHeader && slot.columnIndex != null) {
      return '第 ${slot.columnIndex} 列';
    }
    return slot.sourceName;
  }

  String? _slotSample(_FixtureSlotSpec slot, TargetSlotView currentTarget) {
    if (slot.unimportable case final reason?) {
      return switch (reason) {
        UnimportableReasonView_PasskeyMissingPrivateKey(:final count) =>
          '原文件不含私钥 · $count 条',
        UnimportableReasonView_AttachmentNotBundled(:final count) =>
          '原文件未内联内容 · $count 条',
      };
    }
    if (currentTarget == TargetSlotView.ignore) return null;
    final sample = slot.rawSample;
    if (sample == null || sample.trim().isEmpty) return null;
    if (slot.sourceSecret || _isSecretTarget(currentTarget)) {
      return maskedSample;
    }
    return sample;
  }

  ImportPreviewView get currentPreview {
    final slotViews = <ImportSlotView>[];
    var mappingModified = false;
    var hasContentSlot = false;
    var attachmentSlotActive = false;

    for (final slot in _preset.slots) {
      final currentTarget = _mappings[slot.slotId] ?? slot.defaultTarget;
      if (slot.unimportable == null) {
        if (currentTarget != slot.defaultTarget) {
          mappingModified = true;
        }
        if (_isContentBearing(currentTarget)) {
          hasContentSlot = true;
        }
        if (currentTarget == TargetSlotView.attachmentBundle) {
          attachmentSlotActive = true;
        }
      }
      slotViews.add(
        ImportSlotView(
          slotId: slot.slotId,
          label: _slotLabel(slot),
          sample: _slotSample(slot, currentTarget),
          target: currentTarget,
          defaultTarget: slot.defaultTarget,
          allowedTargets: slot.allowedTargets,
          unimportable: slot.unimportable,
        ),
      );
    }

    final noFieldsSelected = !hasContentSlot;
    final headerExtra = _preset.isCsv && !_csvHasHeader ? 1 : 0;
    final rawTotal = _preset.baseTotalEntries + headerExtra;
    final duplicates = noFieldsSelected ? 0 : _preset.baseDuplicates;
    final entries = noFieldsSelected
        ? 0
        : (_skipExactDuplicates ? rawTotal - duplicates : rawTotal);
    final attachments = noFieldsSelected || !attachmentSlotActive
        ? 0
        : _preset.baseAttachments;

    return ImportPreviewView(
      fileName: _preset.fileName,
      isCsv: _preset.isCsv,
      csvHasHeader: _csvHasHeader,
      mappingModified: mappingModified,
      slots: slotViews,
      destination: _destination,
      defaultNewGroupName: _preset.defaultNewGroupName,
      skipExactDuplicates: _skipExactDuplicates,
      duplicateCount: BigInt.from(duplicates),
      importableEntries: BigInt.from(entries),
      importableAttachments: BigInt.from(attachments),
      noFieldsSelected: noFieldsSelected,
      anomalies: _preset.anomalies,
    );
  }

  ImportBlockReasonView? get _resolvedImportBlock =>
      importBlockOverride ??
      (workspaceWriteRestriction != null
          ? ImportBlockReasonView.readOnly
          : saveBlock != null
          ? ImportBlockReasonView.saveConflict
          : null);

  @override
  TransferStatusView crateApiWorkspaceTransferWorkspaceTransferStatus({
    required String session,
  }) {
    final block = _resolvedImportBlock;
    final phase = _staged
        ? ImportPhaseView.staged(preview: currentPreview)
        : idleImportPhaseOverride;
    final importBusy = switch (phase) {
      ImportPhaseView_Choosing() ||
      ImportPhaseView_Reading() ||
      ImportPhaseView_Saving() => true,
      ImportPhaseView_Idle() || ImportPhaseView_Staged() => false,
    };
    return TransferStatusView(
      importPhase: phase,
      exportPhase: exportPhase,
      importBlock: block,
      canImport: block == null && !importBusy && !exportBusyOverride,
      canExport: canExportOverride && !exportBusyOverride,
      exportBusy: exportBusyOverride,
      csvExportAudit: csvExportAudit,
    );
  }

  @override
  Future<ImportPickOutcomeView>
  crateApiWorkspaceTransferWorkspaceImportPickFile({
    required String session,
  }) async {
    pickFileCalls++;
    if (nextPickApiError case final err?) {
      nextPickApiError = null;
      throw err;
    }
    if (nextPickOutcome case final outcome?) {
      nextPickOutcome = null;
      if (outcome case ImportPickOutcomeView_Staged()) {
        _staged = true;
      } else {
        _staged = false;
      }
      uiHub.bump(workspace: true);
      return outcome;
    }
    _staged = true;
    final preview = currentPreview;
    uiHub.bump(workspace: true);
    return ImportPickOutcomeView.staged(preview: preview);
  }

  @override
  Future<ImportPreviewView>
  crateApiWorkspaceTransferWorkspaceImportSetSlotTarget({
    required String session,
    required int slotId,
    required TargetSlotView target,
  }) async {
    slotTargetCalls.add((slotId: slotId, target: target));
    final index = _preset.slots.indexWhere((slot) => slot.slotId == slotId);
    if (index < 0) throw TransferApiErrorView.invalidSlot;
    final slot = _preset.slots[index];
    if (slot.unimportable != null || !slot.allowedTargets.contains(target)) {
      throw TransferApiErrorView.invalidSlot;
    }
    if (_isSingleValue(target)) {
      for (final other in _preset.slots) {
        if (other.slotId != slotId && _mappings[other.slotId] == target) {
          _mappings[other.slotId] = TargetSlotView.ignore;
        }
      }
    }
    _mappings[slotId] = target;
    final preview = currentPreview;
    uiHub.bump(workspace: true);
    return preview;
  }

  @override
  Future<ImportPreviewView>
  crateApiWorkspaceTransferWorkspaceImportResetMappings({
    required String session,
  }) async {
    resetMappingCalls++;
    for (final slot in _preset.slots) {
      _mappings[slot.slotId] = slot.defaultTarget;
    }
    final preview = currentPreview;
    uiHub.bump(workspace: true);
    return preview;
  }

  @override
  Future<ImportPreviewView>
  crateApiWorkspaceTransferWorkspaceImportSetCsvHasHeader({
    required String session,
    required bool hasHeader,
  }) async {
    csvHeaderCalls.add(hasHeader);
    if (!_preset.isCsv) throw TransferApiErrorView.invalidSlot;
    _csvHasHeader = hasHeader;
    final preview = currentPreview;
    uiHub.bump(workspace: true);
    return preview;
  }

  @override
  Future<ImportPreviewView> crateApiWorkspaceTransferWorkspaceImportSetOptions({
    required String session,
    required ImportDestinationView destination,
    required bool skipExactDuplicates,
  }) async {
    optionCalls.add((
      destination: destination,
      skipExactDuplicates: skipExactDuplicates,
    ));
    _destination = switch (destination) {
      ImportDestinationView_NewGroup(:final name) =>
        ImportDestinationView.newGroup(
          name: name.trim().isEmpty ? _preset.defaultNewGroupName : name.trim(),
        ),
      ImportDestinationView_ExistingHierarchy() =>
        const ImportDestinationView.existingHierarchy(),
    };
    _skipExactDuplicates = skipExactDuplicates;
    final preview = currentPreview;
    uiHub.bump(workspace: true);
    return preview;
  }

  @override
  void crateApiWorkspaceTransferWorkspaceImportCancel({
    required String session,
  }) {
    cancelImportCalls++;
    _staged = false;
    idleImportPhaseOverride = const ImportPhaseView.idle();
    uiHub.bump(workspace: true);
  }

  @override
  Future<ImportCommitOutcomeView>
  crateApiWorkspaceTransferWorkspaceCommitImport({
    required String session,
    String? groupNameOverride,
  }) async {
    commitCalls.add((session: session, groupNameOverride: groupNameOverride));
    if (nextCommitApiError case final err?) {
      nextCommitApiError = null;
      throw err;
    }
    if (nextCommitIssue case final issue?) {
      nextCommitIssue = null;
      uiHub.bump(workspace: true);
      return ImportCommitOutcomeView.failed(issue: issue);
    }
    final preview = currentPreview;
    if (preview.noFieldsSelected || preview.importableEntries == BigInt.zero) {
      throw TransferApiErrorView.notReady;
    }
    final targetGroupName = switch (_destination) {
      ImportDestinationView_NewGroup(:final name) =>
        (groupNameOverride != null && groupNameOverride.trim().isNotEmpty)
            ? groupNameOverride.trim()
            : name,
      ImportDestinationView_ExistingHierarchy() => '',
    };
    _staged = false;
    uiHub.bump(workspace: true);
    uiHub.emitNotice(const GlobalNoticeView.vaultEntriesUpdated());
    return ImportCommitOutcomeView.saved(
      importedEntries: preview.importableEntries,
      targetGroupName: targetGroupName,
    );
  }

  @override
  Future<VaultExportOutcomeView> crateApiWorkspaceTransferWorkspaceExportVault({
    required String session,
    required ExportFormatView format,
    String? currentPassword,
  }) async {
    final hasPassword = currentPassword != null && currentPassword.isNotEmpty;
    final matched = hasPassword && currentPassword == masterPassword;
    exportCalls.add((
      session: session,
      format: format,
      hasCurrentPassword: hasPassword,
      passwordMatched: matched,
    ));
    if (nextExportApiError case final err?) {
      nextExportApiError = null;
      throw err;
    }
    if (format == ExportFormatView.csv && !matched) {
      throw TransferApiErrorView.wrongPassword;
    }
    if (nextExportOutcome case final outcome?) {
      nextExportOutcome = null;
      uiHub.bump(workspace: true);
      return outcome;
    }
    uiHub.bump(workspace: true);
    return VaultExportOutcomeView.exported(format: format);
  }
}
