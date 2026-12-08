#!/usr/bin/env python3
import argparse
import http.client
import json
import os
import re
import selectors
import signal
import subprocess
import tempfile
import urllib.parse
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
COLLECTION = ROOT / 'tests' / 'bruno'
DEFAULT_LIVE_BASE_URL = 'http://127.0.0.1:5150'
# 夹具套件：示例进程自建 schema 并自选回环端口，验证受控的失败码、隔离与配额。
SUITES = {
    'auth': ('bruno_sessions', ['smoke', 'platform/auth'], 28),
    'callback': ('bruno_wechat_callback', ['platform/wechat_callback'], 5),
    'privacy': ('bruno_profile_privacy', ['platform/profile_privacy'], 70),
    'files': ('bruno_private_files', ['platform/private_files'], 7),
    'topics': ('bruno_precision_speed_community', ['miniapps/precision-speed/community/topics'], 10),
    'text': ('bruno_precision_speed_community', ['miniapps/precision-speed/community/text'], 28),
    'moderation': ('bruno_precision_speed_community', ['miniapps/precision-speed/community/moderation'], 22),
    'candidates': ('bruno_precision_speed_candidates', ['miniapps/precision-speed/candidates'], 14),
    'public-egress': ('bruno_precision_speed_public_egress', ['miniapps/precision-speed/public-egress'], 7),
    'results': ('bruno_precision_speed_results', ['miniapps/precision-speed/results'], 2),
    'miniprogram-demo': ('bruno_demo_b', ['miniapps/miniprogram-demo'], 25),
}
# 真实环境套件：直连已部署实例，只覆盖不需要微信凭证的客户端可观察行为。
# `bru run` 不递归子目录，因此每套都必须落到叶子目录。
LIVE_SUITES = {
    'live-smoke': (['smoke'], 2),
    'live-candidates': (['live/precision-speed/candidates'], 8),
    'live-results': (['live/precision-speed/results'], 33),
    'live-leaderboard': (['live/precision-speed/leaderboard'], 12),
    'live-public-egress': (['live/precision-speed/public-egress'], 4),
    'live-community': (['live/precision-speed/community'], 16),
    'live-auth': (['live/platform/auth'], 19),
}
SCOPE = {'fixture': SUITES, 'live': LIVE_SUITES}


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


def live_preflight(base_url):
    """确认目标确实是已就绪的真实实例，且目标应用已登记测速产品。"""
    parsed = urllib.parse.urlsplit(base_url)
    if (parsed.scheme not in {'http', 'https'} or not parsed.hostname
            or parsed.path not in ('', '/') or parsed.query or parsed.fragment
            or parsed.username or parsed.password):
        raise ValueError('真实环境地址必须是 http(s) 绝对地址且不带路径、凭据和查询')
    connection_type = (http.client.HTTPSConnection if parsed.scheme == 'https'
                       else http.client.HTTPConnection)

    def fetch(path):
        connection = connection_type(parsed.hostname, parsed.port, timeout=5)
        try:
            connection.request('GET', path)
            response = connection.getresponse()
            return response.status, response.read(4096)
        finally:
            connection.close()

    try:
        status, body = fetch('/_health')
    except (OSError, http.client.HTTPException) as error:
        raise ValueError('真实环境不可达；先启动目标实例') from error
    if status != 200 or json.loads(body) != {'ok': True}:
        raise ValueError('健康探针未返回 200 {ok:true}')
    # 榜单路由只需要应用已登记；任一 2xx/401 都证明路由存在，404 说明应用键或产品绑定缺失。
    status, _ = fetch('/api/v1/apps/precision-speed/precision-speed/leaderboard')
    if status == 404:
        raise ValueError('目标环境未登记 precision-speed 应用；核对 settings.platform.apps')
    return base_url


def run_live_suite(suite, base_url):
    folders, expected = LIVE_SUITES[suite]
    with tempfile.TemporaryDirectory(prefix='miniapp-bruno-live-') as tmp:
        report = Path(tmp) / 'report.json'
        # 真实环境不使用 --env local：环境文件的回环地址可能不是本次目标。
        result = subprocess.run(['bru', 'run', *folders, '--env-var', f'baseUrl={base_url}',
                                 '--noproxy', '--bail', '--reporter-json', str(report),
                                 '--reporter-skip-all-headers', '--reporter-skip-body'],
                                cwd=COLLECTION, env={'PATH': os.environ['PATH']},
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                timeout=120, check=False)
        return summarize(result.returncode, report, folders, expected)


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
    parser = argparse.ArgumentParser(
        description='Bruno 运行器：默认对合成回环夹具跑套件；--target live 直连真实环境。')
    parser.add_argument('suite', choices=['all', *SUITES, *LIVE_SUITES], default='all', nargs='?')
    parser.add_argument('--target', choices=['fixture', 'live'], default='fixture')
    parser.add_argument('--base-url', default=os.environ.get('BRUNO_LIVE_BASE_URL', DEFAULT_LIVE_BASE_URL))
    args = parser.parse_args()
    suites = SCOPE[args.target]
    if args.suite != 'all' and args.suite not in suites:
        parser.error(f'{args.suite} 不属于 --target {args.target}')
    return run_live(parser, args, suites) if args.target == 'live' else run_fixture(parser, args, suites)


def run_live(parser, args, suites):
    selected = list(suites) if args.suite == 'all' else [args.suite]
    directory = ROOT / 'target' / 'bruno'
    directory.mkdir(parents=True, exist_ok=True)
    output = directory / f'{args.suite}-summary.json'
    output.unlink(missing_ok=True)
    try:
        base_url = live_preflight(args.base_url)
    except ValueError as error:
        print(f'真实环境预检失败：{error}')
        return 1
    summaries = {}
    errors = []
    for suite in selected:
        try:
            summaries[suite] = run_live_suite(suite, base_url)
        except (OSError, ValueError, KeyError, TypeError, StopIteration, subprocess.TimeoutExpired):
            errors.append(suite)
            print(f'{suite}：报告或断言失败；已抑制原始输出。')
    safe = {'suites': summaries, 'incomplete': errors,
            'passed': sum(summary['passed'] for summary in summaries.values())}
    output.write_text(json.dumps(safe, ensure_ascii=False, indent=2) + '\n')
    print(json.dumps(safe, ensure_ascii=False))
    return 0 if not errors and all(summary['ok'] for summary in summaries.values()) else 1


def run_fixture(parser, args, suites):
    selected = list(suites) if args.suite == 'all' else [args.suite]
    directory = ROOT / 'target' / 'bruno'
    directory.mkdir(parents=True, exist_ok=True)
    output = directory / f'{args.suite}-summary.json'
    output.unlink(missing_ok=True)
    env = os.environ.copy()
    env.pop('TEST_DATABASE_URL', None)
    cmd = ['cargo', 'build', '--locked', '--message-format=json']
    examples = {suites[suite][0] for suite in selected}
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
            summaries[suite] = run_suite(suite, executables[suites[suite][0]])
        except (OSError, ValueError, KeyError, TypeError, StopIteration, subprocess.TimeoutExpired):
            errors.append(suite)
            print(f'{suite}：夹具、报告或清理失败；已抑制原始输出。')
    safe = {'suites': summaries, 'incomplete': errors,
            'passed': sum(summary['passed'] for summary in summaries.values())}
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
