import 'package:material_ui/material_ui.dart';

import '../l10n/l10n.dart';
import '../theme/theme.dart';
import 'glyphs.dart' show Glyph, GlyphIcon;
import 'src/k_action.dart' show KGroupedRowScope, KListAction, KSpinner;
import 'src/k_context.dart';

/// Focus the first available control after the detail pane rebuilds.
void restoreSettingsFocus(BuildContext context, List<FocusNode> targets) {
  WidgetsBinding.instance.addPostFrameCallback((_) {
    if (!context.mounted || ModalRoute.isCurrentOf(context) == false) return;
    for (final target in targets) {
      if (target.parent != null && target.canRequestFocus) {
        target.requestFocus();
        return;
      }
    }
  });
}

class SettingsSection extends StatelessWidget {
  const SettingsSection({
    super.key,
    required this.title,
    required this.child,
    this.footer,
  });

  final String title;
  final Widget child;
  final String? footer;

  @override
  Widget build(BuildContext context) {
    final ui = KUi.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Semantics(
          header: true,
          child: Text(
            title,
            style: ui.style(
              KTypeTokens.settingsSection,
              color: ui.colors.onSurfaceVariant,
            ),
          ),
        ),
        const SizedBox(height: KSpace.sm),
        child,
        if (footer case final note?)
          Padding(
            padding: const EdgeInsets.only(
              top: KSpace.sm,
              left: KSpace.xs,
              right: KSpace.xs,
            ),
            child: Text(
              note,
              style: ui.style(
                ui.type.caption,
                color: ui.colors.onSurfaceVariant,
              ),
            ),
          ),
      ],
    );
  }
}

class SettingsRows extends StatelessWidget {
  const SettingsRows({
    super.key,
    required this.children,
    this.radius = KRadius.row,
  });

  final List<Widget> children;
  final double radius;

  @override
  Widget build(BuildContext context) {
    final ui = KUi.of(context);
    final c = ui.colors;
    final highContrast = MediaQuery.highContrastOf(context);
    final dividerInset = ui.touch ? KSpace.lg : KSpace.md;
    final borderRadius = BorderRadius.circular(radius);
    return ClipRSuperellipse(
      borderRadius: borderRadius,
      child: DecoratedBox(
        decoration: ui.liquid
            ? BoxDecoration(
                borderRadius: borderRadius,
                color: c.surface.withValues(alpha: ui.liquidTone.settingsCard),
                border: Border(
                  top: BorderSide(
                    color: c.surface.withValues(
                      alpha: KStateOpacity.settingsRim,
                    ),
                  ),
                ),
              )
            : kCornerDecoration(
                borderRadius: borderRadius,
                color: c.surface,
                side: BorderSide(
                  color: highContrast ? c.outlineStrong : c.outline,
                  width: highContrast ? KStroke.progress : KStroke.border,
                ),
              ),
        child: KGroupedRowScope(
          cardRadius: radius,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              for (final (index, child) in children.indexed) ...[
                if (index != 0)
                  Divider(
                    height: KStroke.border,
                    color: c.outline,
                    indent: dividerInset,
                    endIndent: dividerInset,
                  ),
                child,
              ],
            ],
          ),
        ),
      ),
    );
  }
}

class SettingsActionRow extends StatelessWidget {
  const SettingsActionRow({
    super.key,
    required this.title,
    this.subtitle,
    this.actions = const [],
    this.compact,
    this.titleColor,
  });

  final String title;
  final String? subtitle;
  final List<Widget> actions;
  final bool? compact;
  final Color? titleColor;

  @override
  Widget build(BuildContext context) {
    final ui = KUi.of(context);
    final titleText = Text(
      title,
      style: ui.style(ui.settingsRowTitle, color: titleColor),
    );
    final label = subtitle == null
        ? titleText
        : Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            spacing: KSpace.xs,
            children: [
              titleText,
              Text(
                subtitle!,
                style: ui.style(
                  ui.type.caption,
                  color: ui.colors.onSurfaceVariant,
                ),
              ),
            ],
          );
    final Widget body;
    if (actions.isEmpty) {
      body = Align(alignment: AlignmentDirectional.centerStart, child: label);
    } else {
      final wrappedActions = Wrap(
        alignment: WrapAlignment.end,
        crossAxisAlignment: WrapCrossAlignment.center,
        spacing: KSpace.sm,
        runSpacing: KSpace.sm,
        children: actions,
      );
      body = OverflowBar(
        alignment: MainAxisAlignment.spaceBetween,
        overflowAlignment: OverflowBarAlignment.start,
        spacing: KSpace.md,
        overflowSpacing: KSpace.sm,
        children: [label, wrappedActions],
      );
    }
    return ConstrainedBox(
      constraints: BoxConstraints(minHeight: ui.metrics.settingsRow),
      child: Padding(padding: ui.settingsRowPadding, child: body),
    );
  }
}

class SettingsDisclosureRow extends StatelessWidget {
  const SettingsDisclosureRow({
    super.key,
    required this.title,
    this.subtitle,
    this.value,
    this.valueColor,
    this.titleColor,
    this.busy = false,
    this.showChevron = true,
    this.focusNode,
    this.onPressed,
  });

  final String title;
  final String? subtitle;
  final String? value;
  final Color? valueColor;
  final Color? titleColor;
  final bool busy;
  final bool showChevron;
  final FocusNode? focusNode;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) {
    final ui = KUi.of(context);
    final labelParts = <String>[
      title,
      if (subtitle case final text? when text.isNotEmpty) text,
      if (value case final text? when text.isNotEmpty) text,
    ];
    final semanticLabel = labelParts.join(
      AppLocalizations.of(context)?.listSeparator ?? ', ',
    );
    final titleText = Text(
      title,
      style: ui.style(ui.settingsRowTitle, color: titleColor),
    );
    final label = subtitle == null
        ? titleText
        : Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            spacing: KSpace.xs,
            children: [
              titleText,
              Text(
                subtitle!,
                style: ui.style(
                  ui.type.caption,
                  color: ui.colors.onSurfaceVariant,
                ),
              ),
            ],
          );
    final indicator = busy
        ? const KSpinner()
        : showChevron
        ? GlyphIcon(
            Glyph.chevronRight,
            size: ui.metrics.buttonIcon,
            color: ui.colors.onSurfaceVariant,
          )
        : null;
    final body = LayoutBuilder(
      builder: (context, constraints) => Row(
        spacing: KSpace.sm,
        children: [
          Expanded(child: label),
          if (value case final text? when text.isNotEmpty)
            ConstrainedBox(
              constraints: BoxConstraints(maxWidth: constraints.maxWidth / 2),
              child: Text(
                text,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: ui.style(
                  ui.type.caption,
                  color: valueColor ?? ui.colors.onSurfaceVariant,
                ),
              ),
            ),
          ?indicator,
        ],
      ),
    );
    final padded = Padding(padding: ui.settingsRowPadding, child: body);
    if (!showChevron && onPressed == null) {
      return ConstrainedBox(
        constraints: BoxConstraints(minHeight: ui.metrics.settingsRow),
        child: padded,
      );
    }
    return KListAction(
      label: semanticLabel,
      cornerRadius: 0,
      minHeight: ui.metrics.settingsRow,
      focusNode: focusNode,
      onPressed: busy ? null : onPressed,
      child: padded,
    );
  }
}
