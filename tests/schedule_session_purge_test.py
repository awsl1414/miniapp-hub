import fcntl
import importlib.util
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location(
    'schedule_session_purge', Path(__file__).resolve().parents[1] / 'scripts/schedule_session_purge.py'
)
if SPEC is None or SPEC.loader is None:
    raise RuntimeError('未找到会话清理调度脚本')
SCHEDULER = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(SCHEDULER)


class ScheduleTests(unittest.TestCase):
    def test_existing_lock_does_not_start_competing_child(self):
        with tempfile.TemporaryDirectory() as directory:
            lock_path = Path(directory) / 'purge.lock'
            with lock_path.open('w') as lock, patch.object(SCHEDULER.subprocess, 'Popen') as popen:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                self.assertEqual(SCHEDULER.serve('/test/binary', lock_path, max_ticks=1), 1)
                popen.assert_not_called()

    def test_timeout_is_killed_and_missed_ticks_are_not_replayed(self):
        with tempfile.TemporaryDirectory() as directory:
            lock_path = Path(directory) / 'purge.lock'
            with (
                patch.object(SCHEDULER.time, 'monotonic', side_effect=[0, 0, 10, 46, 46, 50, 52]),
                patch.object(SCHEDULER.time, 'sleep') as wait,
                patch.object(SCHEDULER.subprocess, 'Popen') as popen,
            ):
                child = popen.return_value.__enter__.return_value
                child.poll.side_effect = [None, 0]
                child.wait.side_effect = [subprocess.TimeoutExpired('/test/binary', 30), -9, 0]
                self.assertEqual(SCHEDULER.serve('/test/binary', lock_path, interval=10, budget=30, max_ticks=2), 0)
                self.assertEqual([call.args[0] for call in wait.call_args_list], [10, 4])
                self.assertEqual([call.args[0] for call in popen.call_args_list], [['/test/binary', 'task', 'purge_miniapp_sessions']] * 2)
                self.assertTrue(all(len(call.kwargs['pass_fds']) == 1 for call in popen.call_args_list))
                child.kill.assert_called_once()


if __name__ == '__main__':
    unittest.main()
