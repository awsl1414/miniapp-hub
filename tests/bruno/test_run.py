import json
import tempfile
import unittest
from pathlib import Path

from run import COLLECTION, LIVE_SUITES, SUITES, live_preflight, summarize


class ReportTest(unittest.TestCase):
    def setUp(self):
        self.names = sorted(str(path.relative_to(COLLECTION))
                            for path in (COLLECTION / 'smoke').glob('*.bru'))
        self.results = [
            {'test': {'filename': name}, 'status': 'pass', 'error': None,
             'request': {'url': 'http://127.0.0.1/synthetic-secret'},
             'assertionResults': [{'status': 'pass', 'description': 'synthetic-secret'}],
             'testResults': []}
            for name in self.names
        ]

    def summary(self, code=0):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / 'report.json'
            path.write_text(json.dumps([{'results': self.results}]))
            return summarize(code, path, ['smoke'], len(self.names))

    def test_output_contains_only_counts(self):
        safe = self.summary()
        self.assertTrue(safe['ok'])
        self.assertEqual(safe['passed'], 2)
        self.assertNotIn('synthetic-secret', json.dumps(safe))
        self.assertNotIn('filename', safe)

    def test_incomplete_or_skipped_runs_fail_even_when_cli_exits_zero(self):
        self.results[0]['skipped'] = True
        self.assertFalse(self.summary()['ok'])
        self.assertEqual(self.summary()['skipped'], 1)
        self.results.pop()
        self.assertEqual(self.summary()['missing'], 1)
        self.assertFalse(self.summary()['ok'])

    def test_failing_checks_or_cli_fail_the_suite(self):
        self.assertFalse(self.summary(code=1)['ok'])
        self.results[0]['assertionResults'][0]['status'] = 'fail'
        self.assertEqual(self.summary()['failed'], 1)
        self.assertFalse(self.summary()['ok'])

    def test_duplicate_unknown_requests_fail_closed(self):
        with self.assertRaises(ValueError):
            self.results.append(self.results[0])
            self.summary()
        self.results.pop()
        self.results[0]['test']['filename'] = 'unknown.bru'
        with self.assertRaises(ValueError):
            self.summary()


class RegistryTest(unittest.TestCase):
    """预期计数与集合实际文件数必须始终一致，两个目标各算一遍。"""

    def check(self, table, folders_of):
        for suite, entry in table.items():
            with self.subTest(suite=suite):
                folders, expected = folders_of(entry)
                names = {path for folder in folders for path in (COLLECTION / folder).rglob('*.bru')}
                self.assertEqual(len(names), expected)

    def test_fixture_counts_match_the_collection(self):
        self.check(SUITES, lambda entry: (entry[1], entry[2]))

    def test_live_counts_match_the_collection(self):
        self.check(LIVE_SUITES, lambda entry: (entry[0], entry[1]))

    def test_live_folders_are_leaves(self):
        # `bru run` 不递归子目录；指向带子目录的文件夹会静默跑 0 条请求。
        for suite, (folders, _) in LIVE_SUITES.items():
            for folder in folders:
                with self.subTest(suite=suite, folder=folder):
                    self.assertFalse(any(path.is_dir() for path in (COLLECTION / folder).iterdir()))

    def test_live_preflight_rejects_non_absolute_targets(self):
        for target in ['127.0.0.1:5150', 'ftp://127.0.0.1', 'http://127.0.0.1:5150/api',
                       'http://user:pass@127.0.0.1', 'http://127.0.0.1?x=1']:
            with self.subTest(target=target), self.assertRaises(ValueError):
                live_preflight(target)


if __name__ == '__main__':
    unittest.main()
