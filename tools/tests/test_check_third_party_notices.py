"""Unit tests for tools/gen_third_party_notices.py."""
from pathlib import Path
import sys
import unittest

TOOLS = Path(__file__).resolve().parents[1]
REPO_ROOT = TOOLS.parent
if str(TOOLS) not in sys.path:
    sys.path.insert(0, str(TOOLS))

import gen_third_party_notices as gen


class ThirdPartyNoticesGeneratorTest(unittest.TestCase):
    def test_parses_all_non_font_bundled_notices(self):
        md_text = (REPO_ROOT / 'docs/THIRD_PARTY_NOTICES.md').read_text(encoding='utf-8')
        notices = gen.parse_bundled_notices(md_text)
        names = [n['name'] for n in notices]
        self.assertEqual(len(notices), 7)
        for expected in (
            'Solar icons',
            'EFF 2016 large wordlist',
            'MingCute icons',
            'Phosphor icons',
            'Huge icons',
            'keepass-rs',
            'Public Suffix List',
        ):
            self.assertIn(expected, names)
        self.assertNotIn('MiSans fonts', names)
        self.assertNotIn('Geist Mono', names)
        for item in notices:
            self.assertTrue(item['license'], f'Missing license for {item["name"]}')
            self.assertTrue(item['details'], f'Missing details for {item["name"]}')

    def test_collects_runtime_rust_crates_without_unknown_or_dev_deps(self):
        crates = gen.collect_rust_runtime_notices(REPO_ROOT)
        names = {c['name'] for c in crates}
        self.assertGreater(len(crates), 100)
        for expected in ('argon2', 'ring', 'ruzstd', 'allo-isolate'):
            self.assertIn(expected, names)
        for excluded in ('qrcode', 'keeva_core', 'keeva_facade', 'keeva_platform'):
            self.assertNotIn(excluded, names)
        allo = next(c for c in crates if c['name'] == 'allo-isolate')
        self.assertEqual(allo['license'], 'Apache-2.0')
        for crate in crates:
            self.assertTrue(crate['license'])
            self.assertNotEqual(crate['license'].lower(), 'unknown')

    def test_check_mode_matches_generated_dart_file(self):
        self.assertEqual(gen.main(['--check']), 0)


if __name__ == '__main__':
    unittest.main()
