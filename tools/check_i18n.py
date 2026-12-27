#!/usr/bin/env python3
"""Static internationalization checks across Flutter, Chrome extension, Android, and macOS.

Usage:
    python3 -B tools/check_i18n.py
"""
from __future__ import annotations

import json
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
HAN_RE = re.compile(r'[\u4e00-\u9fff]')
DART_COMMENT_AND_STRING_RE = re.compile(
    r"r'''[\s\S]*?'''|r\"\"\"[\s\S]*?\"\"\"|r'[^'\n]*'|r\"[^\"\n]*\"|"
    r"'''(?:\\.|(?!''').)*'''|\"\"\"(?:\\.|(?!\"\"\").)*\"\"\"|"
    r"'(?:\\.|[^'\\])*'|\"(?:\\.|[^\"\\])*\"|//[^\n]*|/\*.*?\*/",
    re.S,
)
JS_COMMENT_AND_STRING_RE = re.compile(
    r"`(?:\\.|[^`\\])*`|'(?:\\.|[^'\\])*'|\"(?:\\.|[^\"\\])*\"|//[^\n]*|/\*.*?\*/",
    re.S,
)
ICU_SIMPLE_PLACEHOLDER_RE = re.compile(r'\{([A-Za-z_][A-Za-z0-9_]*)\}')
ICU_COMPLEX_PLACEHOLDER_RE = re.compile(r'\{([A-Za-z_][A-Za-z0-9_]*)\s*,\s*(?:plural|select|selectordinal)\s*,')
CHROME_NAMED_PLACEHOLDER_RE = re.compile(r'\$([A-Za-z0-9_@]+)\$')
CHROME_POS_PLACEHOLDER_RE = re.compile(r'(?<!\$)\$([1-9][0-9]*)')
MACOS_STRINGS_LINE_RE = re.compile(r'^\s*"((?:\\.|[^"\\])*)"\s*=\s*"((?:\\.|[^"\\])*)"\s*;\s*$')

DART_CJK_ALLOWLIST = frozenset({
    ('app/lib/pages/app_settings_appearance.dart', '简体中文'),
})
ARB_EN_CJK_ALLOWLIST = frozenset({
    'settingsLanguageZhHans',
})
ARB_AUTONYM_KEY_RE = re.compile(
    r'^settingsLanguage(?!SectionTitle$|RowTitle$|System$)[A-Z]'
)
ANDROID_NON_LOCALE_QUALIFIERS = re.compile(
    r'^(?:night|notnight|land|port|v\d+|sw\d+dp|w\d+dp|h\d+dp|ldrtl|ldltr|'
    r'small|normal|large|xlarge|long|notlong|round|notround|ldpi|mdpi|hdpi|'
    r'xhdpi|xxhdpi|xxxhdpi|nodpi|anydpi|tvdpi|car|desk|television|appliance|'
    r'watch|vrheadset)$'
)
DART_IDENT_RE = re.compile(r'\b([a-z][A-Za-z0-9_]*)\b')
ARB_ZH_FORBIDDEN_TERMS = (
    ('窗口材质', '手机可达外观页不得使用桌面术语「窗口材质」，改为平台自适应文案「界面材质」'),
    ('点击右上角', '编辑页不得使用桌面术语「点击右上角」，改为双端通用文案'),
)


def _strip_quotes(literal: str) -> str:
    if literal.startswith(("r'''", 'r"""')):
        return literal[4:-3]
    if literal.startswith(("'''", '"""')):
        return literal[3:-3]
    if literal.startswith(("r'", 'r"')):
        return literal[2:-1]
    if literal.startswith(("'", '"', '`')):
        return literal[1:-1]
    return literal


def _extract_arb_placeholders(message: str) -> set[str]:
    names = set(ICU_SIMPLE_PLACEHOLDER_RE.findall(message))
    names.update(ICU_COMPLEX_PLACEHOLDER_RE.findall(message))
    return names


def _extract_chrome_placeholders(entry: dict[str, object]) -> set[str]:
    msg = entry.get('message', '')
    if not isinstance(msg, str):
        return set()
    names = {m.lower() for m in CHROME_NAMED_PLACEHOLDER_RE.findall(msg)}
    names.update(f'${m}' for m in CHROME_POS_PLACEHOLDER_RE.findall(msg))
    return names


def check_dart_cjk(root: Path = ROOT) -> list[str]:
    lib_dir = root / 'app' / 'lib'
    if not lib_dir.is_dir():
        return []
    problems: list[str] = []
    for path in sorted(lib_dir.rglob('*.dart')):
        rel = path.relative_to(root).as_posix()
        if rel.startswith(('app/lib/l10n/', 'app/lib/src/rust/')) or rel.endswith('.g.dart'):
            continue
        raw = path.read_text(encoding='utf-8')
        for match in DART_COMMENT_AND_STRING_RE.finditer(raw):
            token = match.group(0)
            if token.startswith(('//', '/*')):
                continue
            if not HAN_RE.search(token):
                continue
            content = _strip_quotes(token)
            if (rel, content) in DART_CJK_ALLOWLIST:
                continue
            line = raw.count('\n', 0, match.start()) + 1
            problems.append(f'{rel}:{line}: 硬编码中文字符串字面量，请迁移到 app/lib/l10n/*.arb')
    return problems


def _is_arb_en_cjk_allowed(key: str) -> bool:
    return key in ARB_EN_CJK_ALLOWLIST or bool(ARB_AUTONYM_KEY_RE.match(key))


def check_flutter_arb(root: Path = ROOT) -> list[str]:
    l10n_dir = root / 'app' / 'lib' / 'l10n'
    en_path = l10n_dir / 'app_en.arb'
    if not en_path.is_file():
        return ['app/lib/l10n/: 缺少模板文件 app_en.arb']
    other_arbs = sorted(p for p in l10n_dir.glob('app_*.arb') if p.name != 'app_en.arb')
    if not other_arbs:
        return ['app/lib/l10n/: 未找到任何非模板语言的 app_*.arb']
    en_data = json.loads(en_path.read_text(encoding='utf-8'))
    en_keys = {k for k in en_data if not k.startswith('@')}
    problems: list[str] = []

    for key in sorted(en_keys):
        en_val = en_data[key]
        if not isinstance(en_val, str) or not en_val.strip():
            problems.append(f'app/lib/l10n/app_en.arb: 键 {key} 为空或非字符串')
        elif not _is_arb_en_cjk_allowed(key) and HAN_RE.search(en_val):
            problems.append(f'app/lib/l10n/app_en.arb: 键 {key} 包含中文字符')

    for arb_path in other_arbs:
        rel = arb_path.relative_to(root).as_posix()
        locale = arb_path.stem.removeprefix('app_')
        loc_data = json.loads(arb_path.read_text(encoding='utf-8'))
        loc_keys = {k for k in loc_data if not k.startswith('@')}
        for key in sorted(en_keys - loc_keys):
            problems.append(f'{rel}: 缺少键 {key}')
        for key in sorted(loc_keys - en_keys):
            problems.append(f'app/lib/l10n/app_en.arb: 缺少键 {key}')
        for key in sorted(en_keys & loc_keys):
            en_val = en_data[key]
            loc_val = loc_data[key]
            if not isinstance(en_val, str) or not en_val.strip():
                continue
            if not isinstance(loc_val, str) or not loc_val.strip():
                problems.append(f'{rel}: 键 {key} 为空或非字符串')
                continue
            en_ph = _extract_arb_placeholders(en_val)
            loc_ph = _extract_arb_placeholders(loc_val)
            if en_ph != loc_ph:
                problems.append(
                    f'app/lib/l10n/: 键 {key} 占位符不一致 (en={sorted(en_ph)}, {locale}={sorted(loc_ph)})'
                )
            if locale.startswith('zh'):
                for term, msg in ARB_ZH_FORBIDDEN_TERMS:
                    if term in loc_val:
                        problems.append(f'{rel}: 键 {key} {msg}')
    return problems


def check_unused_flutter_arb_keys(root: Path = ROOT) -> list[str]:
    en_path = root / 'app' / 'lib' / 'l10n' / 'app_en.arb'
    lib_dir = root / 'app' / 'lib'
    if not en_path.is_file() or not lib_dir.is_dir():
        return []
    dart_files = [
        p for p in sorted(lib_dir.rglob('*.dart'))
        if not p.relative_to(root).as_posix().startswith(('app/lib/l10n/generated/', 'app/lib/src/rust/'))
    ]
    if not dart_files:
        return []
    en_data = json.loads(en_path.read_text(encoding='utf-8'))
    en_keys = {k for k in en_data if not k.startswith('@')}
    used: set[str] = set()
    for path in dart_files:
        used.update(DART_IDENT_RE.findall(path.read_text(encoding='utf-8')))
    return [
        f'app/lib/l10n/app_en.arb: 未使用的键 {key}（app/lib 中无引用）'
        for key in sorted(en_keys - used)
    ]


def check_chrome_i18n(root: Path = ROOT) -> list[str]:
    ext_dir = root / 'extensions' / 'chrome'
    locales_dir = ext_dir / '_locales'
    en_path = locales_dir / 'en' / 'messages.json'
    if not en_path.is_file():
        return ['extensions/chrome/_locales/: 缺少模板文件 en/messages.json']
    other_locale_dirs = sorted(
        p for p in locales_dir.iterdir()
        if p.is_dir() and p.name != 'en'
    )
    if not other_locale_dirs:
        return ['extensions/chrome/_locales/: 未找到任何非模板语言目录']
    en_data = json.loads(en_path.read_text(encoding='utf-8'))
    en_keys = set(en_data)
    problems: list[str] = []

    for key in sorted(en_keys):
        en_entry = en_data[key]
        en_msg = en_entry.get('message') if isinstance(en_entry, dict) else None
        if not isinstance(en_msg, str) or not en_msg.strip():
            problems.append(f'extensions/chrome/_locales/en/messages.json: 键 {key} 为空')
        elif HAN_RE.search(en_msg):
            problems.append(f'extensions/chrome/_locales/en/messages.json: 键 {key} 包含中文字符')

    for loc_dir in other_locale_dirs:
        locale = loc_dir.name
        loc_path = loc_dir / 'messages.json'
        rel = loc_path.relative_to(root).as_posix()
        if not loc_path.is_file():
            problems.append(f'{rel}: 缺少 messages.json')
            continue
        loc_data = json.loads(loc_path.read_text(encoding='utf-8'))
        loc_keys = set(loc_data)
        for key in sorted(en_keys - loc_keys):
            problems.append(f'{rel}: 缺少键 {key}')
        for key in sorted(loc_keys - en_keys):
            problems.append(f'extensions/chrome/_locales/en/messages.json: 缺少键 {key}')
        for key in sorted(en_keys & loc_keys):
            en_entry = en_data[key]
            loc_entry = loc_data[key]
            en_msg = en_entry.get('message') if isinstance(en_entry, dict) else None
            loc_msg = loc_entry.get('message') if isinstance(loc_entry, dict) else None
            if not isinstance(en_msg, str) or not en_msg.strip():
                continue
            if not isinstance(loc_msg, str) or not loc_msg.strip():
                problems.append(f'{rel}: 键 {key} 为空')
                continue
            en_ph = _extract_chrome_placeholders(en_entry)
            loc_ph = _extract_chrome_placeholders(loc_entry)
            if en_ph != loc_ph:
                problems.append(
                    f'extensions/chrome/_locales/: 键 {key} 占位符不一致 (en={sorted(en_ph)}, {locale}={sorted(loc_ph)})'
                )

    for path in sorted(ext_dir.rglob('*')):
        if not path.is_file():
            continue
        rel = path.relative_to(root).as_posix()
        parts = path.relative_to(ext_dir).parts
        if parts[0] in {'test', '_locales'}:
            continue
        if path.suffix in {'.js', '.mjs'}:
            raw = path.read_text(encoding='utf-8')
            for match in JS_COMMENT_AND_STRING_RE.finditer(raw):
                token = match.group(0)
                if token.startswith(('//', '/*')):
                    continue
                if HAN_RE.search(token):
                    line = raw.count('\n', 0, match.start()) + 1
                    problems.append(f'{rel}:{line}: Chrome 扩展运行代码不得硬编码中文，请迁移到 _locales/')
        elif path.suffix in {'.html', '.json'}:
            raw = path.read_text(encoding='utf-8')
            for idx, line_text in enumerate(raw.splitlines(), 1):
                if HAN_RE.search(line_text):
                    problems.append(f'{rel}:{idx}: Chrome 扩展文件不得硬编码中文，请迁移到 _locales/')
    return problems


def _read_android_strings(xml_path: Path) -> dict[str, str]:
    tree = ET.parse(xml_path)
    return {
        elem.attrib['name']: ''.join(elem.itertext())
        for elem in tree.getroot().findall('string')
        if 'name' in elem.attrib
    }


def _is_android_locale_dir(dirname: str) -> bool:
    if not dirname.startswith('values-'):
        return False
    qualifier = dirname.removeprefix('values-')
    if not qualifier:
        return False
    first = qualifier.split('-', 1)[0]
    return not ANDROID_NON_LOCALE_QUALIFIERS.match(first)


def check_android_strings(root: Path = ROOT) -> list[str]:
    res_dir = root / 'app' / 'android' / 'app' / 'src' / 'main' / 'res'
    en_path = res_dir / 'values' / 'strings.xml'
    if not en_path.is_file():
        return ['app/android/app/src/main/res/: 缺少模板文件 values/strings.xml']
    other_paths = sorted(
        p / 'strings.xml'
        for p in res_dir.iterdir()
        if p.is_dir() and _is_android_locale_dir(p.name) and (p / 'strings.xml').is_file()
    )
    if not other_paths:
        return ['app/android/app/src/main/res/: 未找到任何多语言 values-*/strings.xml']
    en_entries = _read_android_strings(en_path)
    en_keys = set(en_entries)
    problems: list[str] = []
    for key in sorted(en_keys):
        if HAN_RE.search(en_entries[key]):
            problems.append(f'app/android/app/src/main/res/values/strings.xml: 键 {key} 包含中文字符')
    for loc_path in other_paths:
        rel = loc_path.relative_to(root).as_posix()
        loc_entries = _read_android_strings(loc_path)
        loc_keys = set(loc_entries)
        for key in sorted(en_keys - loc_keys):
            problems.append(f'{rel}: 缺少键 {key}')
        for key in sorted(loc_keys - en_keys):
            problems.append(f'app/android/app/src/main/res/values/strings.xml: 缺少键 {key}')
    return problems


def _read_macos_strings(path: Path) -> dict[str, str]:
    entries: dict[str, str] = {}
    for line in path.read_text(encoding='utf-8').splitlines():
        stripped = line.strip()
        if not stripped or stripped.startswith('//') or stripped.startswith('/*'):
            continue
        match = MACOS_STRINGS_LINE_RE.match(line)
        if match:
            entries[match.group(1)] = match.group(2)
    return entries


def check_macos_strings(root: Path = ROOT) -> list[str]:
    runner_dir = root / 'app' / 'macos' / 'Runner'
    en_path = runner_dir / 'en.lproj' / 'Localizable.strings'
    if not en_path.is_file():
        return ['app/macos/Runner/: 缺少模板文件 en.lproj/Localizable.strings']
    other_paths = sorted(
        p / 'Localizable.strings'
        for p in runner_dir.glob('*.lproj')
        if p.name != 'en.lproj' and (p / 'Localizable.strings').is_file()
    )
    if not other_paths:
        return ['app/macos/Runner/: 未找到任何非模板语言的 *.lproj/Localizable.strings']
    en_entries = _read_macos_strings(en_path)
    en_keys = set(en_entries)
    problems: list[str] = []
    for key in sorted(en_keys):
        if HAN_RE.search(en_entries[key]):
            problems.append(f'app/macos/Runner/en.lproj/Localizable.strings: 键 {key} 包含中文字符')
    for loc_path in other_paths:
        rel = loc_path.relative_to(root).as_posix()
        loc_entries = _read_macos_strings(loc_path)
        loc_keys = set(loc_entries)
        for key in sorted(en_keys - loc_keys):
            problems.append(f'{rel}: 缺少键 {key}')
        for key in sorted(loc_keys - en_keys):
            problems.append(f'app/macos/Runner/en.lproj/Localizable.strings: 缺少键 {key}')
    return problems


def check_all(root: Path = ROOT) -> list[str]:
    return [
        *check_dart_cjk(root),
        *check_flutter_arb(root),
        *check_unused_flutter_arb_keys(root),
        *check_chrome_i18n(root),
        *check_android_strings(root),
        *check_macos_strings(root),
    ]


def main() -> None:
    problems = check_all(ROOT)
    for problem in problems:
        print(problem)
    if problems:
        sys.exit(f'{len(problems)} 处国际化检查失败')
    print('i18n check ok')


if __name__ == '__main__':
    main()
