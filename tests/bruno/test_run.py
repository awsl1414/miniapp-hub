import json
import tempfile
import unittest
from pathlib import Path

from run import COLLECTION, summarize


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


if __name__ == '__main__':
    unittest.main()
