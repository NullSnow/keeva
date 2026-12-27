"""Unit tests for tools/update_psl_dafsa.py."""
from pathlib import Path
import sys
import tempfile
import unittest

TOOLS = Path(__file__).resolve().parents[1]
if str(TOOLS) not in sys.path:
    sys.path.insert(0, str(TOOLS))

import update_psl_dafsa as psl_gen


SYNTHETIC_PSL = """\
// ===BEGIN ICANN DOMAINS===
com
co.uk
*.ck
!www.ck
// ===END ICANN DOMAINS===

// ===BEGIN PRIVATE DOMAINS===
github.io
// ===END PRIVATE DOMAINS===
"""


class PslDafsaGeneratorTest(unittest.TestCase):
    def test_parses_normal_wildcard_exception_and_private_rules(self):
        rules, stats = psl_gen.parse_psl(SYNTHETIC_PSL)
        self.assertEqual(stats['total_rules'], 5)
        self.assertEqual(stats['icann_rules'], 4)
        self.assertEqual(stats['private_rules'], 1)
        self.assertEqual(stats['wildcard_rules'], 1)
        self.assertEqual(stats['exception_rules'], 1)
        self.assertEqual(rules[('com',)], psl_gen.FLAG_EXACT)
        self.assertEqual(rules[('uk', 'co')], psl_gen.FLAG_EXACT)
        self.assertEqual(rules[('ck',)], psl_gen.FLAG_WILDCARD)
        self.assertEqual(rules[('ck', 'www')], psl_gen.FLAG_EXCEPTION)
        self.assertEqual(rules[('io', 'github')], psl_gen.FLAG_EXACT)

    def test_overlapping_exact_and_wildcard_flags_combine(self):
        rules, _ = psl_gen.parse_psl('app\nstrw.app\n*.strw.app\n!ok.strw.app\n')
        self.assertEqual(rules[('app', 'strw')], psl_gen.FLAG_EXACT | psl_gen.FLAG_WILDCARD)
        self.assertEqual(rules[('app', 'strw', 'ok')], psl_gen.FLAG_EXCEPTION)

    def test_offline_cli_writes_deterministic_dafsa_and_metadata(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src = root / 'psl.dat'
            src.write_text(SYNTHETIC_PSL, encoding='utf-8')
            out = root / 'psl.dafsa'
            meta = root / 'PSL_SOURCE.json'
            self.assertEqual(
                psl_gen.main(['--input', str(src), '--output', str(out), '--metadata', str(meta)]),
                0,
            )
            first = out.read_bytes()
            self.assertTrue(first.startswith(psl_gen.MAGIC))
            self.assertTrue(meta.is_file())
            self.assertEqual(
                psl_gen.main(['--input', str(src), '--output', str(out), '--metadata', str(meta)]),
                0,
            )
            self.assertEqual(out.read_bytes(), first)

    def test_rejects_invalid_rule_syntax(self):
        with self.assertRaises(ValueError):
            psl_gen.parse_psl('a.*.example\n')


if __name__ == '__main__':
    unittest.main()
