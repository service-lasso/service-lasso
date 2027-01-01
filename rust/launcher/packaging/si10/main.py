"""Issue-scoped SI-10 entry point. DO NOT RUN before exact review."""
import argparse
import json
import os
from pathlib import Path
import select
import signal
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
import artifacts
import controller
import setup

MAX_RECEIPT = 16384


def run_worker(source, fixture, root, archive, host, target, build_record):
    read_fd, write_fd = os.pipe2(os.O_CLOEXEC)
    pid = os.fork()
    if pid == 0:
        os.close(read_fd)
        try:
            result = controller.execute(source, fixture, root, archive, host, target, build_record)
        except BaseException:
            result = {'schema':'service-lasso.si10.v1', 'qualified':False,
                      'target':target, 'outcome':'unavailable'}
        try:
            payload = json.dumps(result, sort_keys=True).encode()
            if not payload or len(payload) > MAX_RECEIPT:
                os._exit(1)
            remaining = memoryview(payload)
            while remaining:
                written = os.write(write_fd, remaining)
                if written <= 0:
                    os._exit(1)
                remaining = remaining[written:]
            os.close(write_fd)
            os._exit(0)
        except BaseException:
            os._exit(1)
    os.close(write_fd)
    held = None
    try:
        held = os.pidfd_open(pid)
        deadline = time.monotonic() + 300
        result = bytearray()
        eof = exited = False
        while not (eof and exited):
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError('worker_timeout')
            ready, _, _ = select.select(([read_fd] if not eof else []) + ([held] if not exited else []), [], [], remaining)
            if not ready:
                raise TimeoutError('worker_timeout')
            if read_fd in ready:
                chunk = os.read(read_fd, MAX_RECEIPT + 1 - len(result))
                if chunk:
                    result.extend(chunk)
                    if len(result) > MAX_RECEIPT:
                        raise ValueError('receipt_limit')
                else:
                    eof = True
            if held in ready:
                exited = True
        _, status = os.waitpid(pid, 0)
        pid = None
        if not os.WIFEXITED(status) or os.WEXITSTATUS(status) != 0:
            raise ValueError('worker_failed')
        return json.loads(result)
    finally:
        if pid is not None:
            if held is None:
                os.kill(pid, signal.SIGKILL)
            else:
                signal.pidfd_send_signal(held, signal.SIGKILL)
            os.waitpid(pid, 0)
        if held is not None:
            os.close(held)
        os.close(read_fd)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--source', required=True)
    parser.add_argument('--fixture', required=True)
    parser.add_argument('--artifact-zip', required=True)
    parser.add_argument('--build-record', required=True)
    parser.add_argument('--target', required=True, choices=('linux-x64','linux-arm64'))
    args = parser.parse_args()
    temp = Path(os.environ['RUNNER_TEMP'])
    if not temp.is_absolute() or temp.is_symlink() or not temp.is_dir():
        raise ValueError('runner_temp_unavailable')
    os.umask(0o077)
    root = Path(tempfile.mkdtemp(prefix='si10-generated-', dir=temp))
    pins = artifacts.pins(Path(__file__).with_name('pins.json'))
    host = pins['targets'][args.target]
    archive_path = Path(args.artifact_zip)
    if archive_path.is_symlink() or not archive_path.is_file() or archive_path.stat().st_size > artifacts.MAX_ARCHIVE:
        raise ValueError('artifact_unavailable')
    archive = archive_path.read_bytes()
    build_record = json.loads(Path(args.build_record).read_bytes())
    result = run_worker(Path(args.source), Path(args.fixture), root, archive, host, args.target, build_record)
    if result.get('schema') != 'service-lasso.si10.v1' or result.get('qualified') is not False:
        raise ValueError('receipt_shape')
    run_id = os.environ.get('GITHUB_RUN_ID', '')
    attempt = os.environ.get('GITHUB_RUN_ATTEMPT', '')
    if not run_id.isdecimal() or not attempt.isdecimal() or int(run_id) < 1 or int(attempt) < 1:
        raise ValueError('run_identity_unavailable')
    result.update(runId=run_id, runAttempt=int(attempt))
    print(json.dumps(result, sort_keys=True))
    if result.get('outcome') != 'observed':
        sys.exit(1)


if __name__ == '__main__':
    try:
        main()
    except Exception:
        run_id = os.environ.get('GITHUB_RUN_ID', '')
        attempt = os.environ.get('GITHUB_RUN_ATTEMPT', '')
        print(json.dumps({'schema':'service-lasso.si10.v1', 'qualified':False,
                          'outcome':'unavailable', 'source':setup.REVISION,
                          'runId':run_id if run_id.isdecimal() else 'unavailable',
                          'runAttempt':int(attempt) if attempt.isdecimal() else 'unavailable'}, sort_keys=True))
        sys.exit(1)
