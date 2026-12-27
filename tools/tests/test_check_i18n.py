"""Unit tests for tools/check_i18n.py."""
from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

TOOLS = Path(__file__).resolve().parents[1]
if str(TOOLS) not in sys.path:
    sys.path.insert(0, str(TOOLS))

import check_i18n


def _write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding='utf-8')


class CheckI18nTest(unittest.TestCase):
    def test_real_repository_passes(self) -> None:
        self.assertEqual(check_i18n.check_all(check_i18n.ROOT), [])

    def test_dart_cjk_rejects_unallowlisted_literals_and_allows_autonym(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _write(
                root / 'app/lib/pages/sample.dart',
                "// 中文注释允许\nfinal ok = 'Hello';\nfinal bad = '你好';\n",
            )
            _write(
                root / 'app/lib/pages/app_settings_appearance.dart',
                "final label = '简体中文';\n",
            )
            _write(root / 'app/lib/l10n/generated/gen.dart', "final x = '忽略';\n")
            problems = check_i18n.check_dart_cjk(root)
            self.assertEqual(len(problems), 1)
            self.assertIn('sample.dart:3', problems[0])

    def test_arb_parity_placeholder_cjk_and_forbidden_terms(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _write(
                root / 'app/lib/l10n/app_en.arb',
                json.dumps({
                    '@@locale': 'en',
                    'greeting': 'Hello {name}',
                    'onlyEn': 'Only EN',
                    'badEn': '包含中文',
                    'settingsLanguageZhHans': '简体中文',
                    'termA': 'Interface material',
                    'termB': 'Tap to add',
                }),
            )
            _write(
                root / 'app/lib/l10n/app_zh.arb',
                json.dumps({
                    '@@locale': 'zh',
                    'greeting': '你好 {user}',
                    'onlyZh': '',
                    'badEn': '好的',
                    'settingsLanguageZhHans': '简体中文',
                    'termA': '窗口材质',
                    'termB': '点击右上角添加',
                }),
            )
            problems = check_i18n.check_flutter_arb(root)
            joined = '\n'.join(problems)
            self.assertIn('缺少键 onlyEn', joined)
            self.assertIn('缺少键 onlyZh', joined)
            self.assertIn('badEn 包含中文字符', joined)
            self.assertIn('greeting 占位符不一致', joined)
            self.assertIn('窗口材质', joined)
            self.assertIn('点击右上角', joined)

    def test_chrome_parity_and_runtime_cjk(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _write(
                root / 'extensions/chrome/_locales/en/messages.json',
                json.dumps({
                    'a': {'message': 'Hello $NAME$'},
                    'b': {'message': '中文'},
                }),
            )
            _write(
                root / 'extensions/chrome/_locales/zh_CN/messages.json',
                json.dumps({
                    'a': {'message': '你好 $1'},
                    'b': {'message': '中文'},
                    'c': {'message': '额外'},
                }),
            )
            _write(
                root / 'extensions/chrome/_locales/en/messages.json',
                json.dumps({
                    'a': {'message': 'Hello $NAME$'},
                    'b': {'message': '中文'},
                    'd': {'message': 'Only EN'},
                }),
            )
            _write(
                root / 'extensions/chrome/ui.js',
                "// 中文注释\nconst bad = '硬编码';\n",
            )
            problems = check_i18n.check_chrome_i18n(root)
            joined = '\n'.join(problems)
            self.assertIn('缺少键 d', joined)
            self.assertIn('缺少键 c', joined)
            self.assertIn('键 b 包含中文字符', joined)
            self.assertIn('键 a 占位符不一致', joined)
            self.assertIn('ui.js:2', joined)

    def test_android_and_macos_parity(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _write(
                root / 'app/android/app/src/main/res/values/strings.xml',
                '<resources><string name="a">A</string><string name="b">B</string></resources>',
            )
            _write(
                root / 'app/android/app/src/main/res/values-zh/strings.xml',
                '<resources><string name="a">甲</string></resources>',
            )
            _write(
                root / 'app/macos/Runner/en.lproj/Localizable.strings',
                '"k1" = "One";\n"k2" = "Two";\n',
            )
            _write(
                root / 'app/macos/Runner/zh-Hans.lproj/Localizable.strings',
                '"k1" = "一";\n"k3" = "三";\n',
            )
            self.assertEqual(len(check_i18n.check_android_strings(root)), 1)
            self.assertEqual(len(check_i18n.check_macos_strings(root)), 2)

    def test_android_and_macos_en_reject_cjk(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _write(
                root / 'app/android/app/src/main/res/values/strings.xml',
                '<resources><!-- 中文注释 --><string name="ok">OK</string><string name="bad">你好</string></resources>',
            )
            _write(
                root / 'app/android/app/src/main/res/values-zh/strings.xml',
                '<resources><string name="ok">好</string><string name="bad">你好</string></resources>',
            )
            _write(
                root / 'app/macos/Runner/en.lproj/Localizable.strings',
                '// 中文注释\n"ok" = "OK";\n"bad" = "设置";\n',
            )
            _write(
                root / 'app/macos/Runner/zh-Hans.lproj/Localizable.strings',
                '"ok" = "好";\n"bad" = "设置";\n',
            )
            android_problems = check_i18n.check_android_strings(root)
            self.assertEqual(len(android_problems), 1)
            self.assertIn('values/strings.xml: 键 bad 包含中文字符', android_problems[0])
            macos_problems = check_i18n.check_macos_strings(root)
            self.assertEqual(len(macos_problems), 1)
            self.assertIn('en.lproj/Localizable.strings: 键 bad 包含中文字符', macos_problems[0])

    def test_n_locale_discovery_and_unused_arb_keys(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _write(
                root / 'app/lib/l10n/app_en.arb',
                json.dumps({
                    '@@locale': 'en',
                    'hello': 'Hello {name}',
                    'unusedKey': 'Unused',
                    'settingsLanguageJa': '日本語',
                }),
            )
            _write(
                root / 'app/lib/l10n/app_zh.arb',
                json.dumps({
                    '@@locale': 'zh',
                    'hello': '你好 {name}',
                    'unusedKey': '未用',
                    'settingsLanguageJa': '日本語',
                }),
            )
            _write(
                root / 'app/lib/l10n/app_ja.arb',
                json.dumps({
                    '@@locale': 'ja',
                    'hello': 'こんにちは {user}',
                    'settingsLanguageJa': '日本語',
                }),
            )
            _write(
                root / 'app/lib/sample.dart',
                "String greet(dynamic l10n) => l10n.hello('A') + l10n.settingsLanguageJa;\n",
            )
            arb_problems = '\n'.join(check_i18n.check_flutter_arb(root))
            self.assertIn('app_ja.arb: 缺少键 unusedKey', arb_problems)
            self.assertIn('占位符不一致 (en=[\'name\'], ja=[\'user\'])', arb_problems)
            self.assertNotIn('settingsLanguageJa 包含中文字符', arb_problems)

            unused_problems = check_i18n.check_unused_flutter_arb_keys(root)
            self.assertEqual(len(unused_problems), 1)
            self.assertIn('未使用的键 unusedKey', unused_problems[0])

            _write(
                root / 'extensions/chrome/_locales/en/messages.json',
                json.dumps({'k': {'message': 'Hi $NAME$'}}),
            )
            _write(
                root / 'extensions/chrome/_locales/zh_CN/messages.json',
                json.dumps({'k': {'message': '你好 $NAME$'}}),
            )
            _write(
                root / 'extensions/chrome/_locales/ja/messages.json',
                json.dumps({}),
            )
            chrome_problems = '\n'.join(check_i18n.check_chrome_i18n(root))
            self.assertIn('_locales/ja/messages.json: 缺少键 k', chrome_problems)

            _write(
                root / 'app/android/app/src/main/res/values/strings.xml',
                '<resources><string name="k">Hi</string></resources>',
            )
            _write(
                root / 'app/android/app/src/main/res/values-zh/strings.xml',
                '<resources><string name="k">你好</string></resources>',
            )
            _write(
                root / 'app/android/app/src/main/res/values-ja/strings.xml',
                '<resources></resources>',
            )
            _write(
                root / 'app/android/app/src/main/res/values-night/strings.xml',
                '<resources></resources>',
            )
            android_problems = check_i18n.check_android_strings(root)
            self.assertEqual(len(android_problems), 1)
            self.assertIn('values-ja/strings.xml: 缺少键 k', android_problems[0])

            _write(
                root / 'app/macos/Runner/en.lproj/Localizable.strings',
                '"k" = "Hi";\n',
            )
            _write(
                root / 'app/macos/Runner/zh-Hans.lproj/Localizable.strings',
                '"k" = "你好";\n',
            )
            _write(
                root / 'app/macos/Runner/ja.lproj/Localizable.strings',
                '',
            )
            macos_problems = check_i18n.check_macos_strings(root)
            self.assertEqual(len(macos_problems), 1)
            self.assertIn('ja.lproj/Localizable.strings: 缺少键 k', macos_problems[0])


if __name__ == '__main__':
    unittest.main()
