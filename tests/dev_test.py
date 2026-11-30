import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


DEV = Path(__file__).resolve().parents[1] / 'scripts/dev'


class DevDiagnosticsTests(unittest.TestCase):
    def run_dev(self, *args, cargo, env_text):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            scripts = root / 'scripts'
            scripts.mkdir()
            shutil.copy2(DEV, scripts / 'dev')
            (root / '.env').write_text(env_text, encoding='utf-8')
            stub = root / 'cargo'
            stub.write_text('#!/bin/sh\n' + cargo, encoding='utf-8')
            stub.chmod(0o700)
            return subprocess.run(
                [scripts / 'dev', *args],
                env={'PATH': f'{root}{os.pathsep}{os.defpath}'},
                capture_output=True,
                text=True,
                timeout=10,
                check=False,
            )

    def test_start_exposes_bind_error_and_keeps_exit_code(self):
        result = self.run_dev(
            cargo='printf "%s\\n" "Error: Address already in use (os error 48)" >&2\nexit 1\n',
            env_text='DATABASE_URL=postgres://tester:synthetic@127.0.0.1/test\n',
        )
        self.assertEqual(result.returncode, 1)
        self.assertIn('Address already in use', result.stderr)
        self.assertIn('退出码 1', result.stderr)
        self.assertNotIn('填写 DATABASE_URL', result.stderr)

    def test_routes_keep_stdout_and_redact_sensitive_stderr(self):
        result = self.run_dev(
            'routes',
            cargo=(
                'printf "%s\\n" "/_health GET"\n'
                'printf "%s\\n" "Error: connecting to $DATABASE_URL; secret $MINIAPP_APP_SECRET; '
                'password not@for-output; redis REDISS://test:private@hidden/1" >&2\n'
            ),
            env_text=(
                'DATABASE_URL=postgres://tester:not%40for-output@127.0.0.1/test\n'
                'MINIAPP_APP_SECRET=synthetic-secret-not-for-output\n'
            ),
        )
        self.assertEqual(result.returncode, 0)
        self.assertEqual(result.stdout, '/_health GET\n')
        self.assertIn('Error: connecting to [已脱敏]', result.stderr)
        for secret in ('synthetic-secret-not-for-output', 'not%40for-output', 'not@for-output', 'private@hidden'):
            self.assertNotIn(secret, result.stderr)

    def test_missing_database_url_still_fails_before_cargo(self):
        result = self.run_dev(cargo='printf "unexpected cargo invocation"\n', env_text='')
        self.assertEqual(result.returncode, 1)
        self.assertIn('缺少 DATABASE_URL', result.stderr)
        self.assertEqual(result.stdout, '')


if __name__ == '__main__':
    unittest.main()
