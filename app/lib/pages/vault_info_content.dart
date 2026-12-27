import 'package:material_ui/material_ui.dart';

import '../host/effect_host.dart' show fileManagerRevealLabel;
import '../l10n/l10n.dart';
import '../src/rust/api/access.dart';
import '../src/rust/api/remote.dart';
import '../src/rust/api/workspace.dart' show WriteRestrictionView;
import '../theme/theme.dart';
import '../ui/glyphs.dart';
import '../ui/ui.dart';
import 'access_feedback.dart' show VaultLabel;
import 'shared/core_labels.dart';

class VaultInfoBody extends StatelessWidget {
  const VaultInfoBody({
    super.key,
    required this.vault,
    required this.showReveal,
    this.compact = false,
    this.onReveal,
    this.onForget,
    this.forgetKey,
    this.status,
    this.writeRestriction,
    this.alwaysShowFileName = false,
  });

  final VaultSummary vault;
  final bool compact;
  final bool alwaysShowFileName;
  final bool showReveal;
  final VoidCallback? onReveal;
  final VoidCallback? onForget;
  final Key? forgetKey;
  final String? status;
  final WriteRestrictionView? writeRestriction;

  String _fullPath(AppLocalizations l) {
    final fileName = fallbackFileName(vault.fileName, l10n: l);
    final dir = vault.directory.trim();
    if (dir.isEmpty) return fileName;
    final sep = dir.endsWith('/') ? '' : '/';
    return '$dir$sep$fileName';
  }

  /// Insert zero-width break hints after `/` so long paths wrap at folder
  /// boundaries instead of splitting mid-word or mid-`.kdbx`.
  String _breakablePath(String path) => path.replaceAll('/', '/\u200B');

  Widget _sourceRow(
    AppLocalizations l,
    KUi ui,
    TextStyle muted,
    TextStyle valueStyle,
  ) {
    final colors = ui.colors;
    final (
      Glyph glyph,
      Color iconColor,
      String label,
    ) = switch (vault.sourceKind) {
      VaultSourceKindView.local => (
        Glyph.folder,
        colors.onSurfaceVariant,
        l.commonLocal,
      ),
      VaultSourceKindView.dropbox => (
        Glyph.providerDropbox,
        colors.blue,
        'Dropbox',
      ),
      VaultSourceKindView.webDav => (
        Glyph.providerWebdav,
        colors.teal,
        (vault.sourceLabel?.trim().isNotEmpty == true)
            ? vault.sourceLabel!.trim()
            : 'WebDAV',
      ),
    };
    return Row(
      crossAxisAlignment: CrossAxisAlignment.center,
      spacing: KSpace.md,
      children: [
        Text(l.vaultInfoSourceLabel, style: muted),
        Expanded(
          child: Row(
            mainAxisAlignment: MainAxisAlignment.end,
            mainAxisSize: MainAxisSize.min,
            spacing: KSpace.xs,
            children: [
              GlyphIcon(glyph, size: KIconSize.sm, color: iconColor),
              Flexible(
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: valueStyle,
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }

  Widget _kvRow(KUi ui, TextStyle muted, String label, Widget value) => Row(
    crossAxisAlignment: CrossAxisAlignment.start,
    spacing: KSpace.md,
    children: [
      Text(label, style: muted),
      Expanded(
        child: Align(alignment: AlignmentDirectional.centerEnd, child: value),
      ),
    ],
  );

  Widget _fileRow(
    AppLocalizations l,
    KUi ui,
    TextStyle muted,
    TextStyle valueStyle,
  ) => _kvRow(
    ui,
    muted,
    l.vaultInfoFileLabel,
    Text(
      _breakablePath(_fullPath(l)),
      textAlign: TextAlign.end,
      style: valueStyle,
    ),
  );

  Widget _formatRow(
    AppLocalizations l,
    KUi ui,
    TextStyle muted,
    TextStyle valueStyle,
  ) {
    final minor = vault.kdbxMinor;
    final versionLabel = minor == null ? l.commonUnknown : 'KDBX 4.$minor';
    return _kvRow(
      ui,
      muted,
      l.vaultInfoFormatLabel,
      Text(
        versionLabel,
        key: minor == null
            ? const Key('vault-info-version-unknown')
            : const Key('vault-info-version'),
        textAlign: TextAlign.end,
        style: valueStyle.copyWith(
          fontFeatures: const [FontFeature.tabularFigures()],
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final l = context.l10n;
    final ui = KUi.of(context);
    final colors = ui.colors;
    final muted = ui.style(
      KTypeTokens.infoLabel,
      color: colors.onSurfaceVariant,
    );
    final valueStyle = ui.style(KTypeTokens.infoValue);
    final showFinder = showReveal && vault.canRevealInFileManager;
    final isReadOnly =
        vault.readOnly || writeRestriction == WriteRestrictionView.offlineCache;
    final hasActions = showFinder || onForget != null;

    final actionRows = <Widget>[
      if (showFinder)
        KMenuRow(
          key: const Key('vault-info-reveal'),
          label: fileManagerRevealLabel(Theme.of(context).platform, l10n: l),
          leading: GlyphIcon(
            Glyph.folder,
            size: ui.metrics.buttonIcon,
            color: colors.primary,
          ),
          closeOnPressed: false,
          onPressed: onReveal,
        ),
      if (onForget case final forget?)
        KMenuRow(
          key: forgetKey,
          label: l.vaultInfoForgetRecent,
          destructive: true,
          leading: GlyphIcon(
            Glyph.removeItem,
            size: ui.metrics.buttonIcon,
            color: colors.error,
          ),
          closeOnPressed: false,
          onPressed: forget,
        ),
    ];

    final statusNote = writeRestriction == WriteRestrictionView.offlineCache
        ? l.commonOfflineCache
        : status;
    final detailRows = <Widget>[
      _sourceRow(l, ui, muted, valueStyle),
      _formatRow(l, ui, muted, valueStyle),
      _fileRow(l, ui, muted, valueStyle),
      if (statusNote case final reason?)
        _kvRow(
          ui,
          muted,
          l.vaultInfoStatusLabel,
          Text(reason, textAlign: TextAlign.end, style: valueStyle),
        ),
    ];
    final details = Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final (index, row) in detailRows.indexed) ...[
          if (index != 0) ...[
            const SizedBox(height: KSpace.sm),
            Divider(
              height: KStroke.border,
              thickness: KStroke.border,
              color: colors.outline,
            ),
            const SizedBox(height: KSpace.sm),
          ],
          row,
        ],
      ],
    );

    if (compact) {
      return Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: KSpace.sm,
        children: [
          KSheetGroup(
            children: [
              Padding(padding: const EdgeInsets.all(KSpace.md), child: details),
            ],
          ),
          if (hasActions) KSheetGroup(children: actionRows),
        ],
      );
    }

    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(
            KControlShared.menuPadH,
            KSpace.xs,
            KControlShared.menuPadH,
            KSpace.sm,
          ),
          child: Row(
            spacing: KSpace.sm,
            children: [
              KVaultBadge(
                fill: colors.primaryContainer,
                ink: colors.onPrimaryContainer,
                compact: true,
              ),
              Expanded(
                child: Text(
                  vault.label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: ui
                      .style(ui.type.control, color: colors.onSurface)
                      .copyWith(fontWeight: KTypeTokens.semibold),
                ),
              ),
              if (isReadOnly)
                KStatusChip(
                  label: l.commonReadOnly,
                  tone: KStatusTone.warning,
                  pill: true,
                ),
            ],
          ),
        ),
        Padding(
          padding: const EdgeInsets.symmetric(
            horizontal: KControlShared.menuPadH,
          ),
          child: Divider(
            height: KStroke.border,
            thickness: KStroke.border,
            color: colors.outline,
          ),
        ),
        Padding(
          padding: const EdgeInsets.all(KControlShared.menuPadH),
          child: details,
        ),
        if (hasActions) ...[
          Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: KControlShared.menuPadH,
            ),
            child: Divider(
              height: KStroke.border,
              thickness: KStroke.border,
              color: colors.outline,
            ),
          ),
          const SizedBox(height: KSpace.xs),
          ...actionRows,
        ],
      ],
    );
  }
}
