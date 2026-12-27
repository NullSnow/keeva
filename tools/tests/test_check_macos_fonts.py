"""Unit tests for tools/macos/prune_unused_fonts.py."""
import json
from pathlib import Path
import sys
import tempfile
import unittest

TOOLS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(TOOLS / 'macos'))

import prune_unused_fonts as prune


class MacosPruneUnusedFontsTest(unittest.TestCase):
    def _make_assets(self, root: Path) -> Path:
        assets = root / 'App.framework/Versions/A/Resources/flutter_assets'
        assets.mkdir(parents=True)
        for prefix in prune.PRUNED_PREFIXES:
            d = assets / prefix.rstrip('/')
            d.mkdir(parents=True)
            (d / 'font.ttf').write_bytes(b'ttf')
            (d / 'LICENSE.txt').write_text('license', encoding='utf-8')
        keep = assets / 'assets/branding/keeva-mark.png'
        keep.parent.mkdir(parents=True)
        keep.write_bytes(b'png')
        shader = assets / 'shaders/ink_sparkle.frag'
        shader.parent.mkdir(parents=True)
        shader.write_bytes(b'shader')

        (assets / 'FontManifest.json').write_text(
            json.dumps([
                {'family': 'GeistMono', 'fonts': [{'weight': 400, 'asset': 'assets/fonts/geist_mono/font.ttf'}]},
                {'family': 'MiSansLatin', 'fonts': [{'weight': 400, 'asset': 'assets/fonts/misans_latin/font.ttf'}]},
                {'family': 'MiSans10k', 'fonts': [{'weight': 400, 'asset': 'assets/fonts/misans_10k/font.ttf'}]},
            ]),
            encoding='utf-8',
        )
        pairs = [
            ('assets/branding/keeva-mark.png', [('map', [('asset', 'assets/branding/keeva-mark.png')])]),
            ('assets/fonts/geist_mono/font.ttf', [('map', [('asset', 'assets/fonts/geist_mono/font.ttf')])]),
            ('assets/fonts/misans_latin/font.ttf', [('map', [('asset', 'assets/fonts/misans_latin/font.ttf')])]),
            ('assets/fonts/misans_10k/font.ttf', [('map', [('asset', 'assets/fonts/misans_10k/font.ttf')])]),
            ('assets/fonts/misans_10k/LICENSE.txt', [('map', [('asset', 'assets/fonts/misans_10k/LICENSE.txt')])]),
            ('shaders/ink_sparkle.frag', [('map', [('asset', 'shaders/ink_sparkle.frag')])]),
        ]
        (assets / 'AssetManifest.bin').write_bytes(prune.encode_manifest_map(pairs))
        return assets

    def test_prunes_fonts_and_rewrites_manifests_idempotently(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            assets = self._make_assets(root)
            framework = root / 'App.framework'
            self.assertEqual(prune.prune_fonts(framework), 3)
            self.assertFalse((assets / 'assets/fonts').exists())
            self.assertTrue((assets / 'assets/branding/keeva-mark.png').is_file())
            self.assertTrue((assets / 'shaders/ink_sparkle.frag').is_file())
            self.assertEqual(json.loads((assets / 'FontManifest.json').read_text(encoding='utf-8')), [])
            decoded = prune._decode_manifest_map((assets / 'AssetManifest.bin').read_bytes())
            keys = [k for k, _ in decoded]
            self.assertEqual(keys, ['assets/branding/keeva-mark.png', 'shaders/ink_sparkle.frag'])
            first_bin = (assets / 'AssetManifest.bin').read_bytes()
            self.assertEqual(prune.prune_fonts(framework), 0)
            self.assertEqual((assets / 'AssetManifest.bin').read_bytes(), first_bin)

    def test_round_trips_real_flutter_asset_manifest_if_present(self):
        repo_root = TOOLS.parent
        candidates = (
            repo_root / 'app/build/unit_test_assets/AssetManifest.bin',
            repo_root / 'app/build/flutter_assets/AssetManifest.bin',
        )
        sample = next((p for p in candidates if p.is_file()), None)
        if sample is None:
            return
        raw = sample.read_bytes()
        decoded = prune._decode_manifest_map(raw)
        self.assertEqual(prune.encode_manifest_map(decoded), raw)


if __name__ == '__main__':
    unittest.main()
