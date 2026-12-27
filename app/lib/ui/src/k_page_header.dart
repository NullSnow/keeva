import 'dart:math' as math;

import 'package:flutter/rendering.dart'
    show
        BoxHitTestResult,
        BoxParentData,
        ContainerBoxParentData,
        ContainerRenderObjectMixin,
        RenderBoxContainerDefaultsMixin;
import 'package:flutter/scheduler.dart' show SchedulerBinding, SchedulerPhase;
import 'package:material_ui/material_ui.dart';

import '../../theme/theme.dart';
import 'k_chrome.dart';
import 'k_context.dart';

class _KHeaderOpticalLeading extends InheritedWidget {
  const _KHeaderOpticalLeading({required super.child});

  @override
  bool updateShouldNotify(_KHeaderOpticalLeading oldWidget) => false;
}

/// 统一页头：紧凑宽度支持居中标题与等宽对称动作槽；桌面宽度左对齐标题。
class KPageHeader extends StatelessWidget {
  const KPageHeader({
    super.key,
    required this.title,
    this.titleKey,
    this.titleFocusNode,
    this.compact = false,
    this.leading,
    this.trailing,
  });

  static bool isOpticalLeading(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<_KHeaderOpticalLeading>() !=
      null;

  static Widget opticalLeading({required Widget child}) =>
      _KHeaderOpticalLeading(child: child);

  final String title;
  final Key? titleKey;
  final FocusNode? titleFocusNode;
  final bool compact;
  final Widget? leading;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) {
    final ui = KUi.of(context);
    final hasLeft = leading != null;
    final hasRight = trailing != null;
    final heading = Semantics(
      key: titleKey,
      header: true,
      child: Text(
        title,
        textAlign: compact ? TextAlign.center : TextAlign.start,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: ui.style(compact ? KTypeScale.touch.barTitle : ui.type.barTitle),
      ),
    );
    if (compact) {
      return ConstrainedBox(
        constraints: BoxConstraints(
          minWidth: double.infinity,
          minHeight: ui.actionExtent,
        ),
        child: _KCompactHeaderRow(
          minHeight: ui.actionExtent,
          gap: KSpace.sm,
          hasLeading: hasLeft,
          hasTrailing: hasRight,
          direction: Directionality.of(context),
          children: [
            if (leading != null) _KHeaderOpticalLeading(child: leading!),
            titleFocusNode != null
                ? Focus(focusNode: titleFocusNode, child: heading)
                : heading,
            ?trailing,
          ],
        ),
      );
    }
    return ConstrainedBox(
      constraints: BoxConstraints(minHeight: ui.actionExtent),
      child: Row(
        children: [
          if (leading != null) ...[leading!, const SizedBox(width: KSpace.sm)],
          Expanded(
            child: titleFocusNode != null
                ? Focus(focusNode: titleFocusNode, child: heading)
                : heading,
          ),
          if (trailing != null) ...[
            const SizedBox(width: KSpace.sm),
            trailing!,
          ],
        ],
      ),
    );
  }
}

class _KCompactHeaderParentData extends ContainerBoxParentData<RenderBox> {}

class _KCompactHeaderRow extends MultiChildRenderObjectWidget {
  const _KCompactHeaderRow({
    required this.minHeight,
    required this.gap,
    required this.hasLeading,
    required this.hasTrailing,
    required this.direction,
    required super.children,
  });

  final double minHeight;
  final double gap;
  final bool hasLeading;
  final bool hasTrailing;
  final TextDirection direction;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderKCompactHeader(
        minHeight: minHeight,
        gap: gap,
        hasLeading: hasLeading,
        hasTrailing: hasTrailing,
        direction: direction,
      );

  @override
  void updateRenderObject(
    BuildContext context,
    covariant _RenderKCompactHeader renderObject,
  ) {
    renderObject
      ..minHeight = minHeight
      ..gap = gap
      ..hasLeading = hasLeading
      ..hasTrailing = hasTrailing
      ..direction = direction;
  }
}

class _RenderKCompactHeader extends RenderBox
    with
        ContainerRenderObjectMixin<RenderBox, _KCompactHeaderParentData>,
        RenderBoxContainerDefaultsMixin<RenderBox, _KCompactHeaderParentData> {
  _RenderKCompactHeader({
    required double minHeight,
    required double gap,
    required bool hasLeading,
    required bool hasTrailing,
    required TextDirection direction,
  }) : this._(
         minHeight: minHeight,
         gap: gap,
         hasLeading: hasLeading,
         hasTrailing: hasTrailing,
         direction: direction,
       );

  _RenderKCompactHeader._({
    required this._minHeight,
    required this._gap,
    required this._hasLeading,
    required this._hasTrailing,
    required this._direction,
  });

  double _minHeight;
  set minHeight(double value) {
    if (_minHeight == value) return;
    _minHeight = value;
    markNeedsLayout();
  }

  double _gap;
  set gap(double value) {
    if (_gap == value) return;
    _gap = value;
    markNeedsLayout();
  }

  bool _hasLeading;
  set hasLeading(bool value) {
    if (_hasLeading == value) return;
    _hasLeading = value;
    markNeedsLayout();
  }

  bool _hasTrailing;
  set hasTrailing(bool value) {
    if (_hasTrailing == value) return;
    _hasTrailing = value;
    markNeedsLayout();
  }

  TextDirection _direction;
  set direction(TextDirection value) {
    if (_direction == value) return;
    _direction = value;
    markNeedsLayout();
  }

  @override
  void setupParentData(RenderBox child) {
    if (child.parentData is! _KCompactHeaderParentData) {
      child.parentData = _KCompactHeaderParentData();
    }
  }

  @override
  void performLayout() {
    final maxW = constraints.maxWidth.isFinite ? constraints.maxWidth : 0.0;
    final maxH = constraints.maxHeight;
    final childMaxH = maxH.isFinite ? maxH : double.infinity;

    var cursor = firstChild;
    final leadingBox = _hasLeading ? cursor : null;
    if (_hasLeading) cursor = childAfter(cursor!);
    final titleBox = cursor;
    final trailingBox = _hasTrailing && titleBox != null
        ? childAfter(titleBox)
        : null;

    Size leadingSize = Size.zero;
    if (leadingBox != null) {
      leadingBox.layout(
        BoxConstraints(maxWidth: maxW / 2, maxHeight: childMaxH),
        parentUsesSize: true,
      );
      leadingSize = leadingBox.size;
    }

    Size trailingSize = Size.zero;
    if (trailingBox != null) {
      trailingBox.layout(
        BoxConstraints(
          maxWidth: maxW * KLayout.settingsPaletteLineFraction,
          maxHeight: childMaxH,
        ),
        parentUsesSize: true,
      );
      trailingSize = trailingBox.size;
    }

    final startGap = leadingBox != null ? _gap : 0.0;
    final endGap = trailingBox != null ? _gap : 0.0;
    final availW = math.max(
      0.0,
      maxW - leadingSize.width - trailingSize.width - startGap - endGap,
    );

    Size titleSize = Size.zero;
    if (titleBox != null) {
      titleBox.layout(
        BoxConstraints(maxWidth: availW, maxHeight: childMaxH),
        parentUsesSize: true,
      );
      titleSize = titleBox.size;
    }

    final barH = [
      _minHeight,
      leadingSize.height,
      titleSize.height,
      trailingSize.height,
    ].reduce(math.max);
    size = constraints.constrain(Size(maxW, barH));
    final centerY = size.height / 2;

    final symSide = (leadingBox != null || trailingBox != null)
        ? math.max(leadingSize.width, trailingSize.width) + _gap
        : 0.0;
    final double titleStart;
    if (titleSize.width <= size.width - 2 * symSide) {
      titleStart = (size.width - titleSize.width) / 2;
    } else {
      final minStart = leadingSize.width + startGap;
      final maxStart =
          size.width - trailingSize.width - endGap - titleSize.width;
      titleStart = ((size.width - titleSize.width) / 2).clamp(
        minStart,
        maxStart < minStart ? minStart : maxStart,
      );
    }

    final isLtr = _direction == TextDirection.ltr;
    if (leadingBox != null) {
      (leadingBox.parentData! as BoxParentData).offset = Offset(
        isLtr ? 0 : size.width - leadingSize.width,
        centerY - leadingSize.height / 2,
      );
    }
    if (trailingBox != null) {
      (trailingBox.parentData! as BoxParentData).offset = Offset(
        isLtr ? size.width - trailingSize.width : 0,
        centerY - trailingSize.height / 2,
      );
    }
    if (titleBox != null) {
      (titleBox.parentData! as BoxParentData).offset = Offset(
        isLtr ? titleStart : size.width - titleStart - titleSize.width,
        centerY - titleSize.height / 2,
      );
    }
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    defaultPaint(context, offset);
  }

  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) =>
      defaultHitTestChildren(result, position: position);
}

/// 顶栏与垂直滚动区联动：未滚动时完全透明无边线，向上滚动后显现半透底板与细分隔线。
class KScrollUnderBar extends StatefulWidget {
  const KScrollUnderBar({
    super.key,
    required this.header,
    required this.body,
    this.headerPadding = EdgeInsets.zero,
  });

  final Widget header;
  final Widget body;
  final EdgeInsetsGeometry headerPadding;

  @override
  State<KScrollUnderBar> createState() => _KScrollUnderBarState();
}

class _KScrollUnderBarState extends State<KScrollUnderBar> {
  final GlobalKey _bodyKey = GlobalKey();
  double _progress = 0;
  double? _pendingProgress;

  void _updateScrolled(ScrollMetrics metrics) {
    if (metrics.axis != Axis.vertical) return;
    final next = (metrics.extentBefore / KSpace.sm).clamp(0.0, 1.0);
    if ((next - _progress).abs() < 0.001) {
      _pendingProgress = null;
      return;
    }
    if (!mounted) return;
    final phase = SchedulerBinding.instance.schedulerPhase;
    if (phase == SchedulerPhase.persistentCallbacks ||
        phase == SchedulerPhase.midFrameMicrotasks) {
      final wasPending = _pendingProgress != null;
      _pendingProgress = next;
      if (!wasPending) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          final target = _pendingProgress;
          _pendingProgress = null;
          if (mounted &&
              target != null &&
              (target - _progress).abs() >= 0.001) {
            setState(() => _progress = target);
          }
        });
      }
      return;
    }
    _pendingProgress = null;
    setState(() => _progress = next);
  }

  @override
  Widget build(BuildContext context) {
    final ui = KUi.of(context);
    final c = ui.colors;
    final headerBar = Stack(
      children: [
        const Positioned.fill(
          child: IgnorePointer(
            child: DecoratedBox(
              decoration: BoxDecoration(
                border: Border(
                  bottom: BorderSide(
                    color: Colors.transparent,
                    width: KStroke.border,
                  ),
                ),
              ),
            ),
          ),
        ),
        KWindowChrome.titlebarDragBand(context),
        Padding(
          padding: const EdgeInsets.only(bottom: KStroke.border),
          child: Padding(padding: widget.headerPadding, child: widget.header),
        ),
      ],
    );
    final bodyChild = KeyedSubtree(
      key: _bodyKey,
      child: NotificationListener<ScrollNotification>(
        onNotification: (notification) {
          _updateScrolled(notification.metrics);
          return false;
        },
        child: NotificationListener<ScrollMetricsNotification>(
          onNotification: (notification) {
            _updateScrolled(notification.metrics);
            return false;
          },
          child: widget.body,
        ),
      ),
    );
    final featherAlpha = 1.0 - _progress;
    final Widget slottedBody = _progress <= 0
        ? bodyChild
        : ShaderMask(
            blendMode: BlendMode.dstIn,
            shaderCallback: (rect) {
              final stop = rect.height <= 0
                  ? 0.0
                  : ((KSpace.xl + KSpace.xs) / rect.height).clamp(0.0, 0.5);
              return LinearGradient(
                begin: Alignment.topCenter,
                end: Alignment.bottomCenter,
                colors: [
                  c.surface.withValues(alpha: featherAlpha),
                  c.surface,
                  c.surface,
                ],
                stops: [0.0, stop, 1.0],
              ).createShader(rect);
            },
            child: bodyChild,
          );
    return ClipRect(
      child: CustomMultiChildLayout(
        delegate: _KScrollUnderBarLayout(),
        children: [
          LayoutId(id: _ScrollUnderBarSlot.header, child: headerBar),
          LayoutId(id: _ScrollUnderBarSlot.body, child: slottedBody),
        ],
      ),
    );
  }
}

enum _ScrollUnderBarSlot { header, body }

class _KScrollUnderBarLayout extends MultiChildLayoutDelegate {
  @override
  void performLayout(Size size) {
    final headerSize = layoutChild(
      _ScrollUnderBarSlot.header,
      BoxConstraints.tightFor(width: size.width),
    );
    final headerHeight = headerSize.height.clamp(0.0, size.height);
    layoutChild(
      _ScrollUnderBarSlot.body,
      BoxConstraints.tight(Size(size.width, size.height - headerHeight)),
    );
    positionChild(_ScrollUnderBarSlot.header, Offset.zero);
    positionChild(_ScrollUnderBarSlot.body, Offset(0, headerHeight));
  }

  @override
  bool shouldRelayout(_KScrollUnderBarLayout oldDelegate) => false;
}
