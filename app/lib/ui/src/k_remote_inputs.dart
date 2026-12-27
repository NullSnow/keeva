import 'package:material_ui/material_ui.dart';

import '../../l10n/l10n.dart';
import '../../theme/theme.dart';
import '../glyphs.dart';
import 'k_action.dart';
import 'k_context.dart';

class KCreateLocationField extends StatelessWidget {
  const KCreateLocationField({
    super.key,
    required this.label,
    required this.valueLabel,
    required this.leadingGlyph,
    this.leadingColor,
    this.open = false,
    this.enabled = true,
    this.onPressed,
    this.focusNode,
    this.triggerKey,
    this.labelKey,
  });

  final String label;
  final String valueLabel;
  final Glyph leadingGlyph;
  final Color? leadingColor;
  final bool open;
  final bool enabled;
  final VoidCallback? onPressed;
  final FocusNode? focusNode;
  final Key? triggerKey;
  final Key? labelKey;

  Widget _buildFieldContent(KUi ui) {
    final c = ui.colors;
    return Padding(
      padding: EdgeInsets.symmetric(horizontal: ui.metrics.fieldPadH),
      child: Row(
        spacing: KSpace.sm,
        children: [
          GlyphIcon(
            leadingGlyph,
            size: ui.metrics.buttonIcon,
            color: enabled ? (leadingColor ?? c.onSurfaceVariant) : ui.disabled,
          ),
          Expanded(
            child: Text(
              valueLabel,
              key: labelKey,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: ui.style(
                ui.type.body,
                color: enabled ? c.onSurface : ui.disabled,
              ),
            ),
          ),
          RotatedBox(
            quarterTurns: open ? 2 : 0,
            child: GlyphIcon(
              Glyph.chevron,
              size: ui.metrics.buttonIcon,
              color: enabled ? c.onSurfaceVariant : ui.disabled,
            ),
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final l10n =
        AppLocalizations.of(context) ??
        lookupAppLocalizations(const Locale('en'));
    final ui = KUi.of(context);
    final c = ui.colors;
    final hc = MediaQuery.highContrastOf(context);
    final radius = ui.liquid ? KRadius.liquidField : KRadius.control;
    final restingFill = ui.liquid
        ? Color.lerp(c.container, c.surface, ui.liquidTone.input)!
        : c.container;
    final borderColor = open
        ? c.primary
        : (hc && enabled ? c.outlineStrong : c.outline);
    final borderWidth = open || (hc && enabled)
        ? KStroke.focus
        : KStroke.border;
    final content = _buildFieldContent(ui);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(
          label,
          style: ui.style(ui.type.fieldLabel, color: c.onSurfaceVariant),
        ),
        const SizedBox(height: KSpace.labelField),
        DecoratedBox(
          decoration: kCornerDecoration(
            color: open
                ? c.surface
                : enabled
                ? restingFill
                : c.containerHigh,
            borderRadius: BorderRadius.circular(radius),
            side: BorderSide(color: borderColor, width: borderWidth),
          ),
          child: enabled && onPressed != null
              ? KListAction(
                  key: triggerKey,
                  focusNode: focusNode,
                  label: l10n.uiRemoteFieldLabelA11y(label, valueLabel),
                  minHeight: ui.fieldExtent,
                  cornerRadius: radius,
                  onPressed: onPressed!,
                  child: content,
                )
              : Semantics(
                  key: triggerKey,
                  enabled: false,
                  label: l10n.uiRemoteFieldLabelA11y(label, valueLabel),
                  child: ConstrainedBox(
                    constraints: BoxConstraints(minHeight: ui.fieldExtent),
                    child: Center(child: content),
                  ),
                ),
        ),
      ],
    );
  }
}
