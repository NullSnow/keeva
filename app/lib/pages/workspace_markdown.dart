import 'package:flutter_markdown_plus/flutter_markdown_plus.dart';
import 'package:material_ui/material_ui.dart';

import '../l10n/l10n.dart';
import '../theme/theme.dart';
import '../ui/glyphs.dart';
import '../ui/ui.dart';

class WorkspaceMarkdown extends StatefulWidget {
  const WorkspaceMarkdown({
    super.key,
    required this.source,
    required this.showSource,
  });

  final String source;
  final bool showSource;

  @override
  State<WorkspaceMarkdown> createState() => _WorkspaceMarkdownState();
}

class _WorkspaceMarkdownState extends State<WorkspaceMarkdown> {
  bool _preview = false;

  @override
  Widget build(BuildContext context) {
    final ui = KUi.of(context);
    final l10n = context.l10n;
    final label = !_preview
        ? l10n.readerPreviewMarkdown
        : widget.showSource
        ? l10n.readerShowMarkdownSource
        : l10n.draftHideMarkdownPreview;
    final bodyStyle = ui.style(ui.type.body);
    final headingStyle = ui.style(KTypeTokens.workspaceHeading);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: KSpace.xs,
      children: [
        KListAction(
          key: const Key('workspace-markdown-toggle'),
          label: label,
          onPressed: () => setState(() => _preview = !_preview),
          child: Text(
            label,
            style: ui.style(ui.type.control, color: ui.colors.primary),
          ),
        ),
        if (_preview)
          SelectionArea(
            child: MarkdownBody(
              key: const Key('workspace-markdown-preview'),
              data: widget.source,
              softLineBreak: true,
              styleSheet: MarkdownStyleSheet(
                p: bodyStyle,
                code: ui.monospace(ui.type.body),
                h1: ui.style(KTypeTokens.workspaceEntryHeading),
                h2: ui.style(KTypeTokens.dialogTitle),
                h3: headingStyle,
                h4: headingStyle,
                h5: headingStyle,
                h6: headingStyle,
                blockquote: bodyStyle,
                tableHead: bodyStyle.copyWith(
                  fontWeight: headingStyle.fontWeight,
                ),
                tableBody: bodyStyle,
              ),
              // Display alt text without resolving vault-supplied paths or URLs.
              imageBuilder: (_, _, alt) => Text(alt ?? '', style: bodyStyle),
              checkboxBuilder: (checked) => Semantics(
                checked: checked,
                child: SizedBox.square(
                  dimension: KIconSize.md,
                  child: DecoratedBox(
                    decoration: BoxDecoration(
                      border: Border.all(color: ui.colors.onSurfaceVariant),
                      borderRadius: BorderRadius.circular(KRadius.check),
                    ),
                    child: checked
                        ? const Center(
                            child: GlyphIcon(Glyph.check, size: KIconSize.sm),
                          )
                        : null,
                  ),
                ),
              ),
            ),
          )
        else if (widget.showSource)
          SelectionArea(child: Text(widget.source, style: bodyStyle)),
      ],
    );
  }
}
