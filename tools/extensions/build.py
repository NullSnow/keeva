"""Build shared Chrome, Microsoft Edge, and Mozilla Firefox extensions from extensions/chrome."""
import argparse
import copy
import json
from pathlib import Path
import shutil
import subprocess
import sys
import zipfile

TOOLS = Path(__file__).resolve().parents[1]
if str(TOOLS) not in sys.path:
    sys.path.insert(0, str(TOOLS))

from chrome.package import (
    FIXED_ZIP_DATE_TIME,
    WASM_MAGIC,
    _collect_runtime_files,
    _validate_extension_origin,
    _validate_locales,
)
from installer.chrome_manifest import DEFAULT_FIREFOX_EXTENSION_ID
from installer.spec import load_spec

TARGETS = ('chrome', 'edge', 'firefox')
FIREFOX_MIN_VERSION = '128.0'


def transform_manifest(base_manifest: dict[str, object], target: str) -> dict[str, object]:
    """Derive a browser-specific MV3 manifest from the shared Chrome source manifest."""
    if target not in TARGETS:
        raise ValueError(f'Unsupported browser extension target: {target!r}')
    manifest = copy.deepcopy(base_manifest)
    if target == 'chrome':
        return manifest
    if target == 'edge':
        # Edge is Chromium-based and shares the exact same MV3 manifest and extension public key
        # (so unpacked/side-loaded Edge uses the identical extension ID & Native Messaging origin).
        manifest.pop('minimum_chrome_version', None)
        return manifest
    # Firefox MV3 (128+): uses module event-page scripts + browser_specific_settings.gecko.id.
    manifest.pop('key', None)
    manifest.pop('minimum_chrome_version', None)
    bg = manifest.get('background')
    if isinstance(bg, dict) and isinstance(bg.get('service_worker'), str):
        manifest['background'] = {
            'scripts': [bg['service_worker']],
            'type': bg.get('type', 'module'),
        }
    manifest['browser_specific_settings'] = {
        'gecko': {
            'id': DEFAULT_FIREFOX_EXTENSION_ID,
            'strict_min_version': FIREFOX_MIN_VERSION,
        },
    }
    return manifest


def _manifest_referenced_paths(manifest: dict[str, object]) -> set[str]:
    referenced: set[str] = {'manifest.json', 'crypto/noise.wasm'}
    default_locale = manifest.get('default_locale')
    if isinstance(default_locale, str) and default_locale:
        referenced.add(f'_locales/{default_locale}/messages.json')
    background = manifest.get('background')
    if isinstance(background, dict):
        worker = background.get('service_worker')
        if isinstance(worker, str) and worker:
            referenced.add(worker)
        scripts = background.get('scripts')
        if isinstance(scripts, list):
            referenced.update(v for v in scripts if isinstance(v, str) and v)
    action = manifest.get('action')
    if isinstance(action, dict):
        popup = action.get('default_popup')
        if isinstance(popup, str) and popup:
            referenced.add(popup)
        default_icon = action.get('default_icon')
        if isinstance(default_icon, str) and default_icon:
            referenced.add(default_icon)
        elif isinstance(default_icon, dict):
            referenced.update(v for v in default_icon.values() if isinstance(v, str) and v)
    icons = manifest.get('icons')
    if isinstance(icons, dict):
        referenced.update(v for v in icons.values() if isinstance(v, str) and v)
    content_scripts = manifest.get('content_scripts')
    if isinstance(content_scripts, list):
        for entry in content_scripts:
            if not isinstance(entry, dict):
                continue
            for field in ('js', 'css'):
                items = entry.get(field)
                if isinstance(items, list):
                    referenced.update(v for v in items if isinstance(v, str) and v)
    return referenced


def build_target(
    source_dir: Path,
    dist_root: Path,
    target: str,
    *,
    skip_build: bool = False,
    write_archive: bool = False,
    repo_root: Path | None = None,
) -> tuple[Path, Path | None]:
    resolved_root = (
        Path(repo_root).resolve()
        if repo_root is not None
        else Path(__file__).resolve().parents[2]
    )
    spec = load_spec(resolved_root)
    src = source_dir.resolve(strict=True)
    manifest_path = src / 'manifest.json'
    if not manifest_path.is_file():
        raise ValueError(f'Missing manifest.json in {src}')
    base_manifest = json.loads(manifest_path.read_text(encoding='utf-8'))
    if not isinstance(base_manifest, dict):
        raise ValueError('Invalid manifest.json structure')
    if base_manifest.get('version') != spec.version_short:
        raise ValueError(
            f"manifest.json version ({base_manifest.get('version')!r}) differs from "
            f'app/pubspec.yaml ({spec.version_short!r})'
        )
    _validate_extension_origin(base_manifest, spec.chrome_extension_origin)

    if not skip_build:
        build_script = src / 'crypto' / 'build.py'
        if not build_script.is_file():
            raise ValueError(f'Missing WASM build script: {build_script}')
        subprocess.run([sys.executable, '-B', str(build_script)], check=True)

    wasm_path = src / 'crypto' / 'noise.wasm'
    if not wasm_path.is_file():
        raise ValueError('Missing compiled crypto/noise.wasm')
    wasm_bytes = wasm_path.read_bytes()
    if not wasm_bytes.startswith(WASM_MAGIC):
        raise ValueError('Invalid crypto/noise.wasm: expected non-empty WASM binary')

    runtime_files = _collect_runtime_files(src)
    target_manifest = transform_manifest(base_manifest, target)
    manifest_bytes = (json.dumps(target_manifest, ensure_ascii=False, indent=2) + '\n').encode('utf-8')
    missing = sorted(_manifest_referenced_paths(target_manifest) - (set(runtime_files) | {'manifest.json'}))
    if missing:
        raise ValueError(f"Missing manifest-referenced files for {target}: {', '.join(missing)}")
    _validate_locales(target_manifest, runtime_files)

    out_dir = dist_root.resolve() / target
    if out_dir.exists():
        shutil.rmtree(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    for rel_posix, src_path in sorted(runtime_files.items()):
        dest = out_dir / rel_posix
        dest.parent.mkdir(parents=True, exist_ok=True)
        if rel_posix == 'manifest.json':
            dest.write_bytes(manifest_bytes)
        else:
            shutil.copy2(src_path, dest)

    archive_path = None
    if write_archive:
        ext = 'xpi' if target == 'firefox' else 'zip'
        archive_path = dist_root.resolve() / f'{spec.app_name}-{spec.version_short}-{target}-extension.{ext}'
        with zipfile.ZipFile(archive_path, 'w', compression=zipfile.ZIP_DEFLATED) as archive:
            for rel_posix in sorted(runtime_files):
                info = zipfile.ZipInfo(rel_posix, date_time=FIXED_ZIP_DATE_TIME)
                info.compress_type = zipfile.ZIP_DEFLATED
                info.external_attr = 0o100644 << 16
                data = manifest_bytes if rel_posix == 'manifest.json' else runtime_files[rel_posix].read_bytes()
                archive.writestr(info, data)
    return out_dir, archive_path


def main(argv=None) -> int:
    repo = Path(__file__).resolve().parents[2]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source-dir', type=Path, default=repo / 'extensions' / 'chrome')
    parser.add_argument('--dist-root', type=Path, default=repo / 'extensions' / 'dist')
    parser.add_argument('--target', choices=(*TARGETS, 'all'), default='all')
    parser.add_argument('--skip-build', action='store_true')
    parser.add_argument('--zip', action='store_true')
    args = parser.parse_args(argv)
    targets = TARGETS if args.target == 'all' else (args.target,)
    skip_wasm = args.skip_build
    for idx, target in enumerate(targets):
        out_dir, archive = build_target(
            args.source_dir,
            args.dist_root,
            target,
            skip_build=skip_wasm or idx > 0,
            write_archive=args.zip,
            repo_root=repo,
        )
        suffix = f' (+ {archive})' if archive else ''
        print(f'Built {target} extension -> {out_dir}{suffix}')
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
