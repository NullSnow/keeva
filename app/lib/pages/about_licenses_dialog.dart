import 'dart:async';

import 'package:flutter/foundation.dart' show LicenseEntry, LicenseRegistry;
import 'package:material_ui/material_ui.dart';

import '../l10n/l10n.dart';
import '../src/rust/api/update.dart';
import '../theme/theme.dart';
import '../ui/glyphs.dart' show Glyph;
import '../ui/ui.dart';

Future<void> showAboutLicensesDialog(
  BuildContext context, {
  Future<bool> Function(AboutLinkView link)? onOpenLink,
}) {
  return Navigator.of(context, rootNavigator: true).push<void>(
    KModalRoute<void>(
      context: context,
      barrierDismissible: true,
      builder: (routeContext) => _AboutLicensesDialog(
        onClose: () => Navigator.of(routeContext).pop(),
        onOpenLink: onOpenLink,
      ),
    ),
  );
}

class _PackageLicenses {
  const _PackageLicenses(this.name, this.paragraphs);

  final String name;
  final List<String> paragraphs;
}

class _AboutLicensesDialog extends StatefulWidget {
  const _AboutLicensesDialog({required this.onClose, this.onOpenLink});

  final VoidCallback onClose;
  final Future<bool> Function(AboutLinkView link)? onOpenLink;

  @override
  State<_AboutLicensesDialog> createState() => _AboutLicensesDialogState();
}

class _AboutLicensesDialogState extends State<_AboutLicensesDialog> {
  List<_PackageLicenses>? _packages;
  _PackageLicenses? _selected;
  bool _openingLink = false;

  @override
  void initState() {
    super.initState();
    unawaited(_loadLicenses());
  }

  Future<void> _loadLicenses() async {
    final grouped = <String, List<String>>{};
    try {
      await for (final LicenseEntry entry in LicenseRegistry.licenses) {
        final text = entry.paragraphs
            .map((p) => p.text.trim())
            .where((t) => t.isNotEmpty)
            .join('\n\n');
        if (text.isEmpty) continue;
        for (final package in entry.packages) {
          grouped.putIfAbsent(package, () => <String>[]).add(text);
        }
      }
    } on Object {
      // Keep already-collected entries if a single asset stream fails.
    }
    final sorted =
        grouped.entries
            .map((e) => _PackageLicenses(e.key, List.unmodifiable(e.value)))
            .toList()
          ..sort(
            (a, b) => a.name.toLowerCase().compareTo(b.name.toLowerCase()),
          );
    if (!mounted) return;
    setState(() => _packages = sorted);
  }

  Future<void> _openFullLicense() async {
    if (_openingLink) return;
    setState(() => _openingLink = true);
    var opened = false;
    try {
      final opener = widget.onOpenLink ?? ((link) => openAboutLink(link: link));
      opened = await opener(AboutLinkView.openSourceLicense);
    } on Object {
      opened = false;
    } finally {
      if (mounted) {
        setState(() => _openingLink = false);
      }
    }
    if (!opened && mounted) {
      KStatusToast.show(
        context,
        context.l10n.aboutOpenLinkFailed,
        tone: KToastTone.error,
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    final ui = KUi.of(context);
    final l10n = context.l10n;
    final selected = _selected;
    return KDialogShell(
      title: selected?.name ?? l10n.aboutLicenseDialogTitle,
      closeKey: const Key('about-licenses-close'),
      onClose: widget.onClose,
      headerDivider: true,
      maxWidth: KLayout.dialogMax,
      maxHeight: KReadMedia.historyHeight,
      leading: selected == null
          ? null
          : KIconAction(
              key: const Key('about-licenses-back'),
              label: l10n.commonBack,
              glyph: Glyph.back,
              onPressed: () => setState(() => _selected = null),
            ),
      child: selected == null
          ? _buildOverview(ui, l10n)
          : _buildDetail(ui, selected),
    );
  }

  Widget _buildOverview(KUi ui, AppLocalizations l10n) {
    final packages = _packages;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: KSpace.lg,
      children: [
        SettingsRows(
          children: [
            Padding(
              padding: ui.settingsRowPadding,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: KSpace.sm,
                children: [
                  Row(
                    spacing: KSpace.sm,
                    children: [
                      Text(
                        'Keeva',
                        style: ui
                            .style(ui.settingsRowTitle)
                            .copyWith(fontWeight: KTypeTokens.semibold),
                      ),
                      const KStatusChip(
                        label: 'Apache-2.0',
                        tone: KStatusTone.neutral,
                      ),
                    ],
                  ),
                  Text(
                    l10n.aboutLicenseAppSummary,
                    style: ui.style(
                      ui.type.caption,
                      color: ui.colors.onSurfaceVariant,
                    ),
                  ),
                  KButton(
                    l10n.aboutLicenseViewFull,
                    key: const Key('about-license-view-source'),
                    kind: KButtonKind.neutral,
                    layout: KButtonLayout.compact,
                    capsule: true,
                    busy: _openingLink,
                    onPressed: _openingLink
                        ? null
                        : () => unawaited(_openFullLicense()),
                  ),
                ],
              ),
            ),
          ],
        ),
        SettingsSection(
          title: l10n.aboutLicenseThirdPartyTitle,
          child: switch (packages) {
            null => Padding(
              padding: const EdgeInsets.symmetric(vertical: KSpace.lg),
              child: const Center(child: KSpinner()),
            ),
            [] => SettingsRows(
              children: [
                Padding(
                  padding: ui.settingsRowPadding,
                  child: Text(
                    l10n.aboutLicenseEmpty,
                    style: ui.style(
                      ui.type.caption,
                      color: ui.colors.onSurfaceVariant,
                    ),
                  ),
                ),
              ],
            ),
            _ => SettingsRows(
              children: [
                for (final pkg in packages)
                  SettingsDisclosureRow(
                    key: ValueKey('about-license-pkg-${pkg.name}'),
                    title: pkg.name,
                    value: l10n.aboutLicenseCount(pkg.paragraphs.length),
                    onPressed: () => setState(() => _selected = pkg),
                  ),
              ],
            ),
          },
        ),
      ],
    );
  }

  Widget _buildDetail(KUi ui, _PackageLicenses pkg) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: KSpace.md,
      children: [
        for (final paragraph in pkg.paragraphs)
          SettingsRows(
            children: [
              Padding(
                padding: ui.settingsRowPadding,
                child: SelectableText(
                  paragraph,
                  style: ui.style(ui.type.caption, color: ui.colors.onSurface),
                ),
              ),
            ],
          ),
      ],
    );
  }
}
