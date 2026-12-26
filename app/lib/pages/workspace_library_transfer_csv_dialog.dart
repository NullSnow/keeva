import 'package:flutter/scheduler.dart' show SchedulerBinding;
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:material_ui/material_ui.dart';

import '../src/rust/api/workspace_transfer.dart';
import '../theme/theme.dart';
import '../ui/glyphs.dart';
import '../ui/ui.dart';
import 'workspace_library_transfer_copy.dart';

sealed class CsvExportDialogResult {
  const CsvExportDialogResult();
}

final class CsvExportSucceeded extends CsvExportDialogResult {
  const CsvExportSucceeded();
}

final class CsvExportFailed extends CsvExportDialogResult {
  const CsvExportFailed(this.message);

  final String message;
}

KModalRoute<CsvExportDialogResult?> buildCsvExportModalRoute({
  required BuildContext context,
  required String session,
  required String warningText,
  required ValueChanged<bool> onExportingChanged,
}) => KModalRoute<CsvExportDialogResult?>(
  context: context,
  dismissResult: null,
  sheetTransition: MediaQuery.sizeOf(context).width < KBreakpoint.medium,
  builder: (_) => WorkspaceCsvExportDialog(
    session: session,
    warningText: warningText,
    onExportingChanged: onExportingChanged,
  ),
);

class WorkspaceCsvExportDialog extends StatefulWidget {
  const WorkspaceCsvExportDialog({
    super.key,
    required this.session,
    required this.warningText,
    required this.onExportingChanged,
  });

  final String session;
  final String warningText;
  final ValueChanged<bool> onExportingChanged;

  @override
  State<WorkspaceCsvExportDialog> createState() =>
      _WorkspaceCsvExportDialogState();
}

class _WorkspaceCsvExportDialogState extends State<WorkspaceCsvExportDialog> {
  final _passwordController = TextEditingController();
  final _passwordFocus = FocusNode();
  bool _revealPassword = false;
  bool _exporting = false;
  bool _closed = false;
  String? _passwordError;

  @override
  void dispose() {
    if (_exporting) {
      _exporting = false;
      final onExportingChanged = widget.onExportingChanged;
      SchedulerBinding.instance.addPostFrameCallback((_) {
        onExportingChanged(false);
      });
    }
    _passwordController.clear();
    _passwordController.dispose();
    _passwordFocus.dispose();
    super.dispose();
  }

  void _close([CsvExportDialogResult? result]) {
    if (_closed) return;
    _passwordController.clear();
    if (!mounted || ModalRoute.of(context)?.isCurrent != true) return;
    _closed = true;
    Navigator.of(context).pop(result);
  }

  Future<void> _submitCsvExport() async {
    if (_exporting || _closed) return;
    final password = _passwordController.text;
    if (password.isEmpty) {
      setState(() => _passwordError = '主密码不正确');
      _passwordFocus.requestFocus();
      return;
    }
    setState(() {
      _exporting = true;
      _passwordError = null;
    });
    widget.onExportingChanged(true);
    try {
      final outcome = await workspaceExportVault(
        session: widget.session,
        format: ExportFormatView.csv,
        currentPassword: password,
      );
      if (!mounted || _closed) return;
      switch (outcome) {
        case VaultExportOutcomeView_Exported():
          _close(const CsvExportSucceeded());
        case VaultExportOutcomeView_Cancelled():
          _close(null);
        case VaultExportOutcomeView_Failed(:final error):
          if (error case TransferFailureView_Transfer(
            field0: TransferErrorView.wrongPassword,
          )) {
            setState(() => _passwordError = '主密码不正确');
            _passwordFocus.requestFocus();
          } else {
            _close(CsvExportFailed(transferFailureText(error)));
          }
      }
    } on TransferApiErrorView catch (error) {
      if (!mounted || _closed) return;
      if (error == TransferApiErrorView.wrongPassword) {
        setState(() => _passwordError = '主密码不正确');
        _passwordFocus.requestFocus();
      } else {
        _close(CsvExportFailed(transferApiErrorText(error)));
      }
    } on Object {
      if (!mounted || _closed) return;
      _close(const CsvExportFailed('生成导出文件失败'));
    } finally {
      if (_exporting) {
        _exporting = false;
        widget.onExportingChanged(false);
        if (mounted && !_closed) setState(() {});
      }
    }
  }

  @override
  Widget build(BuildContext context) => PopScope(
    canPop: !_exporting,
    onPopInvokedWithResult: (didPop, _) {
      if (didPop) _passwordController.clear();
    },
    child: CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.escape): () {
          if (!_exporting) _close(null);
        },
      },
      child: KDialogShell(
        key: const Key('transfer-csv-dialog'),
        title: '导出明文 CSV？',
        maxWidth: KLayout.dialogMax,
        showClose: false,
        onClose: _exporting ? null : () => _close(null),
        footer: Wrap(
          alignment: WrapAlignment.end,
          spacing: KSpace.sm,
          runSpacing: KConfirm.stackGap,
          children: [
            KButton(
              '取消',
              key: const Key('transfer-csv-cancel'),
              kind: KButtonKind.secondary,
              layout: KButtonLayout.confirmation,
              onPressed: _exporting ? null : () => _close(null),
            ),
            KButton(
              '导出',
              key: const Key('transfer-csv-submit'),
              kind: KButtonKind.primary,
              layout: KButtonLayout.confirmation,
              busy: _exporting,
              onPressed: _exporting ? null : _submitCsvExport,
            ),
          ],
        ),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: KSpace.md,
          children: [
            KNotice(
              key: const Key('transfer-csv-warning-notice'),
              tone: KNoticeTone.warning,
              body: widget.warningText,
            ),
            KField(
              key: const Key('transfer-csv-password'),
              label: '当前主密码',
              controller: _passwordController,
              focusNode: _passwordFocus,
              obscure: !_revealPassword,
              sensitive: true,
              autofocus: true,
              enabled: !_exporting,
              reserveValidationSpace: false,
              error: _passwordError,
              trailing: KIconAction(
                label: _revealPassword ? '隐藏密码' : '显示密码',
                glyph: _revealPassword ? Glyph.eyeOff : Glyph.eye,
                onPressed: _exporting
                    ? null
                    : () => setState(() => _revealPassword = !_revealPassword),
              ),
              onChanged: (_) {
                if (_passwordError != null) {
                  setState(() => _passwordError = null);
                }
              },
              onSubmitted: (_) => _submitCsvExport(),
            ),
          ],
        ),
      ),
    ),
  );
}
