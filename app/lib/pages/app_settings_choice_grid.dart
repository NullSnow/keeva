import 'dart:math' as math;

import 'package:flutter/rendering.dart';
import 'package:material_ui/material_ui.dart';

/// Single-pass equal-height row layout for settings option grids without [IntrinsicHeight].
class EqualChoiceRow extends MultiChildRenderObjectWidget {
  const EqualChoiceRow({
    super.key,
    required this.columns,
    required this.spacing,
    required this.textDirection,
    required super.children,
  });

  final int columns;
  final double spacing;
  final TextDirection textDirection;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      RenderEqualChoiceRow(columns, spacing, textDirection);

  @override
  void updateRenderObject(
    BuildContext context,
    RenderEqualChoiceRow renderObject,
  ) => renderObject
    ..columns = columns
    ..spacing = spacing
    ..textDirection = textDirection;
}

class _EqualChoiceRowParentData extends ContainerBoxParentData<RenderBox> {}

class RenderEqualChoiceRow extends RenderBox
    with
        ContainerRenderObjectMixin<RenderBox, _EqualChoiceRowParentData>,
        RenderBoxContainerDefaultsMixin<RenderBox, _EqualChoiceRowParentData> {
  RenderEqualChoiceRow(this._columns, this._spacing, this._textDirection);

  int _columns;
  double _spacing;
  TextDirection _textDirection;

  set columns(int v) {
    if (_columns != v) {
      _columns = v;
      markNeedsLayout();
    }
  }

  set spacing(double v) {
    if (_spacing != v) {
      _spacing = v;
      markNeedsLayout();
    }
  }

  set textDirection(TextDirection v) {
    if (_textDirection != v) {
      _textDirection = v;
      markNeedsLayout();
    }
  }

  @override
  void setupParentData(RenderBox child) {
    if (child.parentData is! _EqualChoiceRowParentData) {
      child.parentData = _EqualChoiceRowParentData();
    }
  }

  int get _slotCount => math.max(1, math.max(_columns, childCount));

  double _itemWidthFor(double totalWidth) =>
      math.max(0.0, (totalWidth - _spacing * (_slotCount - 1)) / _slotCount);

  double _maxChild(double Function(RenderBox) measure) {
    var best = 0.0;
    for (var c = firstChild; c != null; c = childAfter(c)) {
      best = math.max(best, measure(c));
    }
    return best;
  }

  @override
  double computeMinIntrinsicWidth(double height) =>
      _maxChild((c) => c.getMinIntrinsicWidth(height)) * _slotCount +
      _spacing * (_slotCount - 1);

  @override
  double computeMaxIntrinsicWidth(double height) =>
      _maxChild((c) => c.getMaxIntrinsicWidth(height)) * _slotCount +
      _spacing * (_slotCount - 1);

  @override
  double computeMinIntrinsicHeight(double width) => _maxChild(
    (c) => c.getMinIntrinsicHeight(
      width.isFinite ? _itemWidthFor(width) : double.infinity,
    ),
  );

  @override
  double computeMaxIntrinsicHeight(double width) => _maxChild(
    (c) => c.getMaxIntrinsicHeight(
      width.isFinite ? _itemWidthFor(width) : double.infinity,
    ),
  );

  @override
  double? computeDistanceToActualBaseline(TextBaseline baseline) =>
      defaultComputeDistanceToFirstActualBaseline(baseline);

  @override
  void performLayout() {
    if (childCount == 0) {
      size = constraints.constrain(Size.zero);
      return;
    }
    final bounded = constraints.hasBoundedWidth;
    final totalWidth = bounded
        ? constraints.maxWidth
        : math.max(
            constraints.minWidth,
            computeMaxIntrinsicWidth(constraints.maxHeight),
          );
    final itemWidth = _itemWidthFor(totalWidth);
    final passOne = BoxConstraints(
      minWidth: itemWidth,
      maxWidth: itemWidth,
      minHeight: constraints.minHeight,
      maxHeight: constraints.maxHeight,
    );
    final maxHeight = _maxChild((c) {
      c.layout(passOne, parentUsesSize: true);
      return c.size.height;
    });
    final rowHeight = constraints.constrainHeight(maxHeight);
    final tight = BoxConstraints.tightFor(width: itemWidth, height: rowHeight);
    for (var c = firstChild; c != null; c = childAfter(c)) {
      if (c.size.height != rowHeight) c.layout(tight, parentUsesSize: true);
    }
    size = Size(constraints.constrainWidth(totalWidth), rowHeight);
    var x = _textDirection == TextDirection.ltr ? 0.0 : size.width;
    for (var c = firstChild; c != null; c = childAfter(c)) {
      final data = c.parentData! as _EqualChoiceRowParentData;
      if (_textDirection == TextDirection.ltr) {
        data.offset = Offset(x, 0);
        x += itemWidth + _spacing;
      } else {
        x -= itemWidth;
        data.offset = Offset(x, 0);
        x -= _spacing;
      }
    }
  }

  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) =>
      defaultHitTestChildren(result, position: position);

  @override
  void paint(PaintingContext context, Offset offset) =>
      defaultPaint(context, offset);
}
