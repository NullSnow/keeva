import 'dart:async';

import 'package:flutter/foundation.dart' show LicenseEntry, LicenseRegistry;
import 'package:material_ui/material_ui.dart';

import '../l10n/l10n.dart';
import '../src/rust/api/update.dart';
import '../theme/theme.dart';
import '../ui/glyphs.dart' show Glyph;
import '../ui/ui.dart';
import 'about_third_party_notices.g.dart';

const _fontLicensePackages = <String>{'MiSans Fonts', 'Geist Mono'};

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

class _LicenseDetail {
  const _LicenseDetail({
    required this.title,
    required this.paragraphs,
    this.version,
    this.license,
    this.sourceUrl,
  });

  final String title;
  final List<String> paragraphs;
  final String? version;
  final String? license;
  final String? sourceUrl;
}

class _AboutLicensesDialog extends StatefulWidget {
  const _AboutLicensesDialog({required this.onClose, this.onOpenLink});

  final VoidCallback onClose;
  final Future<bool> Function(AboutLinkView link)? onOpenLink;

  @override
  State<_AboutLicensesDialog> createState() => _AboutLicensesDialogState();
}

class _AboutLicensesDialogState extends State<_AboutLicensesDialog> {
  final ScrollController _overviewScroll = ScrollController();
  final ScrollController _detailScroll = ScrollController();
  List<_LicenseDetail>? _fontLicenses;
  List<_LicenseDetail>? _flutterPackages;
  _LicenseDetail? _selected;
  bool _openingLink = false;

  @override
  void initState() {
    super.initState();
    unawaited(_loadLicenses());
  }

  @override
  void dispose() {
    _overviewScroll.dispose();
    _detailScroll.dispose();
    super.dispose();
  }

  Future<void> _loadLicenses() async {
    final fonts = <String, List<String>>{};
    final flutter = <String, List<String>>{};
    try {
      await for (final LicenseEntry entry in LicenseRegistry.licenses) {
        final text = entry.paragraphs
            .map((p) => p.text.trim())
            .where((t) => t.isNotEmpty)
            .join('\n\n');
        if (text.isEmpty) continue;
        for (final package in entry.packages) {
          if (_fontLicensePackages.contains(package)) {
            fonts.putIfAbsent(package, () => <String>[]).add(text);
            continue;
          }
          if (kExcludedDevLicensePackages.contains(package)) continue;
          flutter.putIfAbsent(package, () => <String>[]).add(text);
        }
      }
    } on Object {
      // Keep already-collected entries if a single asset stream fails.
    }
    List<_LicenseDetail> toSorted(Map<String, List<String>> map) =>
        map.entries
            .map(
              (e) => _LicenseDetail(
                title: e.key,
                paragraphs: List.unmodifiable(e.value),
              ),
            )
            .toList()
          ..sort(
            (a, b) => a.title.toLowerCase().compareTo(b.title.toLowerCase()),
          );
    if (!mounted) return;
    setState(() {
      _fontLicenses = toSorted(fonts);
      _flutterPackages = toSorted(flutter);
    });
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

  _LicenseDetail _detailFromNotice(ThirdPartyNotice notice) => _LicenseDetail(
    title: notice.name,
    version: notice.version,
    license: notice.license,
    sourceUrl: notice.sourceUrl,
    paragraphs: notice.details == null ? const [] : [notice.details!],
  );

  @override
  Widget build(BuildContext context) {
    final ui = KUi.of(context);
    final l10n = context.l10n;
    final selected = _selected;
    return KDialogShell(
      title: selected?.title ?? l10n.aboutLicenseDialogTitle,
      closeKey: const Key('about-licenses-close'),
      onClose: widget.onClose,
      headerDivider: true,
      maxWidth: KLayout.dialogMax,
      maxHeight: KReadMedia.historyHeight,
      scrollable: false,
      expandBody: true,
      bodyPadding: EdgeInsets.zero,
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
          : _buildDetail(ui, l10n, selected),
    );
  }

  Widget _sectionHeader(KUi ui, String title) => Padding(
    padding: const EdgeInsets.only(top: KSpace.lg, bottom: KSpace.sm),
    child: Semantics(
      header: true,
      child: Text(
        title,
        style: ui.style(
          KTypeTokens.settingsSection,
          color: ui.colors.onSurfaceVariant,
        ),
      ),
    ),
  );

  Widget _cardRow(
    KUi ui, {
    required bool isFirst,
    required bool isLast,
    required Widget child,
  }) {
    final c = ui.colors;
    final highContrast = MediaQuery.highContrastOf(context);
    final dividerInset = ui.touch ? KSpace.lg : KSpace.md;
    final borderRadius = BorderRadius.vertical(
      top: isFirst ? const Radius.circular(KRadius.row) : Radius.zero,
      bottom: isLast ? const Radius.circular(KRadius.row) : Radius.zero,
    );
    final sideColor = highContrast ? c.outlineStrong : c.outline;
    final sideWidth = highContrast ? KStroke.progress : KStroke.border;
    final borderSide = BorderSide(color: sideColor, width: sideWidth);
    return ClipRSuperellipse(
      borderRadius: borderRadius,
      child: DecoratedBox(
        decoration: ui.liquid
            ? BoxDecoration(
                borderRadius: borderRadius,
                color: c.surface.withValues(alpha: ui.liquidTone.settingsCard),
                border: isFirst
                    ? Border(
                        top: BorderSide(
                          color: c.surface.withValues(
                            alpha: KStateOpacity.settingsRim,
                          ),
                        ),
                      )
                    : null,
              )
            : BoxDecoration(
                borderRadius: borderRadius,
                color: c.surface,
                border: Border(
                  top: isFirst ? borderSide : BorderSide.none,
                  bottom: isLast ? borderSide : BorderSide.none,
                  left: borderSide,
                  right: borderSide,
                ),
              ),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (!isFirst)
              Divider(
                height: KStroke.border,
                color: c.outline,
                indent: dividerInset,
                endIndent: dividerInset,
              ),
            KGroupedRowScope(cardRadius: KRadius.row, child: child),
          ],
        ),
      ),
    );
  }

  Widget _buildOverview(KUi ui, AppLocalizations l10n) {
    final fonts = _fontLicenses ?? const <_LicenseDetail>[];
    final flutter = _flutterPackages;
    final items = <Widget>[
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
      _sectionHeader(ui, l10n.aboutLicenseBundledTitle),
    ];

    final bundledTotal = kBundledAssetNotices.length + fonts.length;
    for (var i = 0; i < kBundledAssetNotices.length; i++) {
      final notice = kBundledAssetNotices[i];
      items.add(
        _cardRow(
          ui,
          isFirst: i == 0,
          isLast: i == bundledTotal - 1,
          child: SettingsDisclosureRow(
            key: ValueKey('about-license-bundled-${notice.name}'),
            title: notice.name,
            value: notice.license,
            onPressed: () =>
                setState(() => _selected = _detailFromNotice(notice)),
          ),
        ),
      );
    }
    for (var i = 0; i < fonts.length; i++) {
      final font = fonts[i];
      final idx = kBundledAssetNotices.length + i;
      items.add(
        _cardRow(
          ui,
          isFirst: idx == 0,
          isLast: idx == bundledTotal - 1,
          child: SettingsDisclosureRow(
            key: ValueKey('about-license-font-${font.title}'),
            title: font.title,
            value: l10n.aboutLicenseCount(font.paragraphs.length),
            onPressed: () => setState(() => _selected = font),
          ),
        ),
      );
    }

    items.add(_sectionHeader(ui, l10n.aboutLicenseRustTitle));
    for (var i = 0; i < kRustRuntimeNotices.length; i++) {
      final crate = kRustRuntimeNotices[i];
      items.add(
        _cardRow(
          ui,
          isFirst: i == 0,
          isLast: i == kRustRuntimeNotices.length - 1,
          child: SettingsDisclosureRow(
            key: ValueKey('about-license-rust-${crate.name}-${crate.version}'),
            title: crate.name,
            subtitle: crate.version,
            value: crate.license,
            onPressed: () =>
                setState(() => _selected = _detailFromNotice(crate)),
          ),
        ),
      );
    }

    items.add(_sectionHeader(ui, l10n.aboutLicenseFlutterTitle));
    if (flutter == null) {
      items.add(
        const Padding(
          padding: EdgeInsets.symmetric(vertical: KSpace.lg),
          child: Center(child: KSpinner()),
        ),
      );
    } else if (flutter.isEmpty) {
      items.add(
        SettingsRows(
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
      );
    } else {
      for (var i = 0; i < flutter.length; i++) {
        final pkg = flutter[i];
        items.add(
          _cardRow(
            ui,
            isFirst: i == 0,
            isLast: i == flutter.length - 1,
            child: SettingsDisclosureRow(
              key: ValueKey('about-license-pkg-${pkg.title}'),
              title: pkg.title,
              value: l10n.aboutLicenseCount(pkg.paragraphs.length),
              onPressed: () => setState(() => _selected = pkg),
            ),
          ),
        );
      }
    }

    return Scrollbar(
      controller: _overviewScroll,
      thumbVisibility: true,
      child: ScrollConfiguration(
        behavior: ScrollConfiguration.of(context).copyWith(scrollbars: false),
        child: ListView.builder(
          controller: _overviewScroll,
          padding: const EdgeInsets.all(KSpace.lg),
          itemCount: items.length,
          itemBuilder: (_, index) => items[index],
        ),
      ),
    );
  }

  Widget _buildDetail(KUi ui, AppLocalizations l10n, _LicenseDetail item) {
    final metaLines = <String>[
      if (item.version case final version? when version.isNotEmpty)
        l10n.aboutLicenseVersionLabel(version),
      if (item.license case final license? when license.isNotEmpty)
        l10n.aboutLicenseSpdxLabel(license),
      if (item.sourceUrl case final url? when url.isNotEmpty)
        l10n.aboutLicenseSourceLabel(url),
    ];
    return Scrollbar(
      controller: _detailScroll,
      thumbVisibility: true,
      child: ScrollConfiguration(
        behavior: ScrollConfiguration.of(context).copyWith(scrollbars: false),
        child: SingleChildScrollView(
          controller: _detailScroll,
          padding: const EdgeInsets.all(KSpace.lg),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: KSpace.md,
            children: [
              if (metaLines.isNotEmpty)
                SettingsRows(
                  children: [
                    Padding(
                      padding: ui.settingsRowPadding,
                      child: SelectableText(
                        metaLines.join('\n'),
                        style: ui.style(
                          ui.type.caption,
                          color: ui.colors.onSurfaceVariant,
                        ),
                      ),
                    ),
                  ],
                ),
              for (final paragraph in item.paragraphs)
                SettingsRows(
                  children: [
                    Padding(
                      padding: ui.settingsRowPadding,
                      child: SelectableText(
                        paragraph,
                        style: ui.style(
                          ui.type.caption,
                          color: ui.colors.onSurface,
                        ),
                      ),
                    ),
                  ],
                ),
            ],
          ),
        ),
      ),
    );
  }
}
