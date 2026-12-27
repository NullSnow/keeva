import 'package:material_ui/material_ui.dart';

import '../host/effect_host.dart' show supportsSystemAutofillSettings;
import '../src/rust/api/access.dart';
import '../src/rust/api/diagnostics.dart';
import '../src/rust/api/update.dart';
import '../src/rust/api/vault.dart'
    show
        ClipboardTimeoutView,
        IdleTimeoutView,
        SettingsProjectionView,
        UnlockLandingView;
import '../src/rust/api/workspace_save.dart';
import '../theme/theme.dart';
import '../ui/glyphs.dart';
import '../ui/ui.dart';
import 'workspace_library_settings_views.dart';

const kIdleOptions = {
  IdleTimeoutView.oneMinute: '1 分钟',
  IdleTimeoutView.fiveMinutes: '5 分钟',
  IdleTimeoutView.fifteenMinutes: '15 分钟',
  IdleTimeoutView.thirtyMinutes: '30 分钟',
};

const kClipboardOptions = {
  ClipboardTimeoutView.fifteenSeconds: '15 秒',
  ClipboardTimeoutView.thirtySeconds: '30 秒',
  ClipboardTimeoutView.oneMinute: '1 分钟',
};

const kUnlockLandingOptions = {
  UnlockLandingView.all: '全部',
  UnlockLandingView.totp: '二次验证码',
  UnlockLandingView.lastSection: '上次停留',
};

enum SettingsCategory {
  appearance('外观', IdentityGlyph.palette),
  security('安全', IdentityGlyph.timer),
  autofill('自动填充', IdentityGlyph.key),
  vaults('密码库', IdentityGlyph.vault),
  storage('存储', IdentityGlyph.globe),
  advanced('高级', IdentityGlyph.terminal),
  about('关于', IdentityGlyph.star),
  general('常规', IdentityGlyph.vault, LibrarySettingsSection.general),
  credentials('密码与密钥', IdentityGlyph.lock, LibrarySettingsSection.credentials),
  transfer('导入与导出', IdentityGlyph.folder, LibrarySettingsSection.transfer);

  const SettingsCategory(this.title, this.glyph, [this.section]);

  final String title;
  final IdentityGlyph glyph;
  final LibrarySettingsSection? section;

  (Color, Color) mark(KColors c) => switch (this) {
    appearance || general || vaults || about => (c.blueC, c.onBlueC),
    autofill => (c.orangeC, c.onOrangeC),
    security || transfer || storage => (c.tealC, c.onTealC),
    advanced => (c.neutralC, c.onNeutralC),
    credentials => (c.roseC, c.onRoseC),
  };
}

class SettingsFocusNodes {
  final navScope = FocusScopeNode(
    debugLabel: 'settings-navigation',
    traversalEdgeBehavior: TraversalEdgeBehavior.parentScope,
  );
  final navFocus = {
    for (final c in SettingsCategory.values)
      c: FocusNode(debugLabel: 'settings-category-${c.name}'),
  };
  final detailHeading = FocusNode(
    debugLabel: 'settings-detail-heading',
    skipTraversal: true,
  );
  final backFocus = FocusNode(debugLabel: 'settings-back');

  void focusAfterLayout(
    FocusNode target, {
    required bool Function() isMounted,
  }) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (isMounted() && target.context != null && target.canRequestFocus) {
        target.requestFocus();
      }
    });
  }

  void dispose() {
    navScope.dispose();
    for (final node in navFocus.values) {
      node.dispose();
    }
    detailHeading.dispose();
    backFocus.dispose();
  }
}

/// Close/return button wrapped with pointer-down blur suppression.
Widget buildSettingsReturnButton({
  required String label,
  required Glyph glyph,
  required bool busy,
  bool compact = false,
  required VoidCallback onLeaveRoute,
  VoidCallback? onPrepareLeaveRoute,
  VoidCallback? onCancelLeavePointer,
}) => Listener(
  onPointerDown: busy ? null : (_) => onPrepareLeaveRoute?.call(),
  onPointerUp: busy ? null : (_) => onCancelLeavePointer?.call(),
  onPointerCancel: busy ? null : (_) => onCancelLeavePointer?.call(),
  child: KIconAction(
    key: const Key('settings-return'),
    label: label,
    glyph: glyph,
    style: compact && glyph == Glyph.back
        ? KIconActionStyle.liquidToolbar
        : KIconActionStyle.standard,
    onPressed: busy ? null : onLeaveRoute,
  ),
);

class SettingsNavigationPane extends StatelessWidget {
  const SettingsNavigationPane({
    super.key,
    required this.compact,
    required this.selected,
    required this.busy,
    required this.canLeaveRoute,
    required this.projection,
    required this.diagnostics,
    this.updateState,
    required this.accessTarget,
    this.vaultCount = 0,
    this.storageCount = 0,
    required this.library,
    required this.writable,
    required this.navFocus,
    required this.onSelectCategory,
    required this.onLeaveRoute,
    this.onPrepareLeaveRoute,
    this.onCancelLeavePointer,
  });

  final bool compact;
  final SettingsCategory selected;
  final bool busy;
  final bool canLeaveRoute;
  final SettingsProjectionView projection;
  final DiagnosticStatusView diagnostics;
  final UpdateStateView? updateState;
  final VaultSummary? accessTarget;
  final int vaultCount;
  final int storageCount;
  final LibrarySettingsView? library;
  final bool writable;
  final Map<SettingsCategory, FocusNode> navFocus;
  final ValueChanged<SettingsCategory> onSelectCategory;
  final VoidCallback onLeaveRoute;
  final VoidCallback? onPrepareLeaveRoute;
  final VoidCallback? onCancelLeavePointer;

  String? _categoryTrailingValue(SettingsCategory category) =>
      switch (category) {
        SettingsCategory.vaults => vaultCount > 0 ? '$vaultCount' : null,
        SettingsCategory.storage => storageCount > 0 ? '$storageCount' : null,
        SettingsCategory.advanced => diagnostics.enabled ? '日志已开启' : null,
        SettingsCategory.about => () {
          final state = updateState;
          if (state?.available != null &&
              state?.phase != UpdatePhaseView.idle &&
              state?.phase != UpdatePhaseView.upToDate) {
            return '有更新';
          }
          return null;
        }(),
        _ => null,
      };

  @override
  Widget build(BuildContext context) {
    final ui = KUi.of(context);
    final c = ui.colors;
    final hasAutofill = supportsSystemAutofillSettings(
      Theme.of(context).platform,
    );
    final categories = Semantics(
      key: Key(
        compact ? 'settings-category-list' : 'settings-category-sidebar',
      ),
      container: true,
      explicitChildNodes: true,
      label: '设置分类',
      child: _buildCategories(ui, hasAutofill),
    );
    final list = _buildScrollArea(context, ui, categories);
    if (compact) {
      return ColoredBox(
        color: ui.liquid ? Colors.transparent : c.container,
        child: list,
      );
    }
    return KGlassSurface.sidebar(
      ui,
      child: DecoratedBox(
        decoration: BoxDecoration(
          border: BorderDirectional(end: BorderSide(color: c.outline)),
        ),
        child: list,
      ),
    );
  }

  Widget _buildCategories(KUi ui, bool hasAutofill) {
    return Column(
      spacing: KSpace.lg,
      children: [
        _categoryGroup(ui, compact, '偏好', [
          SettingsCategory.appearance,
          SettingsCategory.security,
          if (hasAutofill) SettingsCategory.autofill,
        ]),
        _categoryGroup(ui, compact, '数据', [
          SettingsCategory.vaults,
          SettingsCategory.storage,
        ]),
        if (library != null)
          _categoryGroup(
            ui,
            compact,
            '当前密码库',
            SettingsCategory.values.where((c) => c.section != null),
            readOnly: !writable,
          ),
        _categoryGroup(ui, compact, '系统', [
          SettingsCategory.advanced,
          SettingsCategory.about,
        ]),
      ],
    );
  }

  Widget _buildScrollArea(BuildContext context, KUi ui, Widget categories) {
    final chrome = KWindowChrome.directionalPaddingOf(context);
    final vertical = ui.touch ? KSpace.xl : KSpace.lg;
    final (horizontal, endInset) = switch ((compact, ui.touch)) {
      (true, _) => (KSpace.compactSettingsInset, chrome.end),
      (false, true) => (KSpace.md, 0.0),
      (false, false) => (KSpace.sm, KStroke.border),
    };
    final topBar = KWindowChrome.topBarSpacing(context, fallback: vertical);
    if (compact) {
      return KScrollUnderBar(
        headerPadding: EdgeInsetsDirectional.fromSTEB(
          horizontal + chrome.start,
          topBar,
          horizontal + endInset,
          KSpace.sm,
        ),
        header: KPageHeader(
          compact: true,
          title: '设置',
          leading: canLeaveRoute
              ? buildSettingsReturnButton(
                  label: '返回',
                  glyph: Glyph.back,
                  busy: busy,
                  compact: true,
                  onLeaveRoute: onLeaveRoute,
                  onPrepareLeaveRoute: onPrepareLeaveRoute,
                  onCancelLeavePointer: onCancelLeavePointer,
                )
              : null,
        ),
        body: ListView(
          key: const PageStorageKey('settings-category-scroll'),
          primary: false,
          padding: EdgeInsetsDirectional.fromSTEB(
            horizontal + chrome.start,
            ui.touch ? KSpace.md : KSpace.sm,
            horizontal + endInset,
            vertical + chrome.bottom,
          ),
          children: [categories],
        ),
      );
    }
    return LayoutBuilder(
      builder: (context, viewport) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (chrome.top > 0)
            SizedBox(
              height: chrome.top.clamp(0.0, viewport.maxHeight),
              child: const KWindowDragArea(),
            ),
          Expanded(
            child: ListView(
              key: const PageStorageKey('settings-category-scroll'),
              primary: false,
              padding: EdgeInsetsDirectional.fromSTEB(
                horizontal + chrome.start,
                topBar - chrome.top,
                horizontal + endInset,
                vertical + chrome.bottom,
              ),
              children: [categories],
            ),
          ),
        ],
      ),
    );
  }

  Widget _categoryGroup(
    KUi ui,
    bool compact,
    String title,
    Iterable<SettingsCategory> items, {
    bool readOnly = false,
  }) {
    final rows = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final (index, category) in items.indexed) ...[
          if (index != 0)
            compact
                ? Divider(
                    height: KStroke.border,
                    indent: KSpace.settingsCategoryDividerStart,
                    endIndent: KSpace.settingsCategoryDividerEnd,
                    color: ui.colors.outline,
                  )
                : const SizedBox(height: KSpace.xs),
          _categoryItem(ui, category, compact),
        ],
      ],
    );
    final pointerSidebar = !compact && !ui.touch;
    final style = ui.style(
      pointerSidebar
          ? KTypeTokens.settingsCategoryGroup
          : KTypeTokens.settingsSection,
      color: ui.colors.onSurfaceVariant,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: pointerSidebar ? KSpace.xs : KSpace.sm,
      children: [
        Padding(
          padding: EdgeInsets.symmetric(
            horizontal: pointerSidebar
                ? KSpace.rowGap
                : compact
                ? 0
                : KSpace.sm,
            vertical: pointerSidebar ? KSpace.settingsGroupPadV : 0,
          ),
          child: Semantics(
            header: true,
            child: Row(
              spacing: KSpace.xs,
              children: [
                Flexible(
                  child: Text(
                    title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: style,
                  ),
                ),
                if (readOnly)
                  DecoratedBox(
                    decoration: kCornerDecoration(
                      color: ui.colors.containerHigh,
                      borderRadius: BorderRadius.circular(KRadius.tag),
                    ),
                    child: Padding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: KControlShared.chipPadH,
                        vertical: KControlShared.chipPadV,
                      ),
                      child: Text('只读', style: style),
                    ),
                  ),
              ],
            ),
          ),
        ),
        compact
            ? SettingsRows(
                radius: KRadius.settingsCategoryGroup,
                children: [rows],
              )
            : rows,
      ],
    );
  }

  Widget _categoryItem(KUi ui, SettingsCategory category, bool compact) {
    final (fill, ink) = category.mark(ui.colors);
    return KNavigationItem(
      key: Key('settings-category-${category.name}'),
      label: category.title,
      trailingValue: compact ? _categoryTrailingValue(category) : null,
      drillIn: compact,
      glyph: category.glyph,
      iconFill: fill,
      iconInk: ink,
      selected: !compact && category == selected,
      focusNode: navFocus[category],
      onPressed: busy ? null : () => onSelectCategory(category),
    );
  }
}
