#!/usr/bin/env python3
"""以缺依赖的配置启动一次真实实例，核对 `capability_skipped` 与能力发现同时反映缺口。

这条检查覆盖两个只有真实进程才能验证的环节：

* 启动装配把「缺依赖」记成 `warn` 级 `capability_skipped`，并带上域与原因闭集字面量；
* `GET /platform/capabilities` 用的是同一份装配结果，缺的域在响应里同样缺失。

合成应用 `synth` 只登记微信秘密、不声明 `stable_token`、不配回调与私有存储，因此
文本审核、图片审核、客服、手机号、头像与文件六个域都应跳过，只有默认开启且内容
自足的资料隐私留装配结果里。夹具不做兼容：这六个域是当前依赖规则的完整跳过集合，
规则变了这里必须一起改。

需要一个独享的回环 PostgreSQL（`TEST_DATABASE_URL`），因为实例要跑真实迁移。回环库的
角色按 `tests/common/db.rs` 的护栏没有 `public` 的建表权限，所以本脚本先建一个本轮
专属 schema 并通过 `search_path` 指向它，结束时删除。

用法：

    export TEST_DATABASE_URL="$(bash <一次性回环库脚本> | tail -n1)"
    python3 -B tests/bruno/test_capability_skipped.py

依赖 `psql`（建/删 schema）与 `cargo`（构建 CLI）。
"""

import json
import os
import re
import shutil
import socket
import subprocess
import tempfile
import time
import unittest
import urllib.parse
import urllib.request
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]
CLI = ROOT / 'target' / 'debug' / 'miniapp_hub-cli'
APP_KEY = 'synth'
SKIPPED = {
    'content_safety.text': 'missing_stable_token',
    'content_safety.media': 'missing_stable_token',
    'customer_service': 'missing_callback',
    'profile.phone': 'missing_stable_token',
    'profile.avatar': 'missing_stable_token',
    'files': 'missing_private_files',
}
# 只有这几个域会进 `capabilities`；能从响应读到本身也说明应用已启用。
GATES = ('profile_privacy', 'phone_verification', 'profile_avatar', 'private_files')


def free_port():
    with socket.socket() as probe:
        probe.bind(('127.0.0.1', 0))
        return probe.getsockname()[1]


def psql(url, statement):
    """在一次性回环库里执行一条语句；角色凭据从 URL 取，不从环境猜。"""
    executable = shutil.which('psql')
    if executable is None:
        raise RuntimeError('缺少 psql：本检查要建本轮专属 schema')
    parsed = urllib.parse.urlsplit(url)
    if not parsed.hostname or not parsed.path:
        raise RuntimeError('TEST_DATABASE_URL 必须是带库名的 PostgreSQL URL')
    command = [executable, '-X', '-q', '-v', 'ON_ERROR_STOP=1',
               '-h', parsed.hostname, '-p', str(parsed.port or 5432),
               '-U', urllib.parse.unquote(parsed.username or ''),
               '-d', parsed.path.lstrip('/'), '-c', statement]
    env = {**os.environ, 'PGPASSWORD': urllib.parse.unquote(parsed.password or '')}
    done = subprocess.run(command, env=env, capture_output=True, text=True, check=False)
    if done.returncode != 0:
        raise RuntimeError(f'psql 执行失败：{done.stderr.strip()}')


def config_for(url, schema, port, secret):
    """从测试配置派生本轮配置：只改数据库、端口、日志格式与应用清单。"""
    settings = yaml.safe_load((ROOT / 'config' / 'test.yaml').read_text(encoding='utf-8'))
    settings['logger'] = {'enable': True, 'level': 'info', 'format': 'compact'}
    separator = '&' if '?' in url else '?'
    settings['database']['uri'] = (
        f'{url}{separator}options=-csearch_path%3D{urllib.parse.quote(schema)}'
    )
    settings['database']['auto_migrate'] = True
    settings['server'].update(port=port, binding='127.0.0.1', host=f'http://127.0.0.1:{port}')
    settings['settings'] = {
        'telemetry': {'otlp_traces_endpoint': ''},
        'platform': {'apps': [{
            'key': APP_KEY,
            'id': 'a0000000-0000-4000-8000-0000000000aa',
            'enabled': True,
            # 不写 stable_token、不配 callback：依赖缺口才是本检查的被测对象。
            'wechat': {'app_id': 'wx-synth', 'secret_env': secret},
            # 隐私声明只覆盖昵称：手机号与头像被跳过时不得逼部署方声明用不上的用途。
            'platform': {'profile': {'privacy': {
                'version': 'v1',
                'purposes': [{'id': 'nickname', 'description': '昵称', 'dataTypes': ['nickname']}],
            }}},
        }]},
    }
    return settings


def build_cli():
    if CLI.is_file():
        return
    done = subprocess.run(['cargo', 'build', '--locked', '--bin', CLI.name.rsplit('-', 1)[0].replace('_', '-')],
                          cwd=ROOT, capture_output=True, text=True, check=False)
    if done.returncode != 0 or not CLI.is_file():
        raise RuntimeError('无法构建 miniapp_hub-cli')


class CapabilitySkippedTest(unittest.TestCase):
    def test_skipped_domains_are_logged_and_absent_from_discovery(self):
        url = os.environ.get('TEST_DATABASE_URL')
        if not url:
            self.skipTest('需要 TEST_DATABASE_URL：本检查会跑真实迁移')
        build_cli()
        schema = f'capability_check_{os.getpid()}'
        port, secret = free_port(), 'SYNTH_WECHAT_SECRET'
        psql(url, f'CREATE SCHEMA {schema}')
        process = None
        try:
            with tempfile.TemporaryDirectory(prefix='capability-') as folder:
                Path(folder, 'test.yaml').write_text(
                    yaml.safe_dump(config_for(url, schema, port, secret), allow_unicode=True),
                    encoding='utf-8')
                log_path = Path(folder, 'app.log')
                with log_path.open('w', encoding='utf-8') as log:
                    process = subprocess.Popen(
                        [str(CLI), 'start', '-e', 'test', '-p', str(port), '-b', '127.0.0.1', '-n'],
                        cwd=ROOT, stdout=log, stderr=subprocess.STDOUT,
                        env={**os.environ, 'LOCO_CONFIG_FOLDER': folder, secret: 'synthetic-secret'},
                    )
                    self.wait_healthy(port, log)
                    # 迁移与装配都在健康探针可用之前完成；日志落盘后一次读完即可。
                    lines = log_path.read_text(encoding='utf-8')
                    capabilities = self.capabilities(port)
        finally:
            if process is not None:
                process.terminate()
                try:
                    process.wait(timeout=30)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()
            psql(url, f'DROP SCHEMA IF EXISTS {schema} CASCADE')

        lines = re.sub(r'\x1b\[[0-9;]*m', '', lines)
        skipped = dict(re.findall(r'capability_skipped.*?domain="([^"]+)" reason="([^"]+)"', lines))
        self.assertEqual(skipped, SKIPPED)
        self.assertIn('app_assembled', lines)
        self.assertNotIn('ERROR', lines)
        self.assertEqual(capabilities['app'], APP_KEY)
        self.assertEqual(capabilities['capabilities'], ['profile_privacy'])
        self.assertEqual([gate for gate in GATES if gate in capabilities['capabilities']],
                         ['profile_privacy'])

    def wait_healthy(self, port, log):
        deadline = time.monotonic() + 120
        while time.monotonic() < deadline:
            log.flush()
            try:
                with urllib.request.urlopen(
                        f'http://127.0.0.1:{port}/_health', timeout=2) as response:
                    if json.loads(response.read(4096)) == {'ok': True}:
                        return
            except OSError:
                time.sleep(0.5)
        raise AssertionError('实例未在 120 秒内就绪')

    def capabilities(self, port):
        with urllib.request.urlopen(
                f'http://127.0.0.1:{port}/api/v1/apps/{APP_KEY}/platform/capabilities',
                timeout=5) as response:
            self.assertEqual(response.status, 200)
            return json.loads(response.read(8192))


if __name__ == '__main__':
    unittest.main()
