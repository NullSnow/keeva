"""Tests for multi-browser extension builder (Chrome, Edge, Firefox) and Firefox native host manifest."""
import json
from pathlib import Path
import shutil
import sys
import tempfile
import unittest
import zipfile

REPO_ROOT = Path(__file__).resolve().parents[2]
TOOLS = REPO_ROOT / 'tools'
if str(TOOLS) not in sys.path:
    sys.path.insert(0, str(TOOLS))

from extensions.build import build_target, transform_manifest
from installer.chrome_manifest import (
    DEFAULT_FIREFOX_EXTENSION_ID,
    build_firefox_manifest,
    verify_firefox_manifest,
    write_firefox_manifest_atomic,
)
from installer.spec import load_spec


class ExtensionsBuildTest(unittest.TestCase):
    def _copy_extension(
        self,
        root: Path,
        *,
        wasm_bytes: bytes = b'\x00asm\x01\x00\x00\x00',
    ) -> Path:
        dst = root / 'extensions' / 'chrome'
        shutil.copytree(
            REPO_ROOT / 'extensions' / 'chrome',
            dst,
            ignore=shutil.ignore_patterns('target'),
        )
        wasm = dst / 'crypto' / 'noise.wasm'
        wasm.parent.mkdir(parents=True, exist_ok=True)
        wasm.write_bytes(wasm_bytes)
        return dst

    def test_transform_manifest_edge_and_firefox_contracts(self):
        base = json.loads((REPO_ROOT / 'extensions/chrome/manifest.json').read_text(encoding='utf-8'))

        edge = transform_manifest(base, 'edge')
        self.assertEqual(edge['key'], base['key'])
        self.assertEqual(edge['background'], base['background'])
        self.assertNotIn('minimum_chrome_version', edge)

        firefox = transform_manifest(base, 'firefox')
        self.assertNotIn('key', firefox)
        self.assertNotIn('minimum_chrome_version', firefox)
        self.assertEqual(firefox['background'], {'scripts': ['worker.mjs'], 'type': 'module'})
        self.assertEqual(
            firefox['browser_specific_settings']['gecko']['id'],
            DEFAULT_FIREFOX_EXTENSION_ID,
        )
        self.assertEqual(
            firefox['browser_specific_settings']['gecko']['strict_min_version'],
            '128.0',
        )

    def test_build_target_produces_unpacked_dirs_and_archives_for_edge_and_firefox(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            ext_dir = self._copy_extension(tmp_path)
            dist = tmp_path / 'dist'
            edge_dir, edge_zip = build_target(
                ext_dir,
                dist,
                'edge',
                skip_build=True,
                write_archive=True,
                repo_root=REPO_ROOT,
            )
            self.assertTrue((edge_dir / 'manifest.json').is_file())
            self.assertTrue((edge_dir / 'crypto/noise.wasm').is_file())
            self.assertTrue((edge_dir / 'i18n.js').is_file())
            self.assertTrue((edge_dir / '_locales/en/messages.json').is_file())
            self.assertTrue((edge_dir / '_locales/zh_CN/messages.json').is_file())
            self.assertFalse((edge_dir / 'test').exists())
            self.assertTrue(edge_zip and edge_zip.is_file() and edge_zip.suffix == '.zip')
            with zipfile.ZipFile(edge_zip) as zf:
                names = set(zf.namelist())
                self.assertIn('i18n.js', names)
                self.assertIn('_locales/en/messages.json', names)
                self.assertIn('_locales/zh_CN/messages.json', names)

            ff_dir, ff_xpi = build_target(
                ext_dir,
                dist,
                'firefox',
                skip_build=True,
                write_archive=True,
                repo_root=REPO_ROOT,
            )
            ff_manifest = json.loads((ff_dir / 'manifest.json').read_text(encoding='utf-8'))
            self.assertEqual(ff_manifest['background'], {'scripts': ['worker.mjs'], 'type': 'module'})
            self.assertEqual(
                ff_manifest['browser_specific_settings']['gecko']['id'],
                DEFAULT_FIREFOX_EXTENSION_ID,
            )
            self.assertTrue(ff_xpi and ff_xpi.is_file() and ff_xpi.suffix == '.xpi')
            with zipfile.ZipFile(ff_xpi) as zf:
                names = set(zf.namelist())
                self.assertIn('manifest.json', names)
                self.assertIn('crypto/noise.wasm', names)
                self.assertIn('worker.mjs', names)
                self.assertIn('i18n.js', names)
                self.assertIn('_locales/en/messages.json', names)
                self.assertIn('_locales/zh_CN/messages.json', names)
                self.assertFalse(any(n.startswith('test/') for n in names))

    def test_firefox_native_host_manifest_roundtrip(self):
        spec = load_spec(REPO_ROOT)
        helper = r'C:\Keeva\KeevaNativeMessagingHost.exe'
        built = build_firefox_manifest(spec, helper)
        self.assertEqual(built['allowed_extensions'], [DEFAULT_FIREFOX_EXTENSION_ID])
        self.assertNotIn('allowed_origins', built)
        with tempfile.TemporaryDirectory() as tmp:
            dest = Path(tmp) / 'tech.taicheng.keeva.firefox.json'
            write_firefox_manifest_atomic(dest, spec, helper)
            verify_firefox_manifest(dest, spec, helper)


if __name__ == '__main__':
    unittest.main()
