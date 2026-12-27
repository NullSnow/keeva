import 'dart:async';

import 'package:flutter/scheduler.dart' show SchedulerBinding, SchedulerPhase;
import 'package:material_ui/material_ui.dart';

import '../host/effect_host.dart';
import '../l10n/l10n.dart';
import '../src/rust/api/workspace_save.dart';
import '../src/rust/api/workspace_transfer.dart';
import '../theme/theme.dart';
import '../ui/ui.dart';
import 'access_feedback.dart' show showToast;
import 'workspace_library_transfer_copy.dart';
import 'workspace_library_transfer_csv_dialog.dart';
import 'workspace_library_transfer_import_dialog.dart';

export 'workspace_library_transfer_copy.dart';
export 'workspace_library_transfer_csv_dialog.dart';
export 'workspace_library_transfer_import_dialog.dart';

class WorkspaceLibraryTransfer extends StatefulWidget {
  const WorkspaceLibraryTransfer({
    super.key,
    required this.session,
    required this.compact,
    required this.writable,
    required this.host,
    required this.onRefresh,
    this.saveBlock,
    this.onBusyChanged,
  });

  final String session;
  final bool compact;
  final bool writable;
  final EffectHost host;
  final VoidCallback onRefresh;
  final SaveBlockKindView? saveBlock;
  final ValueChanged<bool>? onBusyChanged;

  @override
  State<WorkspaceLibraryTransfer> createState() =>
      _WorkspaceLibraryTransferState();
}

class _WorkspaceLibraryTransferState extends State<WorkspaceLibraryTransfer> {
  static final _emptyStatus = TransferStatusView(
    importPhase: const ImportPhaseView.idle(),
    exportPhase: ExportPhaseView.idle,
    canImport: false,
    canExport: false,
    exportBusy: false,
    csvExportAudit: ExportAuditView(
      exportableEntries: BigInt.zero,
      omittedPasskeys: BigInt.zero,
      omittedAttachments: BigInt.zero,
      omittedExtendedEntries: BigInt.zero,
      warningText: '',
    ),
  );

  late TransferStatusView _status;
  final _pickFocus = FocusNode();
  final _exportKdbxFocus = FocusNode();
  final _exportCsvFocus = FocusNode();
  StreamSubscription<void>? _workspaceSub;
  StreamSubscription<void>? _entriesSub;
  KModalRoute<ImportDialogResult?>? _importDialogRoute;
  KModalRoute<CsvExportDialogResult?>? _csvDialogRoute;
  String? _importNoticeMessage;
  bool _pickingImport = false;
  bool _committingImport = false;
  bool _kdbxExporting = false;
  bool _csvExporting = false;
  bool _reportedBusy = false;
  ExportFormatView? _activeExportFormat;

  bool get _importChoosingOrReading =>
      _pickingImport ||
      _status.importPhase is ImportPhaseView_Choosing ||
      _status.importPhase is ImportPhaseView_Reading;

  bool get _importSaving =>
      _committingImport || _status.importPhase is ImportPhaseView_Saving;

  bool get _externalExportBusy =>
      _status.exportBusy || _status.exportPhase != ExportPhaseView.idle;

  bool get _kdbxExportBusy =>
      _kdbxExporting ||
      (!_csvExporting &&
          _activeExportFormat != ExportFormatView.csv &&
          _externalExportBusy);

  bool get _csvExportBusy =>
      _csvExporting ||
      (_activeExportFormat == ExportFormatView.csv && _externalExportBusy);

  bool get _busy =>
      _importDialogRoute != null ||
      _csvDialogRoute != null ||
      _importChoosingOrReading ||
      _importSaving ||
      _kdbxExporting ||
      _csvExporting ||
      _externalExportBusy;

  bool get _hasCancelableImport =>
      _importDialogRoute != null ||
      _pickingImport ||
      _status.importPhase is ImportPhaseView_Choosing ||
      _status.importPhase is ImportPhaseView_Reading ||
      _status.importPhase is ImportPhaseView_Staged;

  @override
  void initState() {
    super.initState();
    _attachHost(widget.host);
    _status = _readStatus(widget.session).$1;
    _syncBusy();
    _scheduleInitialStagedDialogIfNeeded();
  }

  @override
  void didUpdateWidget(WorkspaceLibraryTransfer oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.host != widget.host) {
      _detachHost();
      _attachHost(widget.host);
    }
    if (oldWidget.session != widget.session) {
      final shouldCancelOld = _hasCancelableImport;
      _dismissOpenDialogs(inDispose: false);
      if (shouldCancelOld) {
        tryCancelWorkspaceImport(oldWidget.session);
      }
      _importNoticeMessage = null;
      _pickingImport = false;
      _committingImport = false;
      _kdbxExporting = false;
      _csvExporting = false;
      _activeExportFormat = null;
      _status = _readStatus(widget.session).$1;
      _syncBusy();
      _scheduleInitialStagedDialogIfNeeded();
    }
  }

  @override
  void dispose() {
    final shouldCancel = _hasCancelableImport;
    _dismissOpenDialogs(inDispose: true);
    if (shouldCancel) {
      tryCancelWorkspaceImport(widget.session);
    }
    if (_reportedBusy) {
      _reportedBusy = false;
      final onBusyChanged = widget.onBusyChanged;
      if (onBusyChanged != null) {
        SchedulerBinding.instance.addPostFrameCallback((_) {
          onBusyChanged(false);
        });
      }
    }
    _detachHost();
    _pickFocus.dispose();
    _exportKdbxFocus.dispose();
    _exportCsvFocus.dispose();
    super.dispose();
  }

  void _attachHost(EffectHost host) {
    _workspaceSub = host.workspaceChanges.listen((_) => _refreshStatus());
    _entriesSub = host.vaultEntriesChanges.listen((_) => _refreshStatus());
  }

  void _detachHost() {
    unawaited(_workspaceSub?.cancel());
    _workspaceSub = null;
    unawaited(_entriesSub?.cancel());
    _entriesSub = null;
  }

  void _dismissOpenDialogs({required bool inDispose}) {
    final importRoute = _importDialogRoute;
    final csvRoute = _csvDialogRoute;
    _importDialogRoute = null;
    _csvDialogRoute = null;
    if (inDispose) {
      scheduleSafeRouteRemoval(importRoute);
      scheduleSafeRouteRemoval(csvRoute);
    } else {
      removeRouteSafely(importRoute);
      removeRouteSafely(csvRoute);
    }
  }

  (TransferStatusView, bool) _readStatus(String session) {
    try {
      return (workspaceTransferStatus(session: session), false);
    } on TransferApiErrorView catch (error) {
      return (_emptyStatus, error == TransferApiErrorView.stale);
    } on Object {
      return (_emptyStatus, false);
    }
  }

  void _refreshStatus() {
    if (!mounted) return;
    final (next, stale) = _readStatus(widget.session);
    if (stale) {
      _dismissOpenDialogs(inDispose: false);
    } else if (_importDialogRoute != null &&
        !_committingImport &&
        next.importPhase is! ImportPhaseView_Staged &&
        next.importPhase is! ImportPhaseView_Saving) {
      final importRoute = _importDialogRoute;
      _importDialogRoute = null;
      removeRouteSafely(importRoute);
    }
    setState(() => _status = next);
    _syncBusy();
  }

  void _syncBusy() {
    final busy = _busy;
    if (busy == _reportedBusy) return;
    _reportedBusy = busy;
    final onBusyChanged = widget.onBusyChanged;
    if (onBusyChanged == null) return;
    if (SchedulerBinding.instance.schedulerPhase != SchedulerPhase.idle) {
      SchedulerBinding.instance.addPostFrameCallback((_) {
        if (mounted) onBusyChanged(_reportedBusy);
      });
      return;
    }
    onBusyChanged(busy);
  }

  void _scheduleInitialStagedDialogIfNeeded() {
    if (_status.importPhase is! ImportPhaseView_Staged) return;
    final expectedSession = widget.session;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || widget.session != expectedSession) return;
      if (!Visibility.of(context)) return;
      if (_importDialogRoute != null ||
          _csvDialogRoute != null ||
          _pickingImport) {
        return;
      }
      if (_status.importPhase case ImportPhaseView_Staged(:final preview)) {
        unawaited(_openImportDialog(preview));
      }
    });
  }

  Future<void> _onPickImportFile() async {
    if (!widget.writable ||
        widget.saveBlock != null ||
        !_status.canImport ||
        _busy ||
        _importDialogRoute != null ||
        _csvDialogRoute != null) {
      return;
    }
    final activeSession = widget.session;
    setState(() {
      _importNoticeMessage = null;
      _pickingImport = true;
    });
    _syncBusy();
    ImportPreviewView? stagedPreview;
    try {
      final outcome = await workspaceImportPickFile(session: activeSession);
      if (!mounted || widget.session != activeSession) return;
      switch (outcome) {
        case ImportPickOutcomeView_Staged(:final preview):
          stagedPreview = preview;
        case ImportPickOutcomeView_Cancelled():
          break;
        case ImportPickOutcomeView_Failed(:final error):
          _importNoticeMessage = transferFailureText(error, l10n: context.l10n);
      }
    } on TransferApiErrorView catch (error) {
      if (!mounted || widget.session != activeSession) return;
      _importNoticeMessage = transferApiErrorText(error, l10n: context.l10n);
    } on Object {
      if (!mounted || widget.session != activeSession) return;
      _importNoticeMessage = transferErrorText(
        TransferErrorView.corrupted,
        l10n: context.l10n,
      );
    } finally {
      if (widget.session == activeSession) {
        _pickingImport = false;
        if (mounted) {
          _status = _readStatus(activeSession).$1;
          setState(() {});
        }
        _syncBusy();
      }
    }
    if (stagedPreview != null && mounted && widget.session == activeSession) {
      await _openImportDialog(stagedPreview);
    }
  }

  Future<void> _openImportDialog(ImportPreviewView preview) async {
    if (!mounted || _importDialogRoute != null) return;
    final activeSession = widget.session;
    final route = buildImportModalRoute(
      context: context,
      session: activeSession,
      initialPreview: preview,
      onCommittingChanged: (committing) {
        if (widget.session != activeSession) return;
        _committingImport = committing;
        _syncBusy();
        if (mounted) setState(() {});
      },
    );
    _importDialogRoute = route;
    setState(() {});
    _syncBusy();
    final result = await Navigator.of(context, rootNavigator: true).push(route);
    if (identical(_importDialogRoute, route)) {
      _importDialogRoute = null;
    }
    if (!mounted || widget.session != activeSession) return;
    _committingImport = false;
    _refreshStatus();
    restoreSettingsFocus(context, [_pickFocus, _exportCsvFocus]);
    if (result case ImportDialogSaved(:final importedEntries)) {
      widget.onRefresh();
      showToast(
        context,
        context.l10n.transferImportedToast('$importedEntries'),
        tone: KToastTone.success,
      );
    }
  }

  Future<void> _onExportKdbx() async {
    if (!_status.canExport ||
        _busy ||
        _importDialogRoute != null ||
        _csvDialogRoute != null) {
      return;
    }
    final activeSession = widget.session;
    setState(() {
      _kdbxExporting = true;
      _activeExportFormat = ExportFormatView.kdbx;
    });
    _syncBusy();
    try {
      final outcome = await workspaceExportVault(
        session: activeSession,
        format: ExportFormatView.kdbx,
      );
      if (!mounted || widget.session != activeSession) return;
      switch (outcome) {
        case VaultExportOutcomeView_Exported():
          showToast(
            context,
            context.l10n.transferExportedBackupToast,
            tone: KToastTone.success,
          );
        case VaultExportOutcomeView_Cancelled():
          break;
        case VaultExportOutcomeView_Failed(:final error):
          showToast(
            context,
            transferFailureText(error, l10n: context.l10n),
            tone: KToastTone.error,
          );
      }
    } on TransferApiErrorView catch (error) {
      if (!mounted || widget.session != activeSession) return;
      showToast(
        context,
        transferApiErrorText(error, l10n: context.l10n),
        tone: KToastTone.error,
      );
    } on Object {
      if (!mounted || widget.session != activeSession) return;
      showToast(
        context,
        transferErrorText(TransferErrorView.encodeFailed, l10n: context.l10n),
        tone: KToastTone.error,
      );
    } finally {
      if (widget.session == activeSession) {
        _kdbxExporting = false;
        if (_activeExportFormat == ExportFormatView.kdbx) {
          _activeExportFormat = null;
        }
        if (mounted) {
          _status = _readStatus(activeSession).$1;
          setState(() {});
        }
        _syncBusy();
      }
    }
  }

  Future<void> _onOpenCsvExportDialog() async {
    if (!_status.canExport ||
        _busy ||
        _importDialogRoute != null ||
        _csvDialogRoute != null) {
      return;
    }
    final activeSession = widget.session;
    final latest = _readStatus(activeSession).$1;
    _status = latest;
    final route = buildCsvExportModalRoute(
      context: context,
      session: activeSession,
      warningText: csvExportWarningText(
        latest.csvExportAudit,
        l10n: context.l10n,
      ),
      onExportingChanged: (exporting) {
        if (widget.session != activeSession) return;
        _csvExporting = exporting;
        _activeExportFormat = exporting ? ExportFormatView.csv : null;
        _syncBusy();
        if (mounted) setState(() {});
      },
    );
    _csvDialogRoute = route;
    setState(() {});
    _syncBusy();
    final result = await Navigator.of(context, rootNavigator: true).push(route);
    if (identical(_csvDialogRoute, route)) {
      _csvDialogRoute = null;
    }
    if (!mounted || widget.session != activeSession) return;
    _csvExporting = false;
    if (_activeExportFormat == ExportFormatView.csv) {
      _activeExportFormat = null;
    }
    _refreshStatus();
    restoreSettingsFocus(context, [_exportCsvFocus, _pickFocus]);
    switch (result) {
      case CsvExportSucceeded():
        showToast(
          context,
          context.l10n.transferExportedCsvToast,
          tone: KToastTone.success,
        );
      case CsvExportFailed(:final message):
        showToast(context, message, tone: KToastTone.error);
      case null:
        break;
    }
  }

  Widget? _buildImportInlineNotice(AppLocalizations l10n) {
    if (_status.importBlock == ImportBlockReasonView.unsavedEntryDraft) {
      return Padding(
        padding: const EdgeInsets.only(top: KSpace.rowGap),
        child: KNotice(
          key: const Key('transfer-import-notice'),
          tone: KNoticeTone.warning,
          body: l10n.transferApiUnsavedDraft,
        ),
      );
    }
    if (_importNoticeMessage case final message?) {
      return Padding(
        padding: const EdgeInsets.only(top: KSpace.rowGap),
        child: KNotice(
          key: const Key('transfer-import-notice'),
          tone: KNoticeTone.error,
          body: message,
        ),
      );
    }
    return null;
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final ui = KUi.of(context);
    final modalOpen = _importDialogRoute != null || _csvDialogRoute != null;
    final canPickImport =
        widget.writable &&
        widget.saveBlock == null &&
        _status.canImport &&
        !_busy &&
        !modalOpen;
    final canExport = _status.canExport && !_busy && !modalOpen;

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        SettingsSection(
          title: l10n.commonImport,
          child: SettingsRows(
            children: [
              SettingsDisclosureRow(
                key: const Key('transfer-import-pick'),
                focusNode: _pickFocus,
                title: l10n.transferPickFromFile,
                busy: _importChoosingOrReading,
                onPressed: canPickImport ? _onPickImportFile : null,
              ),
            ],
          ),
        ),
        ?_buildImportInlineNotice(l10n),
        SizedBox(height: ui.touch ? KSpace.xl : KSpace.lg),
        SettingsSection(
          title: l10n.commonExport,
          child: SettingsRows(
            children: [
              SettingsDisclosureRow(
                key: const Key('transfer-export-kdbx'),
                focusNode: _exportKdbxFocus,
                title: l10n.transferExportKdbxBackup,
                busy: _kdbxExportBusy,
                onPressed: canExport ? _onExportKdbx : null,
              ),
              SettingsDisclosureRow(
                key: const Key('transfer-export-csv'),
                focusNode: _exportCsvFocus,
                title: l10n.transferExportPlaintextCsv,
                busy: _csvExportBusy,
                onPressed: canExport ? _onOpenCsvExportDialog : null,
              ),
            ],
          ),
        ),
      ],
    );
  }
}
