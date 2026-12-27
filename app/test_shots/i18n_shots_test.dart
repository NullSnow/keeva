import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:keeva/src/rust/api/diagnostics.dart';
import 'package:keeva/src/rust/api/update.dart';
import 'package:keeva/src/rust/api/vault.dart';
import 'package:keeva/src/rust/frb_generated.dart';
import 'package:material_ui/material_ui.dart';

import '../test/support/credentials_fixture.dart';
import '../test/support/l10n_test_helper.dart';
import 'settings_harness.dart';
import 'workspace_shots_test.dart' show capture, destination, loadFonts;

class _I18nShotApi extends CredentialsFixture {
  @override
  Future<DiagnosticStatusView> crateApiDiagnosticsDiagnosticStatus() async =>
      const DiagnosticStatusView(
        enabled: false,
        hasLogs: false,
        clearing: false,
        exportInProgress: false,
        canExport: false,
        canClear: false,
      );
}

void main() {
  final api = _I18nShotApi();
  RustLib.initMock(api: api);

  setUpAll(() {
    if (destination.isEmpty) throw StateError('SHOTS_DIR must be set');
    Directory(destination).createSync(recursive: true);
  });

  setUp(() {
    api.resetCredentials();
    api.settingsLanguage = AppLanguageView.en;
    api.updateState = UpdateStateView(
      currentVersion: '1.1.2',
      currentBuild: BigInt.from(5),
      phase: UpdatePhaseView.upToDate,
      downloadedBytes: BigInt.zero,
      totalBytes: BigInt.zero,
      showBanner: false,
    );
  });

  testWidgets('English settings appearance and about (desktop + phone)', (
    tester,
  ) async {
    await tester.runAsync(loadFonts);
    final desktop = await mountSettingsShot(
      tester,
      api,
      size: settingsWindowSize,
      locale: kTestLocaleEn,
    );
    await capture(tester, desktop, 'desktop-appearance', prefix: 'i18n-en-');
    await selectSettingsCategory(tester, 'about');
    await capture(tester, desktop, 'desktop-about', prefix: 'i18n-en-');
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('English settings appearance and about (phone)', (tester) async {
    await tester.runAsync(loadFonts);
    final phone = await mountSettingsShot(
      tester,
      api,
      size: const Size(390, 844),
      mobile: true,
      locale: kTestLocaleEn,
    );
    await selectSettingsCategory(tester, 'appearance');
    await capture(tester, phone, 'phone-appearance', prefix: 'i18n-en-');
    await selectSettingsCategory(tester, 'about');
    await capture(tester, phone, 'phone-about', prefix: 'i18n-en-');
  }, variant: TargetPlatformVariant.only(TargetPlatform.android));

  testWidgets('Chinese settings appearance with language selector (desktop)', (
    tester,
  ) async {
    await tester.runAsync(loadFonts);
    api.settingsLanguage = AppLanguageView.system;
    final desktop = await mountSettingsShot(
      tester,
      api,
      size: settingsWindowSize,
      locale: kTestLocaleZh,
    );
    await capture(tester, desktop, 'desktop-appearance', prefix: 'i18n-zh-');
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));
}
