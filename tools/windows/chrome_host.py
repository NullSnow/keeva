"""Render and register Chrome's Windows native messaging host for local development."""
import argparse
from pathlib import Path
import sys

TOOLS = Path(__file__).resolve().parents[1]
if str(TOOLS) not in sys.path:
    sys.path.insert(0, str(TOOLS))

from installer.chrome_manifest import (
    validate_helper_path,
    verify_firefox_manifest,
    verify_manifest,
    write_firefox_manifest_atomic,
    write_manifest_atomic,
)
from installer.spec import load_spec

SPEC = load_spec()
HELPER_EXE = SPEC.windows.helper_exe
MANIFEST_FILENAME = SPEC.windows.chrome_manifest_filename
FIREFOX_MANIFEST_FILENAME = f'{SPEC.host_id}.firefox.json'
CHROME_REGISTRY_SUBKEY = SPEC.windows.chrome_registry_subkey
EDGE_REGISTRY_SUBKEY = f'Software\\Microsoft\\Edge\\NativeMessagingHosts\\{SPEC.host_id}'
FIREFOX_REGISTRY_SUBKEY = f'Software\\Mozilla\\NativeMessagingHosts\\{SPEC.host_id}'


def _write_hkcu_registry(subkey: str, value: str) -> None:
    import winreg  # Windows-only stdlib module

    with winreg.CreateKeyEx(winreg.HKEY_CURRENT_USER, subkey, 0, winreg.KEY_SET_VALUE) as key:
        winreg.SetValueEx(key, '', 0, winreg.REG_SZ, value)


def _delete_hkcu_registry(subkey: str) -> None:
    import winreg  # Windows-only stdlib module

    try:
        winreg.DeleteKey(winreg.HKEY_CURRENT_USER, subkey)
    except FileNotFoundError:
        pass


def register(bundle_dir: Path, *, reg_writer=None, browsers: tuple[str, ...] = ('chrome',)) -> Path:
    bundle = bundle_dir.resolve(strict=True)
    helper = bundle / HELPER_EXE
    if not helper.is_file():
        raise SystemExit(f'Missing executable helper: {helper}')
    validate_helper_path(str(helper))
    writer = _write_hkcu_registry if reg_writer is None else reg_writer
    manifest_path = bundle / MANIFEST_FILENAME
    if 'chrome' in browsers or 'edge' in browsers:
        write_manifest_atomic(manifest_path, SPEC, str(helper))
        verify_manifest(manifest_path, SPEC, str(helper))
    if 'chrome' in browsers:
        writer(CHROME_REGISTRY_SUBKEY, str(manifest_path))
    if 'edge' in browsers:
        writer(EDGE_REGISTRY_SUBKEY, str(manifest_path))
    if 'firefox' in browsers:
        ff_manifest = bundle / FIREFOX_MANIFEST_FILENAME
        write_firefox_manifest_atomic(ff_manifest, SPEC, str(helper))
        verify_firefox_manifest(ff_manifest, SPEC, str(helper))
        writer(FIREFOX_REGISTRY_SUBKEY, str(ff_manifest))
    return manifest_path


def unregister(
    *,
    bundle_dir: Path | None = None,
    reg_deleter=None,
    browsers: tuple[str, ...] = ('chrome',),
) -> None:
    deleter = _delete_hkcu_registry if reg_deleter is None else reg_deleter
    if 'chrome' in browsers:
        deleter(CHROME_REGISTRY_SUBKEY)
    if 'edge' in browsers:
        deleter(EDGE_REGISTRY_SUBKEY)
    if 'firefox' in browsers:
        deleter(FIREFOX_REGISTRY_SUBKEY)
    if bundle_dir is not None:
        if 'chrome' in browsers or 'edge' in browsers:
            (bundle_dir / MANIFEST_FILENAME).unlink(missing_ok=True)
        if 'firefox' in browsers:
            (bundle_dir / FIREFOX_MANIFEST_FILENAME).unlink(missing_ok=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        '--browsers',
        default='chrome,edge,firefox',
        help='Comma-separated browsers to register/unregister (chrome,edge,firefox)',
    )
    commands = parser.add_subparsers(dest='command', required=True)
    commands.add_parser('register').add_argument('bundle_dir', type=Path)
    unreg = commands.add_parser('unregister')
    unreg.add_argument('--bundle-dir', type=Path, default=None)
    args = parser.parse_args()
    selected = tuple(b.strip().lower() for b in args.browsers.split(',') if b.strip())
    if args.command == 'register':
        register(args.bundle_dir, browsers=selected)
    else:
        unregister(bundle_dir=args.bundle_dir, browsers=selected)
