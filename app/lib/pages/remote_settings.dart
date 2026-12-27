import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../host/effect_host.dart';
import '../l10n/l10n.dart';
import '../src/rust/api/ui.dart' show ClipboardCopyOutcomeView_Copied;
import '../src/rust/api/vault.dart';
import '../theme/theme.dart';
import '../ui/glyphs.dart' show Glyph;
import '../ui/ui.dart';

/// 设置 → 高级中的 Dropbox App Key 配置入口。
class DropboxAppKeySettingsSection extends StatelessWidget {
  const DropboxAppKeySettingsSection({
    super.key,
    required this.host,
    required this.projection,
  });

  final EffectHost host;
  final SettingsProjectionView projection;

  String _statusValue(AppLocalizations l10n) {
    if ((projection.customDropboxAppKey ?? '').isNotEmpty) {
      return l10n.remoteDropboxStatusCustomShort;
    }
    if (projection.hasBuiltinDropboxAppKey) {
      return l10n.remoteDropboxStatusBuiltinShort;
    }
    return l10n.remoteDropboxStatusUnconfiguredShort;
  }

  @override
  Widget build(BuildContext context) {
    final l10n =
        AppLocalizations.of(context) ??
        lookupAppLocalizations(const Locale('en'));
    return SettingsSection(
      title: l10n.settingsSectionSync,
      child: SettingsRows(
        children: [
          SettingsDisclosureRow(
            key: const Key('settings-dropbox-app-key'),
            title: l10n.remoteDropboxRowTitle,
            value: _statusValue(l10n),
            onPressed: () =>
                unawaited(showDropboxAppKeyDialog(context, host: host)),
          ),
        ],
      ),
    );
  }
}

/// 自定义 Dropbox App Key 覆盖对话框（桌面）或底部面板（手机）。
/// 若保存成功或恢复默认后 Dropbox 可用，返回 `true`。
Future<bool> showDropboxAppKeyDialog(
  BuildContext context, {
  required EffectHost host,
}) async {
  final l10n =
      AppLocalizations.of(context) ??
      lookupAppLocalizations(const Locale('en'));
  final previousFocus = FocusManager.instance.primaryFocus;
  final saved = await Navigator.of(context).push(
    confirmationRoute<bool>(
      context,
      cancelled: false,
      barrierDismissible: true,
      barrierLabel: l10n.remoteDropboxCloseDialog,
      sheetTransition: MediaQuery.sizeOf(context).width < KBreakpoint.medium,
      builder: (close) => DropboxAppKeyDialog(host: host, onClose: close),
    ),
  );
  if (previousFocus?.context != null) previousFocus!.requestFocus();
  return saved ?? false;
}

class DropboxAppKeyDialog extends StatefulWidget {
  const DropboxAppKeyDialog({
    super.key,
    required this.host,
    required this.onClose,
  });

  final EffectHost host;
  final ValueChanged<bool> onClose;

  @override
  State<DropboxAppKeyDialog> createState() => _DropboxAppKeyDialogState();
}

class _DropboxAppKeyDialogState extends State<DropboxAppKeyDialog> {
  late SettingsProjectionView _settings;
  late final StreamSubscription<void> _settingsChanges;
  late final StreamSubscription<void> _accessChanges;
  final _appKey = TextEditingController();
  final _appKeyFocus = FocusNode();
  bool _saving = false;
  bool _resetting = false;
  bool _copying = false;
  String? _appKeyError;
  String? _feedback;
  bool _feedbackError = false;

  bool get _busy => _saving || _resetting;

  bool get _canSave {
    if (_busy || !_settings.canChangeDropboxAppKey) return false;
    final trimmed = _appKey.text.trim();
    if (trimmed.isEmpty) return false;
    return trimmed != (_settings.customDropboxAppKey ?? '').trim();
  }

  @override
  void initState() {
    super.initState();
    _settings = settingsProjection();
    _appKey.text = _settings.customDropboxAppKey ?? '';
    _settingsChanges = widget.host.settingsChanges.listen((_) => _refresh());
    _accessChanges = widget.host.accessChanges.listen((_) => _refresh());
  }

  @override
  void dispose() {
    _appKey.dispose();
    _appKeyFocus.dispose();
    _settingsChanges.cancel();
    _accessChanges.cancel();
    super.dispose();
  }

  void _refresh() {
    if (!mounted) return;
    final next = settingsProjection();
    setState(() {
      _settings = next;
    });
  }

  AppLocalizations get _l10n =>
      AppLocalizations.of(context) ??
      lookupAppLocalizations(const Locale('en'));

  Future<void> _copyRedirect(DropboxRedirectKindView kind) async {
    if (_copying) return;
    setState(() => _copying = true);
    try {
      final outcome = await copyDropboxRedirectUri(kind: kind);
      if (!mounted) return;
      final copied = outcome is ClipboardCopyOutcomeView_Copied;
      KStatusToast.show(
        context,
        copied
            ? _l10n.remoteDropboxRedirectCopied
            : _l10n.remoteDropboxRedirectCopyFailed,
        tone: copied ? KToastTone.success : KToastTone.error,
      );
    } on Object {
      if (!mounted) return;
      KStatusToast.show(
        context,
        _l10n.remoteDropboxRedirectCopyFailed,
        tone: KToastTone.error,
      );
    } finally {
      if (mounted) setState(() => _copying = false);
    }
  }

  Future<void> _save({required bool resetToDefault}) async {
    final allowed = resetToDefault
        ? _settings.canResetDropboxAppKey
        : _settings.canChangeDropboxAppKey;
    if (_busy || !allowed) return;
    final trimmed = _appKey.text.trim();
    if (!resetToDefault && trimmed.isEmpty) {
      setState(() => _appKeyError = _l10n.remoteDropboxKeyRequired);
      _appKeyFocus.requestFocus();
      return;
    }
    setState(() {
      if (resetToDefault) {
        _resetting = true;
      } else {
        _saving = true;
      }
      _appKeyError = null;
      _feedback = null;
      _feedbackError = false;
    });
    try {
      await setCustomDropboxAppKey(appKey: resetToDefault ? null : trimmed);
      if (!mounted) return;
      final next = settingsProjection();
      KStatusToast.show(
        context,
        resetToDefault
            ? (_settings.hasBuiltinDropboxAppKey
                  ? _l10n.remoteDropboxResetDone
                  : _l10n.remoteDropboxClearedDone)
            : _l10n.remoteDropboxSavedDone,
        tone: KToastTone.success,
      );
      widget.onClose(next.dropboxEnabled);
    } on DropboxSupportErrorView catch (error) {
      if (!mounted) return;
      _handleSaveError(error);
    } on Object {
      if (!mounted) return;
      setState(() {
        _feedback = _l10n.remoteDropboxSaveFailed;
        _feedbackError = true;
      });
    } finally {
      if (mounted) {
        setState(() {
          _saving = false;
          _resetting = false;
        });
      }
    }
  }

  void _handleSaveError(DropboxSupportErrorView error) {
    switch (error) {
      case DropboxSupportErrorView.invalidAppKey:
        setState(() => _appKeyError = _l10n.remoteDropboxKeyInvalid);
        _appKeyFocus.requestFocus();
      case DropboxSupportErrorView.activeDropboxVault:
        final next = settingsProjection();
        setState(() {
          _settings = next;
          _feedback = _l10n.remoteDropboxLockFirst;
          _feedbackError = false;
        });
      case DropboxSupportErrorView.storage:
        setState(() {
          _feedback = _l10n.remoteDropboxSaveFailed;
          _feedbackError = true;
        });
    }
  }

  static String _redirectPlatformLabel(DropboxRedirectKindView kind) =>
      switch (kind) {
        DropboxRedirectKindView.customScheme => 'macOS / Android',
        DropboxRedirectKindView.loopback => 'Windows / Linux',
      };

  Widget _buildFooter({required bool canReset}) {
    final hasCustom = (_settings.customDropboxAppKey ?? '').isNotEmpty;
    return Row(
      spacing: KSpace.sm,
      children: [
        if (hasCustom || _settings.canResetDropboxAppKey)
          KButton(
            _settings.hasBuiltinDropboxAppKey
                ? _l10n.remoteDropboxResetDefault
                : _l10n.remoteDropboxClearCustom,
            key: const Key('dropbox-app-key-reset'),
            kind: KButtonKind.neutral,
            capsule: true,
            busy: _resetting,
            onPressed: canReset ? () => _save(resetToDefault: true) : null,
          ),
        const Spacer(),
        KButton(
          _l10n.commonCancel,
          key: const Key('dropbox-app-key-cancel'),
          kind: KButtonKind.neutral,
          capsule: true,
          onPressed: _busy ? null : () => widget.onClose(false),
        ),
        KButton(
          _l10n.commonSave,
          key: const Key('dropbox-app-key-save'),
          kind: KButtonKind.primary,
          capsule: true,
          busy: _saving,
          onPressed: _canSave ? () => _save(resetToDefault: false) : null,
        ),
      ],
    );
  }

  Widget _buildRedirectRow(KUi ui, DropboxRedirectUriView item) {
    final platform = _redirectPlatformLabel(item.kind);
    return Padding(
      padding: EdgeInsetsDirectional.fromSTEB(
        ui.metrics.fieldPadH,
        KSpace.xs,
        KSpace.xs,
        KSpace.xs,
      ),
      child: Row(
        spacing: KSpace.sm,
        children: [
          Expanded(
            child: SelectableText(
              item.uri,
              maxLines: 1,
              style: ui
                  .monospace(ui.type.caption)
                  .copyWith(color: ui.colors.onSurface),
            ),
          ),
          KIconAction(
            key: Key('dropbox-copy-redirect-${item.kind.name}'),
            glyph: Glyph.copy,
            label: _l10n.remoteDropboxRedirectCopyFor(platform),
            onPressed: _copying
                ? null
                : () => unawaited(_copyRedirect(item.kind)),
          ),
        ],
      ),
    );
  }

  Widget _buildRedirectSection(KUi ui) {
    final uris = dropboxRedirectUris();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: KSpace.labelField,
      children: [
        Text(
          _l10n.remoteDropboxRedirectLabel,
          style: ui.style(
            ui.type.fieldLabel,
            color: ui.colors.onSurfaceVariant,
          ),
        ),
        DecoratedBox(
          key: const Key('dropbox-redirect'),
          decoration: kCornerDecoration(
            color: ui.colors.container,
            borderRadius: BorderRadius.circular(KRadius.row),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              for (final (index, item) in uris.indexed) ...[
                if (index != 0)
                  Divider(
                    height: KStroke.border,
                    color: ui.colors.outline,
                    indent: ui.metrics.fieldPadH,
                    endIndent: ui.metrics.fieldPadH,
                  ),
                _buildRedirectRow(ui, item),
              ],
            ],
          ),
        ),
      ],
    );
  }

  Widget _buildBody(KUi ui, {required bool canEdit}) => Column(
    mainAxisSize: MainAxisSize.min,
    crossAxisAlignment: CrossAxisAlignment.stretch,
    spacing: KSpace.md,
    children: [
      if (!_settings.canChangeDropboxAppKey)
        KNotice(
          key: const Key('dropbox-app-key-locked-notice'),
          tone: KNoticeTone.info,
          body: switch (_settings.dropboxAppKeyBlockReason) {
            DropboxAppKeyBlockReasonView.activeDropboxVault =>
              _l10n.remoteDropboxLockFirstDetail,
            DropboxAppKeyBlockReasonView.unavailable =>
              _l10n.remoteDropboxChangeUnavailable,
            null => _l10n.remoteDropboxChangeUnavailableShort,
          },
        ),
      KField(
        label: 'App Key',
        fieldKey: const Key('dropbox-app-key-input'),
        controller: _appKey,
        focusNode: _appKeyFocus,
        hint: _settings.hasBuiltinDropboxAppKey
            ? _l10n.remoteDropboxStatusBuiltinShort
            : _l10n.remoteDropboxStatusUnconfiguredShort,
        error: _appKeyError,
        enabled: canEdit,
        reserveValidationSpace: false,
        onChanged: (_) => setState(() {
          if (_appKeyError != null) _appKeyError = null;
        }),
        onSubmitted: (_) {
          if (_canSave) unawaited(_save(resetToDefault: false));
        },
      ),
      _buildRedirectSection(ui),
      if (_feedback case final message?)
        KNotice(
          key: const Key('dropbox-app-key-feedback'),
          tone: _feedbackError ? KNoticeTone.error : KNoticeTone.info,
          body: message,
        ),
    ],
  );

  @override
  Widget build(BuildContext context) {
    final ui = KUi.of(context);
    final compact = MediaQuery.sizeOf(context).width < KBreakpoint.medium;
    final canEdit = !_busy && _settings.canChangeDropboxAppKey;
    final canReset = !_busy && _settings.canResetDropboxAppKey;
    return PopScope<bool>(
      canPop: !_busy,
      child: KDialogShell(
        key: const Key('dropbox-app-key-dialog'),
        title: _l10n.remoteDropboxRowTitle,
        compact: compact,
        showClose: !compact,
        showHandle: true,
        maxWidth: KLayout.dialogMax,
        bodyPadding: const EdgeInsets.fromLTRB(
          KSpace.lg,
          KSpace.md,
          KSpace.lg,
          KSpace.xs,
        ),
        closeKey: const Key('dropbox-app-key-close'),
        closeLabel: _l10n.remoteDropboxCloseDialog,
        onClose: _busy ? null : () => widget.onClose(false),
        footer: _buildFooter(canReset: canReset),
        child: _buildBody(ui, canEdit: canEdit),
      ),
    );
  }
}
