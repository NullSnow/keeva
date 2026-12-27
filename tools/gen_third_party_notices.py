#!/usr/bin/env python3
"""Generate app/lib/pages/about_third_party_notices.g.dart.

Sources:
1. docs/THIRD_PARTY_NOTICES.md (bundled assets & vendored code, excluding fonts
   which remain conditionally registered by registerFontLicenses() so macOS
   omits pruned fonts).
2. `cargo metadata` runtime dependency graph (normal deps only) for
   keeva_facade, keeva_native_host, and keeva_installer.
3. Exact dev-only Dart package list computed from app/pubspec.yaml +
   `dart pub deps --json`, plus known Flutter engine test/build tool entries
   in NOTICES.Z.
"""
from __future__ import annotations

import argparse
from collections import deque
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
NOTICES_MD = ROOT / 'docs/THIRD_PARTY_NOTICES.md'
PUBSPEC_YAML = ROOT / 'app/pubspec.yaml'
OUT_DART = ROOT / 'app/lib/pages/about_third_party_notices.g.dart'

# Conditionally registered by registerFontLicenses() so macOS skips pruned fonts.
EXCLUDED_MD_SECTIONS = frozenset({'MiSans fonts', 'Geist Mono'})

RUNTIME_RUST_ROOTS = ('keeva_facade', 'keeva_native_host', 'keeva_installer')

# Build/test-only entries emitted by Flutter engine's NOTICES.Z.
ENGINE_DEV_TEST_PACKAGES = frozenset({
    'gtest-parallel',
    'node_preamble',
    'test_shaders',
    'web_test_fonts',
    'wycheproof_testvectors',
    'yapf',
    'yapf_diff',
})

LINK_RE = re.compile(r'\[([^\]]+)\]\(([^)]+)\)')
LICENSE_LINE_RE = re.compile(r'^- License:\s*(.+)$', re.M)
SOURCE_LINE_RE = re.compile(r'^- Source:\s*\[[^\]]+\]\((https?://[^)]+)\)', re.M)


def _strip_md_links(text: str) -> str:
    def _replace(match: re.Match[str]) -> str:
        label, target = match.group(1), match.group(2)
        if target.startswith(('http://', 'https://')):
            return f'{label} ({target})'
        return label

    return LINK_RE.sub(_replace, text)


def _extract_short_license(raw_line: str) -> str:
    text = raw_line.strip().rstrip('.')
    link = LINK_RE.search(text)
    if link:
        return link.group(1).strip()
    if ',' in text:
        return text.split(',', 1)[0].strip()
    return text


def parse_bundled_notices(md_text: str) -> list[dict[str, str]]:
    """Parse docs/THIRD_PARTY_NOTICES.md ## sections excluding font families."""
    notices: list[dict[str, str]] = []
    parts = re.split(r'^##\s+', md_text, flags=re.M)
    for section in parts[1:]:
        lines = section.splitlines()
        title = lines[0].strip()
        if title in EXCLUDED_MD_SECTIONS:
            continue
        body = '\n'.join(lines[1:]).strip()
        lic_match = LICENSE_LINE_RE.search(body)
        if not lic_match:
            raise ValueError(f'Missing "- License:" line in section {title!r}')
        short_license = _extract_short_license(lic_match.group(1))
        src_match = SOURCE_LINE_RE.search(body)
        source_url = src_match.group(1) if src_match else ''
        clean_lines = []
        for line in body.splitlines():
            stripped = _strip_md_links(line).strip()
            if stripped.startswith('- '):
                stripped = stripped[2:].strip()
            if stripped:
                clean_lines.append(stripped)
        details = '\n'.join(clean_lines)
        notices.append({
            'name': title,
            'license': short_license,
            'details': details,
            'source_url': source_url,
        })
    return notices


def _detect_license_from_file(manifest_path: str, license_file: str | None) -> str | None:
    if not license_file:
        return None
    lic_path = Path(manifest_path).parent / license_file
    if not lic_path.is_file():
        return None
    head = lic_path.read_text(encoding='utf-8', errors='replace')[:1024]
    if 'Apache License' in head and 'Version 2.0' in head:
        return 'Apache-2.0'
    if 'MIT License' in head or 'Permission is hereby granted, free of charge' in head:
        return 'MIT'
    if 'Mozilla Public License' in head and '2.0' in head:
        return 'MPL-2.0'
    if 'BSD' in head:
        return 'BSD'
    if 'ISC License' in head:
        return 'ISC'
    return None


def collect_rust_runtime_notices(repo_root: Path) -> list[dict[str, str]]:
    """Collect third-party normal runtime dependencies of Rust app targets."""
    try:
        raw = subprocess.check_output(
            ['cargo', 'metadata', '--format-version', '1', '--locked', '--offline'],
            cwd=repo_root,
            stderr=subprocess.PIPE,
            text=True,
        )
    except subprocess.CalledProcessError:
        raw = subprocess.check_output(
            ['cargo', 'metadata', '--format-version', '1', '--locked'],
            cwd=repo_root,
            text=True,
        )
    meta = json.loads(raw)
    pkgs = {p['id']: p for p in meta['packages']}
    nodes = {n['id']: n for n in meta['resolve']['nodes']}
    ws_members = set(meta['workspace_members'])
    root_ids = [
        p['id'] for p in meta['packages']
        if p['id'] in ws_members and p['name'] in RUNTIME_RUST_ROOTS
    ]
    if len(root_ids) != len(RUNTIME_RUST_ROOTS):
        found = sorted(pkgs[i]['name'] for i in root_ids)
        raise ValueError(f'Missing workspace roots: expected {RUNTIME_RUST_ROOTS}, found {found}')

    visited: set[str] = set()
    queue: deque[str] = deque(root_ids)
    while queue:
        cur = queue.popleft()
        if cur in visited:
            continue
        visited.add(cur)
        for dep in nodes[cur].get('deps', []):
            # Keep only normal runtime dependencies (kind is None).
            if any(dk.get('kind') is None for dk in dep.get('dep_kinds', [])):
                queue.append(dep['pkg'])

    dedup: dict[tuple[str, str], dict[str, str]] = {}
    for pid in visited:
        if pid in ws_members:
            continue
        pkg = pkgs[pid]
        name = pkg['name']
        version = pkg['version']
        license_expr = (pkg.get('license') or '').strip()
        if not license_expr:
            detected = _detect_license_from_file(pkg['manifest_path'], pkg.get('license_file'))
            if not detected:
                raise ValueError(f'Runtime Rust crate {name} {version} has no recognizable license')
            license_expr = detected
        # Normalize legacy slash expressions to SPDX OR.
        license_expr = re.sub(r'\s*/\s*', ' OR ', license_expr)
        source_url = (pkg.get('repository') or pkg.get('homepage') or '').strip()
        dedup[(name, version)] = {
            'name': name,
            'version': version,
            'license': license_expr,
            'source_url': source_url,
        }

    return [
        dedup[key]
        for key in sorted(dedup.keys(), key=lambda kv: (kv[0].lower(), kv[1]))
    ]


def _parse_direct_runtime_dart_deps(pubspec_text: str) -> list[str]:
    in_deps = False
    deps: list[str] = []
    for raw_line in pubspec_text.splitlines():
        if not raw_line.strip() or raw_line.lstrip().startswith('#'):
            continue
        if not raw_line[0].isspace():
            in_deps = raw_line.startswith('dependencies:')
            continue
        if in_deps and raw_line.startswith('  ') and not raw_line.startswith('   '):
            match = re.match(r'^  ([a-zA-Z0-9_]+)\s*:', raw_line)
            if match:
                deps.append(match.group(1))
    if not deps:
        raise ValueError('No direct runtime dependencies parsed from app/pubspec.yaml')
    return deps


def _find_dart(explicit: str | None) -> str | None:
    if explicit:
        return explicit if Path(explicit).is_file() else shutil.which(explicit)
    found = shutil.which('dart')
    if found:
        return found
    flutter_ver_file = ROOT / '.flutter-version'
    if flutter_ver_file.is_file():
        ver = flutter_ver_file.read_text(encoding='utf-8').strip()
        candidate = Path.home() / f'.fenv/versions/{ver}/bin/dart'
        if candidate.is_file():
            return str(candidate)
    return None


def _find_flutter(dart_bin: str | None) -> str | None:
    if dart_bin:
        dart_path = Path(dart_bin)
        for name in ('flutter', 'flutter.bat'):
            candidate = dart_path.with_name(name)
            if candidate.is_file():
                return str(candidate)
    found = shutil.which('flutter')
    if found:
        return found
    flutter_ver_file = ROOT / '.flutter-version'
    if flutter_ver_file.is_file():
        ver = flutter_ver_file.read_text(encoding='utf-8').strip()
        candidate = Path.home() / f'.fenv/versions/{ver}/bin/flutter'
        if candidate.is_file():
            return str(candidate)
    return None


def collect_excluded_dev_dart_packages(
    repo_root: Path,
    *,
    dart_bin: str | None,
) -> list[str]:
    """Compute exact dev-only Dart packages + Flutter engine test tools."""
    app_dir = repo_root / 'app'
    pubspec_text = (app_dir / 'pubspec.yaml').read_text(encoding='utf-8')
    direct_runtime = _parse_direct_runtime_dart_deps(pubspec_text)
    if not (app_dir / '.dart_tool' / 'package_config.json').is_file():
        flutter_bin = _find_flutter(dart_bin)
        if flutter_bin:
            subprocess.run(
                [flutter_bin, 'pub', 'get'],
                cwd=app_dir,
                check=True,
                stdout=subprocess.DEVNULL,
            )
    raw = subprocess.check_output(
        [dart_bin, 'pub', 'deps', '--json'],
        cwd=app_dir,
        text=True,
    )
    data = json.loads(raw)
    pkgs = {p['name']: p for p in data['packages']}
    runtime: set[str] = set()
    queue: deque[str] = deque(direct_runtime)
    while queue:
        name = queue.popleft()
        if name in runtime or name not in pkgs:
            continue
        runtime.add(name)
        for dep in pkgs[name].get('dependencies', []):
            queue.append(dep)
    dev_only = (set(pkgs) - runtime - {'keeva'}) | set(ENGINE_DEV_TEST_PACKAGES)
    return sorted(dev_only, key=str.lower)


def _dart_string(value: str) -> str:
    escaped = (
        value.replace('\\', '\\\\')
        .replace("'", "\\'")
        .replace('$', '\\$')
        .replace('\n', '\\n')
    )
    return f"'{escaped}'"


def _extract_existing_excluded_packages(dart_path: Path) -> list[str]:
    if not dart_path.is_file():
        return sorted(ENGINE_DEV_TEST_PACKAGES, key=str.lower)
    text = dart_path.read_text(encoding='utf-8')
    match = re.search(
        r'const kExcludedDevLicensePackages = <String>\{([^}]*)\};',
        text,
        re.S,
    )
    if not match:
        return sorted(ENGINE_DEV_TEST_PACKAGES, key=str.lower)
    return re.findall(r"'([^']+)'", match.group(1))


def render_dart(
    bundled: list[dict[str, str]],
    rust_crates: list[dict[str, str]],
    excluded_dev: list[str],
) -> str:
    lines: list[str] = [
        '// Generated by tools/gen_third_party_notices.py. Do not edit by hand.',
        '',
        'class ThirdPartyNotice {',
        '  const ThirdPartyNotice({',
        '    required this.name,',
        '    required this.license,',
        '    this.version,',
        '    this.sourceUrl,',
        '    this.details,',
        '  });',
        '',
        '  final String name;',
        '  final String license;',
        '  final String? version;',
        '  final String? sourceUrl;',
        '  final String? details;',
        '}',
        '',
        'const kBundledAssetNotices = <ThirdPartyNotice>[',
    ]
    for item in bundled:
        lines.append('  ThirdPartyNotice(')
        lines.append(f'    name: {_dart_string(item["name"])},')
        lines.append(f'    license: {_dart_string(item["license"])},')
        if item['source_url']:
            lines.append(f'    sourceUrl: {_dart_string(item["source_url"])},')
        lines.append(f'    details: {_dart_string(item["details"])},')
        lines.append('  ),')
    lines.extend([
        '];',
        '',
        'const kRustRuntimeNotices = <ThirdPartyNotice>[',
    ])
    for item in rust_crates:
        lines.append('  ThirdPartyNotice(')
        lines.append(f'    name: {_dart_string(item["name"])},')
        lines.append(f'    version: {_dart_string(item["version"])},')
        lines.append(f'    license: {_dart_string(item["license"])},')
        if item['source_url']:
            lines.append(f'    sourceUrl: {_dart_string(item["source_url"])},')
        lines.append('  ),')
    lines.extend([
        '];',
        '',
        'const kExcludedDevLicensePackages = <String>{',
    ])
    for pkg in excluded_dev:
        lines.append(f'  {_dart_string(pkg)},')
    lines.extend(['};', ''])
    return '\n'.join(lines)


def _format_with_dart(content: str, dart_bin: str | None) -> str:
    if not dart_bin:
        return content
    return subprocess.check_output(
        [dart_bin, 'format', '--output=show'],
        input=content,
        text=True,
        cwd=ROOT / 'app',
    )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    parser.add_argument('--dart', default=None)
    parser.add_argument('--output', type=Path, default=OUT_DART)
    args = parser.parse_args(argv)

    dart_bin = _find_dart(args.dart)
    bundled = parse_bundled_notices(NOTICES_MD.read_text(encoding='utf-8'))
    rust_crates = collect_rust_runtime_notices(ROOT)
    if dart_bin:
        excluded_dev = collect_excluded_dev_dart_packages(ROOT, dart_bin=dart_bin)
    elif args.check:
        excluded_dev = _extract_existing_excluded_packages(args.output)
    else:
        raise SystemExit('dart executable not found; pass --dart <path>')

    rendered = _format_with_dart(render_dart(bundled, rust_crates, excluded_dev), dart_bin)
    if args.check:
        actual = args.output.read_text(encoding='utf-8') if args.output.is_file() else ''
        matches = (
            actual == rendered
            if dart_bin
            else re.sub(r'\s+', '', actual) == re.sub(r'\s+', '', rendered)
        )
        if not matches:
            print(
                f'{args.output} is out of date; run python3 -B tools/gen_third_party_notices.py',
                file=sys.stderr,
            )
            return 1
        print(
            f'third-party notices up to date: {len(bundled)} bundled, '
            f'{len(rust_crates)} rust runtime, {len(excluded_dev)} excluded dev packages'
        )
        return 0

    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(rendered, encoding='utf-8')
    print(
        f'Wrote {args.output}: {len(bundled)} bundled, '
        f'{len(rust_crates)} rust runtime, {len(excluded_dev)} excluded dev packages'
    )
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
