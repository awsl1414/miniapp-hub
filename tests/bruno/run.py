#!/usr/bin/env python3
import argparse
import json
import os
import re
import selectors
import signal
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
COLLECTION = ROOT / 'tests' / 'bruno'
SUITES = {
    'sessions': ('bruno_sessions', ['smoke', 'platform/sessions'], 24),
    'callback': ('bruno_wechat_callback', ['platform/wechat_callback'], 5),
    'privacy': ('bruno_profile_privacy', ['platform/profile_privacy'], 60),
    'files': ('bruno_private_files', ['platform/private_files'], 7),
    'topics': ('bruno_precision_speed_community', ['miniapps/precision-speed/community/topics'], 10),
    'text': ('bruno_precision_speed_community', ['miniapps/precision-speed/community/text'], 28),
    'moderation': ('bruno_precision_speed_community', ['miniapps/precision-speed/community/moderation'], 22),
    'candidates': ('bruno_precision_speed_candidates', ['miniapps/precision-speed/candidates'], 13),
    'public-egress': ('bruno_precision_speed_public_egress', ['miniapps/precision-speed/network-info'], 6),
    'demo-b': ('bruno_demo_b', ['miniapps/demo-b'], 24),
}


def run_suite(suite, executable):
    _, folders, expected = SUITES[suite]
    with tempfile.TemporaryDirectory(prefix='miniapp-bruno-') as tmp:
        env_file = Path(tmp) / 'fixture.json'
        report = Path(tmp) / 'report.json'
        env = {key: value for key, value in os.environ.items() if key.startswith('PG')}
        if url := os.environ.get('TEST_DATABASE_URL'):
            env['TEST_DATABASE_URL'] = url
        if suite == 'files':
            env['F1_BRUNO_ENV'] = str(env_file)
        if suite == 'moderation':
            env['BRUNO_COMMUNITY_SUITE'] = suite
        with subprocess.Popen([executable], cwd=ROOT, env=env, stdout=subprocess.PIPE,
                              stderr=subprocess.DEVNULL, text=True) as service:
            try:
                stdout = service.stdout
                assert stdout is not None
                with selectors.DefaultSelector() as wait:
                    wait.register(stdout, selectors.EVENT_READ)
                    line = stdout.readline() if wait.select(timeout=30) else ''
                match = re.fullmatch(r'Bruno (?:community )?fixture: (http://127\.0\.0\.1:[0-9]+)\n', line)
                if suite == 'files' and line == 'F1 合成回环服务就绪\n' and env_file.is_file():
                    variables = json.loads(env_file.read_text())['variables']
                    base_url = next(value['value'] for value in variables if value['name'] == 'baseUrl')
                    if not re.fullmatch(r'http://127\.0\.0\.1:[0-9]+', base_url):
                        raise ValueError('回环地址验证失败')
                    args = ['--env-file', str(env_file)]
                elif suite != 'files' and match:
                    args = ['--env', 'local', '--env-var', f'baseUrl={match[1]}']
                else:
                    raise ValueError('夹具未就绪；检查 TEST_DATABASE_URL 护栏与测试说明')

                result = subprocess.run(['bru', 'run', *folders, *args, '--noproxy', '--bail',
                                         '--reporter-json', str(report), '--reporter-skip-all-headers',
                                         '--reporter-skip-body'], cwd=COLLECTION,
                                        env={'PATH': os.environ['PATH']}, stdout=subprocess.DEVNULL,
                                        stderr=subprocess.DEVNULL, timeout=120, check=False)
                return summarize(result.returncode, report, folders, expected)
            finally:
                if service.poll() is None:
                    service.terminate()
                try:
                    if service.wait(timeout=15) != 0:
                        raise ValueError('夹具退出或 schema 清理失败')
                except subprocess.TimeoutExpired:
                    service.kill()
                    service.wait()
                    raise ValueError('夹具清理超时；按测试说明处理独享专库残留') from None


def summarize(exit_code, report, folders, expected):
    names = {str(path.relative_to(COLLECTION)) for folder in folders
             for path in (COLLECTION / folder).rglob('*.bru')}
    if len(names) != expected:
        raise ValueError('请求集合变化；核对清单与预期计数')
    iterations = json.loads(report.read_text())
    if len(iterations) != 1:
        raise ValueError('报告必须包含恰好一轮请求')
    results = iterations[0]['results']
    seen, passed, failed, skipped, tests, assertions = set(), 0, 0, 0, 0, 0
    for result in results:
        name = result['test']['filename']
        if name not in names or name in seen:
            raise ValueError('报告含未知或重复请求')
        seen.add(name)
        if result.get('skipped') or result.get('status') == 'skipped':
            skipped += 1
            continue
        test_results = result['testResults']
        assertion_results = result['assertionResults']
        tests += sum(check['status'] == 'pass' for check in test_results)
        assertions += sum(check['status'] == 'pass' for check in assertion_results)
        if (result['status'] == 'pass' and not result.get('error') and
                (test_results or assertion_results) and
                all(check['status'] == 'pass' for check in test_results + assertion_results)):
            passed += 1
        else:
            failed += 1
    return {'expected': expected, 'passed': passed, 'failed': failed, 'skipped': skipped,
            'missing': expected - len(seen), 'tests_passed': tests, 'assertions_passed': assertions,
            'ok': exit_code == 0 and passed == expected}


def main():
    parser = argparse.ArgumentParser(description='只对合成回环夹具运行 Bruno；仅保留计数报告。')
    parser.add_argument('suite', choices=['all', *SUITES], default='all', nargs='?')
    args = parser.parse_args()
    selected = list(SUITES) if args.suite == 'all' else [args.suite]
    directory = ROOT / 'target' / 'bruno'
    directory.mkdir(parents=True, exist_ok=True)
    output = directory / f'{args.suite}-summary.json'
    output.unlink(missing_ok=True)
    env = os.environ.copy()
    env.pop('TEST_DATABASE_URL', None)
    cmd = ['cargo', 'build', '--locked', '--message-format=json']
    examples = {SUITES[suite][0] for suite in selected}
    for example in sorted(examples):
        cmd.extend(['--example', example])
    built = subprocess.run(cmd, cwd=ROOT, env=env, stdout=subprocess.PIPE, check=False, text=True)
    if built.returncode:
        parser.exit(1, 'Bruno 夹具构建失败。\n')
    executables = {}
    for line in built.stdout.splitlines():
        message = json.loads(line)
        if message.get('reason') == 'compiler-artifact' and message.get('executable'):
            executables[message['target']['name']] = message['executable']
    summaries = {}
    errors = []
    for suite in selected:
        try:
            summaries[suite] = run_suite(suite, executables[SUITES[suite][0]])
        except (OSError, ValueError, KeyError, TypeError, StopIteration, subprocess.TimeoutExpired):
            errors.append(suite)
            print(f'{suite}：夹具、报告或清理失败；已抑制原始输出。')
    safe = {'suites': summaries, 'incomplete': errors, 'passed': sum(s['passed'] for s in summaries.values())}
    output.write_text(json.dumps(safe, ensure_ascii=False, indent=2) + '\n')
    print(json.dumps(safe, ensure_ascii=False))
    return 0 if not errors and all(summary['ok'] for summary in summaries.values()) else 1


if __name__ == '__main__':
    def interrupt(_signum, _frame):
        raise KeyboardInterrupt

    signal.signal(signal.SIGTERM, interrupt)
    try:
        raise SystemExit(main())
    except KeyboardInterrupt:
        raise SystemExit(130) from None
