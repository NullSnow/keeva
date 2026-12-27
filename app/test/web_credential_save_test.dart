import 'dart:async';

import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:keeva/host/effect_host.dart';
import 'package:keeva/pages/web_credential_save.dart';
import 'package:keeva/platform/platform_channel.dart';
import 'package:keeva/src/rust/api/autofill.dart';
import 'package:keeva/src/rust/api/workspace_save.dart';
import 'package:keeva/theme/theme.dart';
import 'package:keeva/ui/ui.dart';
import 'package:material_ui/material_ui.dart';

import 'support/l10n_test_helper.dart';
import 'support/ui_push_fixture.dart';

class _NoopPlatform extends PlatformChannel {
  const _NoopPlatform();
}

const _defaultEntries = [
  WebCredentialEntryView(
    entryId: 'entry-alpha',
    groupId: 'group-work',
    title: 'Atlas 工作空间',
    username: 'lin@atlas.example',
    matchLevel: WebTotpMatchLevelView.host,
    sameUsername: false,
    requiresCrossSiteConfirm: false,
  ),
  WebCredentialEntryView(
    entryId: 'entry-beacon',
    groupId: 'group-work',
    title: 'Beacon 账号',
    username: 'demo@beacon.example',
    matchLevel: WebTotpMatchLevelView.host,
    sameUsername: true,
    requiresCrossSiteConfirm: false,
  ),
];

WebCredentialSaveView _saveView({
  String saveId = 'save-1',
  String requestId = 'request-1',
  String session = 'synthetic-session',
  String pageUrl = 'https://accounts.beacon.example/settings/password',
  String topOrigin = 'https://accounts.beacon.example',
  String? frameOrigin,
  bool crossSiteIframe = false,
  WebCredentialSaveModeView mode = WebCredentialSaveModeView.updatePassword,
  WebCredentialCapturedKindView capturedKind =
      WebCredentialCapturedKindView.changePassword,
  String prefillTitle = 'Beacon',
  String prefillUsername = 'demo@beacon.example',
  String prefillUrl = 'https://accounts.beacon.example/login',
  int passwordLength = 16,
  String? suggestedEntryId = 'entry-beacon',
  List<WebCredentialEntryView>? entries,
  WebCredentialSavePhaseView phase =
      const WebCredentialSavePhaseView.pendingConfirm(),
  bool? canSave,
}) => WebCredentialSaveView(
  saveId: saveId,
  requestId: requestId,
  session: session,
  pageUrl: pageUrl,
  topOrigin: topOrigin,
  frameOrigin:
      frameOrigin ??
      (crossSiteIframe
          ? 'https://auth.partner.example'
          : 'https://accounts.beacon.example'),
  crossSiteIframe: crossSiteIframe,
  mode: mode,
  capturedKind: capturedKind,
  prefillTitle: prefillTitle,
  prefillUsername: prefillUsername,
  prefillUrl: prefillUrl,
  passwordLength: passwordLength,
  suggestedEntryId: suggestedEntryId,
  entries: entries ?? _defaultEntries,
  phase: phase,
  canSave: canSave ?? phase is WebCredentialSavePhaseView_PendingConfirm,
);

class _SaveHarness {
  _SaveHarness(this.tester, {this.initialView})
    : hub = FakeUiPushHub(),
      currentView = initialView {
    host = EffectHost(
      const _NoopPlatform(),
      observeSystemEvents: false,
      attachUiFn: hub.attach,
      detachUiFn: hub.detach,
    );
    presenter = WebCredentialSavePresenter(
      host: host,
      contextGetter: () => context,
      canPresent: () => canPresent,
      readSave: () => currentView,
      canSave: (input) =>
          onCanSave?.call(input) ?? (currentView?.canSave ?? false),
      confirmSave: (input) async {
        confirmations.add(input);
        final res =
            await onConfirm?.call(input) ??
            const WebCredentialSaveOutcomeView.unchanged();
        hub.bump(autofill: true);
        return res;
      },
      cancelSave: (saveId) {
        cancels.add(saveId);
        onCancel?.call(saveId);
        hub.bump(autofill: true);
      },
      dismissSave: (saveId) {
        dismisses.add(saveId);
        onDismiss?.call(saveId);
        hub.bump(autofill: true);
      },
      retryReadback: (session, saveId) async {
        readbackRetries.add((session: session, saveId: saveId));
        final res =
            await onRetryReadback?.call(session, saveId) ??
            const WebCredentialSaveOutcomeView.unchanged();
        hub.bump(autofill: true);
        return res;
      },
    );
  }

  final WidgetTester tester;
  final WebCredentialSaveView? initialView;
  final FakeUiPushHub hub;
  late final EffectHost host;
  late final WebCredentialSavePresenter presenter;

  WebCredentialSaveView? currentView;
  BuildContext? context;
  bool canPresent = true;

  final confirmations = <WebCredentialSaveConfirmInput>[];
  final cancels = <String>[];
  final dismisses = <String>[];
  final readbackRetries = <({String session, String saveId})>[];

  bool Function(WebCredentialSaveConfirmInput input)? onCanSave;
  FutureOr<WebCredentialSaveOutcomeView> Function(
    WebCredentialSaveConfirmInput input,
  )?
  onConfirm;
  void Function(String saveId)? onCancel;
  void Function(String saveId)? onDismiss;
  FutureOr<WebCredentialSaveOutcomeView> Function(
    String session,
    String saveId,
  )?
  onRetryReadback;

  Future<void> mount({
    Size size = const Size(1280, 900),
    double textScale = 1.0,
    bool settle = true,
  }) async {
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = size;
    addTearDown(tester.view.reset);
    addTearDown(() async {
      try {
        await tester.pumpWidget(const SizedBox.shrink());
      } finally {
        presenter.dispose();
        host.dispose();
        hub.reset();
      }
      await tester.pump();
      expect(tester.takeException(), isNull);
    });
    await tester.pumpWidget(
      MaterialApp(
        localizationsDelegates: kTestLocalizationsDelegates,
        supportedLocales: kTestSupportedLocales,
        locale: kTestLocaleZh,
        theme: keevaTheme(brightness: Brightness.light),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(textScale)),
          child: child!,
        ),
        home: Scaffold(
          body: Builder(
            builder: (captured) {
              context = captured;
              return const Text('Synthetic workspace');
            },
          ),
        ),
      ),
    );
    presenter.refresh(currentView);
    if (settle) {
      await tester.pumpAndSettle();
    } else {
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 200));
    }
  }

  Future<void> pushView(
    WebCredentialSaveView? next, {
    bool settle = true,
  }) async {
    currentView = next;
    hub.bump(autofill: true);
    presenter.refresh(next);
    if (settle) {
      await tester.pumpAndSettle();
    } else {
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 200));
    }
  }
}

Finder _key(String value) => find.byKey(ValueKey(value));

Future<void> _tap(WidgetTester tester, String key) async {
  final target = _key(key);
  await tester.ensureVisible(target);
  await tester.tap(target);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets(
    'updatePassword defaults to suggested entry, displays redacted metadata, and submits update with toast',
    (tester) async {
      final harness = _SaveHarness(tester, initialView: _saveView());
      harness.onConfirm = (_) {
        harness.currentView = _saveView(
          phase: const WebCredentialSavePhaseView.completed(
            entryId: 'entry-beacon',
            groupId: 'group-work',
            updated: true,
          ),
        );
        return const WebCredentialSaveOutcomeView.saved(updated: true);
      };
      await harness.mount();

      expect(find.byType(WebCredentialSaveDialog), findsOneWidget);
      expect(find.text('更新密码'), findsOneWidget);
      expect(find.text('https://accounts.beacon.example'), findsOneWidget);
      expect(find.text('demo@beacon.example'), findsOneWidget);
      expect(find.text('••••••（16 位）'), findsOneWidget);
      expect(find.text('原密码将自动保留在条目历史记录中'), findsOneWidget);
      expect(
        tester
            .widget<KChoice>(
              _key('workspace-web-credential-target-entry-beacon'),
            )
            .selected,
        isTrue,
      );
      expect(find.text('确认更新'), findsOneWidget);

      await _tap(tester, 'workspace-web-credential-confirm');

      expect(harness.confirmations, const [
        WebCredentialSaveConfirmInput(
          saveId: 'save-1',
          target: WebCredentialSaveTargetInput.existing(
            entryId: 'entry-beacon',
          ),
          crossSiteConfirmed: false,
        ),
      ]);
      expect(find.text('已更新密码（旧密码已保留在历史记录中）'), findsOneWidget);
      expect(find.text('密码已更新'), findsNothing);
      expect(harness.dismisses, ['save-1']);
    },
  );

  testWidgets(
    'updatePassword falls back to first entry when suggestedEntryId is absent and allows switching target',
    (tester) async {
      final harness = _SaveHarness(
        tester,
        initialView: _saveView(suggestedEntryId: null),
      );
      await harness.mount();

      expect(
        tester
            .widget<KChoice>(
              _key('workspace-web-credential-target-entry-alpha'),
            )
            .selected,
        isTrue,
      );

      await _tap(tester, 'workspace-web-credential-target-entry-beacon');
      await _tap(tester, 'workspace-web-credential-confirm');

      expect(harness.confirmations, const [
        WebCredentialSaveConfirmInput(
          saveId: 'save-1',
          target: WebCredentialSaveTargetInput.existing(
            entryId: 'entry-beacon',
          ),
          crossSiteConfirmed: false,
        ),
      ]);
    },
  );

  testWidgets(
    'saveNew defaults to new login form with editable title, username, and url and shows save toast',
    (tester) async {
      final harness = _SaveHarness(
        tester,
        initialView: _saveView(
          mode: WebCredentialSaveModeView.saveNew,
          capturedKind: WebCredentialCapturedKindView.signup,
          entries: const [],
          suggestedEntryId: null,
        ),
      );
      harness.onConfirm = (_) {
        harness.currentView = _saveView(
          mode: WebCredentialSaveModeView.saveNew,
          entries: const [],
          suggestedEntryId: null,
          phase: const WebCredentialSavePhaseView.completed(
            entryId: 'entry-created',
            groupId: 'group-work',
            updated: false,
          ),
        );
        return const WebCredentialSaveOutcomeView.saved(updated: false);
      };
      await harness.mount();

      expect(find.text('保存新登录信息'), findsOneWidget);
      expect(_key('workspace-web-credential-mode-toggle'), findsNothing);
      expect(_key('workspace-web-credential-history-hint'), findsNothing);
      expect(find.text('确认保存'), findsOneWidget);

      await tester.enterText(
        find.descendant(
          of: _key('workspace-web-credential-title'),
          matching: find.byType(EditableText),
        ),
        'Beacon 生产账号',
      );
      await tester.enterText(
        find.descendant(
          of: _key('workspace-web-credential-username'),
          matching: find.byType(EditableText),
        ),
        'newuser@beacon.example',
      );
      await tester.enterText(
        find.descendant(
          of: _key('workspace-web-credential-url'),
          matching: find.byType(EditableText),
        ),
        'https://accounts.beacon.example/signin',
      );
      await tester.pumpAndSettle();

      await _tap(tester, 'workspace-web-credential-confirm');

      expect(harness.confirmations, const [
        WebCredentialSaveConfirmInput(
          saveId: 'save-1',
          target: WebCredentialSaveTargetInput.newLogin(
            title: 'Beacon 生产账号',
            username: 'newuser@beacon.example',
            url: 'https://accounts.beacon.example/signin',
          ),
          crossSiteConfirmed: false,
        ),
      ]);
      expect(find.text('已保存登录信息'), findsOneWidget);
      expect(find.text('登录信息已保存'), findsNothing);
      expect(harness.dismisses, ['save-1']);
    },
  );

  testWidgets(
    'segmented toggle switches between updating existing entry and creating new login',
    (tester) async {
      final harness = _SaveHarness(
        tester,
        initialView: _saveView(mode: WebCredentialSaveModeView.saveNew),
      );
      await harness.mount();

      expect(find.text('保存新登录信息'), findsOneWidget);
      expect(_key('workspace-web-credential-mode-toggle'), findsOneWidget);
      expect(_key('workspace-web-credential-title'), findsOneWidget);

      await _tap(tester, 'workspace-web-credential-mode-existing');
      expect(find.text('更新密码'), findsOneWidget);
      expect(find.text('原密码将自动保留在条目历史记录中'), findsOneWidget);
      expect(find.text('确认更新'), findsOneWidget);
      expect(_key('workspace-web-credential-title'), findsNothing);

      await _tap(tester, 'workspace-web-credential-mode-new');
      expect(find.text('保存新登录信息'), findsOneWidget);
      expect(find.text('确认保存'), findsOneWidget);
      expect(_key('workspace-web-credential-title'), findsOneWidget);
    },
  );

  testWidgets(
    'cross-site iframe and cross-site target gate primary button until confirmed',
    (tester) async {
      final harness = _SaveHarness(
        tester,
        initialView: _saveView(
          crossSiteIframe: true,
          entries: const [
            WebCredentialEntryView(
              entryId: 'entry-cross',
              groupId: 'group-work',
              title: 'Partner 账号',
              username: 'demo@partner.example',
              matchLevel: WebTotpMatchLevelView.site,
              sameUsername: true,
              requiresCrossSiteConfirm: true,
            ),
          ],
          suggestedEntryId: 'entry-cross',
        ),
      )..onCanSave = (input) => input.crossSiteConfirmed;
      await harness.mount();

      expect(
        _key('workspace-web-credential-cross-site-notice'),
        findsOneWidget,
      );
      expect(find.text('确认将此密码写入当前所选条目'), findsOneWidget);
      expect(
        tester
            .widget<KButton>(_key('workspace-web-credential-confirm'))
            .onPressed,
        isNull,
      );

      await _tap(tester, 'workspace-web-credential-cross-site-confirm');
      expect(
        tester
            .widget<KButton>(_key('workspace-web-credential-confirm'))
            .onPressed,
        isNotNull,
      );

      await _tap(tester, 'workspace-web-credential-confirm');
      expect(harness.confirmations, const [
        WebCredentialSaveConfirmInput(
          saveId: 'save-1',
          target: WebCredentialSaveTargetInput.existing(entryId: 'entry-cross'),
          crossSiteConfirmed: true,
        ),
      ]);
    },
  );

  testWidgets(
    'non-iframe entry requiring cross-site confirm gates save until checkbox checked',
    (tester) async {
      final harness = _SaveHarness(
        tester,
        initialView: _saveView(
          crossSiteIframe: false,
          entries: const [
            WebCredentialEntryView(
              entryId: 'entry-site',
              groupId: 'group-work',
              title: '子域名账号',
              username: 'demo@beacon.example',
              matchLevel: WebTotpMatchLevelView.site,
              sameUsername: true,
              requiresCrossSiteConfirm: true,
            ),
          ],
          suggestedEntryId: 'entry-site',
        ),
      )..onCanSave = (input) => input.crossSiteConfirmed;
      await harness.mount();

      expect(
        _key('workspace-web-credential-target-cross-site-notice'),
        findsOneWidget,
      );
      expect(
        tester
            .widget<KButton>(_key('workspace-web-credential-confirm'))
            .onPressed,
        isNull,
      );

      await _tap(tester, 'workspace-web-credential-cross-site-confirm');
      await _tap(tester, 'workspace-web-credential-confirm');
      expect(harness.confirmations.single.crossSiteConfirmed, isTrue);
    },
  );

  for (final useEscape in [false, true]) {
    testWidgets(
      'pending ${useEscape ? 'Escape' : 'cancel button'} calls cancelSave and closes',
      (tester) async {
        final harness = _SaveHarness(tester, initialView: _saveView());
        harness.onCancel = (_) => harness.currentView = null;
        await harness.mount();

        await tester.tapAt(const Offset(5, 5));
        await tester.pumpAndSettle();
        expect(find.byType(WebCredentialSaveDialog), findsOneWidget);

        if (useEscape) {
          await tester.sendKeyEvent(LogicalKeyboardKey.escape);
          await tester.pumpAndSettle();
        } else {
          await _tap(tester, 'workspace-web-credential-cancel');
        }

        expect(harness.cancels, ['save-1']);
        expect(harness.confirmations, isEmpty);
        expect(find.byType(WebCredentialSaveDialog), findsNothing);
      },
    );
  }

  testWidgets('saving phase disables cancel/save and ignores Escape', (
    tester,
  ) async {
    final harness = _SaveHarness(
      tester,
      initialView: _saveView(phase: const WebCredentialSavePhaseView.saving()),
    );
    await harness.mount(settle: false);

    expect(find.text('正在保存…'), findsOneWidget);
    expect(_key('workspace-web-credential-confirm'), findsNothing);
    expect(_key('workspace-web-credential-cancel'), findsNothing);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pump();
    expect(find.byType(WebCredentialSaveDialog), findsOneWidget);
    expect(harness.cancels, isEmpty);
    expect(harness.dismisses, isEmpty);
  });

  testWidgets(
    'readbackUncertain retries readback and closes on dismiss button',
    (tester) async {
      final harness = _SaveHarness(
        tester,
        initialView: _saveView(
          phase: const WebCredentialSavePhaseView.readbackUncertain(),
        ),
      );
      await harness.mount();

      expect(find.text('保存结果待确认'), findsOneWidget);
      expect(_key('workspace-web-credential-retry-readback'), findsOneWidget);
      expect(_key('workspace-web-credential-dismiss'), findsOneWidget);

      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(find.byType(WebCredentialSaveDialog), findsOneWidget);

      await _tap(tester, 'workspace-web-credential-retry-readback');
      expect(harness.readbackRetries, [
        (session: 'synthetic-session', saveId: 'save-1'),
      ]);
      expect(harness.confirmations, isEmpty);

      harness.onDismiss = (_) => harness.currentView = null;
      await _tap(tester, 'workspace-web-credential-dismiss');
      expect(harness.dismisses, ['save-1']);
      expect(find.byType(WebCredentialSaveDialog), findsNothing);
    },
  );

  testWidgets(
    'completed phase shows completion message and calls dismissSave',
    (tester) async {
      final harness = _SaveHarness(
        tester,
        initialView: _saveView(
          phase: const WebCredentialSavePhaseView.completed(
            entryId: 'entry-beacon',
            groupId: 'group-work',
            updated: true,
          ),
        ),
      );
      harness.onDismiss = (_) => harness.currentView = null;
      await harness.mount();

      expect(find.text('密码已更新'), findsOneWidget);
      expect(find.text('已更新密码（旧密码已保留在历史记录中）'), findsOneWidget);
      expect(_key('workspace-web-credential-confirm'), findsNothing);

      await _tap(tester, 'workspace-web-credential-dismiss');
      expect(harness.dismisses, ['save-1']);
      expect(find.byType(WebCredentialSaveDialog), findsNothing);
    },
  );

  testWidgets('failed phase displays Chinese error and calls dismissSave', (
    tester,
  ) async {
    final harness = _SaveHarness(
      tester,
      initialView: _saveView(
        phase: const WebCredentialSavePhaseView.failed(
          error: WebCredentialSaveErrorView.readOnly,
        ),
      ),
    );
    harness.onDismiss = (_) => harness.currentView = null;
    await harness.mount();

    expect(find.text('无法保存登录信息'), findsOneWidget);
    expect(find.text('密码库为只读，无法保存'), findsOneWidget);
    expect(_key('workspace-web-credential-confirm'), findsNothing);

    await _tap(tester, 'workspace-web-credential-dismiss');
    expect(harness.dismisses, ['save-1']);
    expect(find.byType(WebCredentialSaveDialog), findsNothing);
  });

  testWidgets('inline save error keeps dialog open and preserves input', (
    tester,
  ) async {
    final harness =
        _SaveHarness(
            tester,
            initialView: _saveView(
              mode: WebCredentialSaveModeView.saveNew,
              entries: const [],
              suggestedEntryId: null,
            ),
          )
          ..onConfirm = (_) => const WebCredentialSaveOutcomeView.failed(
            issue: DraftSaveIssueView.conflict,
          );
    await harness.mount();

    await tester.enterText(
      find.descendant(
        of: _key('workspace-web-credential-title'),
        matching: find.byType(EditableText),
      ),
      '冲突保留标题',
    );
    await tester.pumpAndSettle();

    await _tap(tester, 'workspace-web-credential-confirm');

    expect(_key('workspace-web-credential-inline-error'), findsOneWidget);
    expect(
      tester
          .widget<KNotice>(_key('workspace-web-credential-inline-error'))
          .tone,
      KNoticeTone.error,
    );
    expect(find.byType(WebCredentialSaveDialog), findsOneWidget);
    final field = tester.widget<EditableText>(
      find.descendant(
        of: _key('workspace-web-credential-title'),
        matching: find.byType(EditableText),
      ),
    );
    expect(field.controller.text, '冲突保留标题');
  });

  testWidgets(
    'presenter gates display on canPresent and closes dialog when projection is revoked',
    (tester) async {
      final harness = _SaveHarness(tester, initialView: _saveView())
        ..canPresent = false;
      await harness.mount();

      expect(find.byType(WebCredentialSaveDialog), findsNothing);

      harness.canPresent = true;
      harness.presenter.schedule();
      await tester.pumpAndSettle();
      expect(find.byType(WebCredentialSaveDialog), findsOneWidget);

      await harness.pushView(null);
      expect(find.byType(WebCredentialSaveDialog), findsNothing);
      expect(harness.cancels, isEmpty);
      expect(harness.dismisses, isEmpty);
    },
  );

  for (final (name, size, scale) in const [
    ('narrow', Size(390, 844), 1.0),
    ('1.3x text', Size(1280, 900), 1.3),
    ('narrow + 1.3x text', Size(390, 844), 1.3),
  ]) {
    testWidgets('layout fits without overflow on $name', (tester) async {
      final harness = _SaveHarness(
        tester,
        initialView: _saveView(crossSiteIframe: true),
      );
      await harness.mount(size: size, textScale: scale);

      expect(tester.takeException(), isNull);
      final rect = tester.getRect(_key('workspace-web-credential-save'));
      expect(rect.left, greaterThanOrEqualTo(0));
      expect(rect.top, greaterThanOrEqualTo(0));
      expect(rect.right, lessThanOrEqualTo(size.width));
      expect(rect.bottom, lessThanOrEqualTo(size.height));
    });
  }
}
