#!/usr/bin/env python3
import fcntl
import math
import signal
import subprocess
import sys
import time
from pathlib import Path


def serve(binary, lock_path, *, interval=900, budget=60, max_ticks=None):
    try:
        with open(lock_path, 'a', encoding='utf-8') as lock:
            return schedule(binary, lock, interval, budget, max_ticks)
    except OSError:
        print('会话清理调度：无法获取锁或启动任务', file=sys.stderr)
        return 1


def schedule(binary, lock, interval, budget, max_ticks):
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        print('会话清理调度已在运行', file=sys.stderr)
        return 1
    # 重启先等待完整周期；任务耗时跨过的 tick 不补跑。
    next_tick = time.monotonic() + interval
    ticks = 0
    while max_ticks is None or ticks < max_ticks:
        time.sleep(max(0, next_tick - time.monotonic()))
        started = time.monotonic()
        # 即使监管进程意外退出，仍在运行的任务也要保留同一把锁。
        with subprocess.Popen(
            [binary, 'task', 'purge_miniapp_sessions'], pass_fds=(lock.fileno(),)
        ) as child:
            try:
                if child.wait(timeout=budget) != 0:
                    print('会话清理调度：任务失败', file=sys.stderr, flush=True)
            except subprocess.TimeoutExpired:
                print('会话清理调度：任务超时', file=sys.stderr, flush=True)
            finally:
                if child.poll() is None:
                    child.kill()
                    child.wait()
        ticks += 1
        elapsed = time.monotonic() - next_tick
        next_tick = max(
            next_tick + (max(0, math.floor(elapsed / interval)) + 1) * interval,
            started + interval,
        )
    return 0


def main():
    if len(sys.argv) != 3 or not all(Path(value).is_absolute() for value in sys.argv[1:]):
        print('用法：python3 schedule_session_purge.py <二进制绝对路径> <锁文件绝对路径>', file=sys.stderr)
        return 2

    def stop(_signum, _frame):
        raise KeyboardInterrupt

    signal.signal(signal.SIGTERM, stop)
    try:
        return serve(*sys.argv[1:])
    except KeyboardInterrupt:
        return 130


if __name__ == '__main__':
    raise SystemExit(main())
