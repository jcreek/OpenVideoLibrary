#!/usr/bin/env python3
"""Measure authenticated progress writes during initial scans in disposable data."""
import argparse
import datetime
from contextlib import closing
import hashlib
import http.client
import json
import os
import platform
from pathlib import Path
import secrets
import statistics
import signal
import socket
import sqlite3
import subprocess
import tempfile
import time


def request(port, path, method='GET', data=None, token=None, timeout=10):
    headers = {'Content-Type': 'application/json', 'X-OVL-Request': '1'}
    if token:
        headers['Authorization'] = 'Bearer ' + token
    with_socket = http.client.HTTPConnection('127.0.0.1', port, timeout=timeout)
    try:
        with_socket.request(method, '/api/v1/' + path, json.dumps(data) if data is not None else None, headers)
        response = with_socket.getresponse()
        return response.status, json.loads(response.read())
    finally:
        with_socket.close()


def require(reply, expected=200):
    status, data = reply
    if status != expected:
        raise RuntimeError(f'expected HTTP {expected}, got {status}')
    return data



def proc_usage(pid):
    stat = Path(f'/proc/{pid}/stat').read_text().rsplit(')', 1)[1].split()
    return {'cpu_seconds': (int(stat[11]) + int(stat[12])) / os.sysconf('SC_CLK_TCK'),
            'rss_bytes': int(stat[21]) * os.sysconf('SC_PAGE_SIZE')}


def summarize(rows):
    values = sorted(r['ms'] for r in rows if r['bracketed'] and r['outcome'] == 'ok')
    return {
        'attempted': len(rows), 'bracketed_successes': len(values),
        'errors': sum(r['outcome'] != 'ok' for r in rows),
        'at_or_over_10s': sum(r['ms'] >= 10000 for r in rows),
        'p50_ms': statistics.median(values) if values else None,
        'p95_ms': values[(95 * len(values) + 99) // 100 - 1] if values else None,
        'max_ms': max(values, default=None),
    }

def arm(port, token, item, count, scanning, sequence, pid):
    rows = []
    initial = proc_usage(pid)
    peak = initial['rss_bytes']
    for _ in range(count):
        before = require(request(port, 'scan', token=token))['running']
        if before != scanning:
            break
        sequence += 1
        start = time.monotonic()
        try:
            status, data = request(port, f'items/{item}/progress', 'PUT', {
                'Position': sequence % 90, 'Watched': False, 'Client': 'scan-benchmark', 'Sequence': sequence,
            }, token)
            outcome = 'ok' if status == 200 and data.get('applied') is True else str(status)
        except (OSError, http.client.HTTPException, ValueError) as error:
            outcome = type(error).__name__
        elapsed = round((time.monotonic() - start) * 1000, 3)
        after = require(request(port, 'scan', token=token))['running']
        rows.append({'ms': elapsed, 'outcome': outcome, 'bracketed': after == scanning})
        peak = max(peak, proc_usage(pid)['rss_bytes'])
        time.sleep(.1)
    return {'rows': rows, **summarize(rows), 'server_peak_sampled_rss_bytes': peak,
            'server_cpu_seconds': round(proc_usage(pid)['cpu_seconds'] - initial['cpu_seconds'], 3)}, sequence


def trial(binary, work, fixture, count):
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        port = sock.getsockname()[1]
    web = work / 'web'
    web.mkdir(parents=True)
    marker = secrets.token_hex(16)
    (web / 'ready.txt').write_text(marker)
    env = {**os.environ, 'OVL_WEB': str(web), 'OVL_DATA': str(work / 'data'), 'OVL_LISTEN': f'127.0.0.1:{port}',
           'OVL_ACCELERATOR': 'cpu', 'OVL_SCAN_INTERVAL': '24h', 'OVL_WATCH': 'false', 'RUST_LOG': 'warn'}
    with tempfile.TemporaryFile() as log:
        server = subprocess.Popen([str(binary)], env=env, stdout=log, stderr=log)
        try:
            limit = time.monotonic() + 15
            while True:
                try:
                    with closing(http.client.HTTPConnection('127.0.0.1', port, timeout=.5)) as connection:
                        connection.request('GET', '/ready.txt')
                        response = connection.getresponse()
                        if response.status != 200 or response.read(len(marker) + 1) != marker.encode():
                            raise RuntimeError('listener did not serve the isolated readiness marker')
                    break
                except OSError:
                    if time.monotonic() >= limit or server.poll() is not None:
                        raise RuntimeError('isolated server did not start')
                    time.sleep(.05)
            credentials = {'Name': 'bench', 'Password': secrets.token_urlsafe(24)}
            require(request(port, 'setup', 'POST', credentials), 201)
            token = require(request(port, 'login', 'POST', credentials))['token']
            def add(name, root):
                require(request(port, 'libraries', 'POST',
                                {'Name': name, 'Path': str(root), 'Kind': 'movie'}, token), 201)
            def wait_scan(deadline):
                while require(request(port, 'scan', token=token))['running']:
                    if time.monotonic() > deadline:
                        raise TimeoutError('scan did not complete')
                    time.sleep(.1)
            add('Progress fixture', fixture / 'target')
            require(request(port, 'scan', 'POST', token=token), 202)
            wait_scan(time.monotonic() + 30)
            items = require(request(port, 'items', token=token))
            if len(items) != 1:
                raise RuntimeError('expected one indexed target')
            item = items[0]['id']
            idle, sequence = arm(port, token, item, count, False, 0, server.pid)
            add('Scan fixture', fixture / 'scan')
            started = time.monotonic()
            require(request(port, 'scan', 'POST', token=token), 202)
            busy, _ = arm(port, token, item, count, True, sequence, server.pid)
            wait_scan(started + 600)
            db_uri = (work / 'data' / 'library.db').as_uri() + '?mode=ro'
            with closing(sqlite3.connect(db_uri, uri=True)) as database:
                indexed = database.execute('SELECT count(*) FROM media_files').fetchone()[0]
            if indexed != 10001:
                raise RuntimeError('initial scan did not index exactly 10,001 items')
            return {'idle': idle, 'scan': busy, 'scan_completion_observed_seconds': time.monotonic() - started}
        finally:
            if server.poll() is None:
                server.send_signal(signal.SIGTERM)
            try:
                server.wait(timeout=15)
            except subprocess.TimeoutExpired:
                server.kill()
                server.wait()
                raise
            if server.returncode != 0:
                raise RuntimeError(f'isolated server exited {server.returncode}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    rows = []
    with tempfile.TemporaryDirectory(prefix='ovl-progress-scan-') as tmp:
        root = Path(tmp)
        fixture = root / 'fixture'
        target, scan = fixture / 'target', fixture / 'scan'
        target.mkdir(parents=True)
        scan.mkdir()
        sample = target / 'Progress target.mp4'
        subprocess.run(['ffmpeg', '-nostdin', '-v', 'error', '-f', 'lavfi', '-i', 'color=size=160x90',
                        '-t', '2', '-c:v', 'mpeg4', str(sample)], check=True, timeout=30)
        for shard in range(100):
            directory = scan / f'{shard:03}'
            directory.mkdir()
            for index in range(100):
                os.link(sample, directory / f'Movie {shard:03}-{index:03}.mp4')
        sample.chmod(0o444)
        fixture_sha256 = hashlib.sha256(sample.read_bytes()).hexdigest()
        for repeat in range(3):
            rows.append(trial(binary, root / f'trial-{repeat}', fixture, 150))
            print(f'Trial {repeat + 1}/3 finished', flush=True)
    args.output.write_text(json.dumps({
        'utc': datetime.datetime.now(datetime.timezone.utc).isoformat(),
        'host': f'{platform.system()} {platform.release()} {platform.machine()}',
        'cpu_count': os.cpu_count(),
        'cpu_model': next((line.split(':', 1)[1].strip() for line in Path('/proc/cpuinfo').read_text().splitlines()
                           if line.startswith('model name')), 'unknown'),
        'memory_total': Path('/proc/meminfo').read_text().splitlines()[0].split(':', 1)[1].strip(),
        'server_version': json.loads(subprocess.check_output([str(binary), '--version-json'], timeout=10)),
        'fixture_sha256': fixture_sha256,
        'ffmpeg_version': subprocess.check_output(['ffmpeg', '-version'], text=True).splitlines()[0],
        'binary_sha256': hashlib.sha256(binary.read_bytes()).hexdigest(),
        'harness_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        'workload': '3 fresh DBs; idle first then initial 10k local hard-link scan; single writer; 100ms think time',
        'socket_operation_timeout_seconds': 10,
        'trials': rows,
    }, indent=2) + '\n')


if __name__ == '__main__':
    main()
