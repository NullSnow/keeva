import 'package:material_ui/material_ui.dart';

import '../src/rust/api/vault.dart' show AppLanguageView;
import 'generated/app_localizations.dart';

export 'generated/app_localizations.dart';

/// App-wide localization delegates matching `package:material_ui` and
/// `package:cupertino_ui`.
///
/// Do not pass `AppLocalizations.localizationsDelegates` directly to
/// `MaterialApp`: `flutter gen-l10n` wires `package:flutter_localizations`'s
/// legacy `MaterialLocalizations`, which does not satisfy `material_ui`
/// widgets under non-English locales (e.g. `zh`).
const List<LocalizationsDelegate<dynamic>> kAppLocalizationsDelegates =
    <LocalizationsDelegate<dynamic>>[
      AppLocalizations.delegate,
      ...GlobalMaterialLocalizations.delegates,
    ];

extension L10nContext on BuildContext {
  AppLocalizations get l10n => AppLocalizations.of(this)!;
}

/// Returns `null` for [AppLanguageView.system] so Flutter follows the OS locale.
Locale? resolveAppLocale(AppLanguageView language) => switch (language) {
  AppLanguageView.system => null,
  AppLanguageView.en => const Locale('en'),
  AppLanguageView.zhHans => const Locale('zh'),
};
