"""Exercise installed Linux terminal update handoffs on disposable Actions runners."""
import argparse
import contextlib
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import uuid

from build_support import ROOT, sha256, write_json


APP = Path('/opt/clash-of-rust')
CLI = APP/'cor'
REPORT = ROOT/'target/linux-report'


def invoke(command, **kwargs):
    result = subprocess.run(list(map(str, command)), timeout=120,
                            text=True, capture_output=True, **kwargs)
    if result.returncode:
        print((result.stdout+result.stderr)[-8000:], file=sys.stderr, flush=True)
    result.check_returncode()
    return result


def wait_for(probe, description, timeout=45):
    deadline = time.monotonic()+timeout
    while time.monotonic() < deadline:
        value = probe()
        if value:
            return value
        time.sleep(.1)
    raise TimeoutError(description)


def cli(data, *arguments):
    result = invoke([CLI, '--data-dir', data, '--resources', APP/'resources',
                     '--json', *arguments], stdin=subprocess.DEVNULL)
    return json.loads(result.stdout)['data']


def endpoint(data):
    path = data/'control.json'
    return json.loads(path.read_text()) if path.exists() else None


def stage(package, data, running, user_service=None, start_after_install=None, *, arch_version=None):
    directory = Path(tempfile.mkdtemp(prefix='clash-of-rust-update-'))
    staged = directory/(package.name if arch_version else 'package.deb')
    shutil.copy2(package, staged)
    shutil.copy2(CLI, directory/'update-helper')
    settings = json.loads((data/'settings.json').read_text())
    settings_bytes = json.dumps(settings, ensure_ascii=False, separators=(',', ':')).encode()
    version = arch_version or invoke(['dpkg-deb', '-f', package, 'Version']).stdout.strip()
    plan = {
        'package': str(staged), 'executable': str(APP/'clash-of-rust'),
        'sha256': sha256(staged), 'version': version, 'parent': endpoint(data)['pid'],
        'restart': False, 'require_commit': True, 'data_dir': str(data),
        'terminal': {
            'executable': str(CLI), 'resources': str(APP/'resources'),
            'running': running, 'settings_sha256': hashlib.sha256(settings_bytes).hexdigest(),
        },
    }
    if user_service is not None:
        plan['terminal']['user_service'] = user_service
    if start_after_install is not None:
        plan['terminal']['start_after_install'] = start_after_install
    write_json(directory/'plan.json', plan)
    write_json(data/'update-install.json', {
        'version': version, 'state': 'preparing', 'message': 'CI terminal installation',
        'error': False, 'updated_at': int(time.time()), 'directory': str(directory),
    })
    return directory


def run_helper(directory, data):
    result = subprocess.run([str(directory/'update-helper'), '--install-update-terminal', str(directory)],
                            stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=180)
    status = cli(data, 'update', 'status')
    if result.returncode != 0 or status['state'] not in ('failed', 'succeeded'):
        raise AssertionError(f'Installer did not record a terminal result: {status}: {result.stderr[-2000:]}')
    return status


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def stage_test_driver(directory):
    for name in ('test-cli-update.py', 'build_support.py', 'linux_guest_environment.py'):
        target = directory/name
        shutil.copy2(Path(__file__).with_name(name), target)
        target.chmod(0o644)
    return directory/'test-cli-update.py'


def phase_environment(user, uid, home):
    environment = {
        'PATH': '/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin',
        'HOME': str(home), 'USER': user, 'LOGNAME': user,
        'XDG_CONFIG_HOME': str(home/'.config'), 'XDG_DATA_HOME': str(home/'.local/share'),
        'XDG_CACHE_HOME': str(home/'.cache'), 'XDG_STATE_HOME': str(home/'.local/state'),
        'XDG_RUNTIME_DIR': f'/run/user/{uid}',
        'DBUS_SESSION_BUS_ADDRESS': f'unix:path=/run/user/{uid}/bus',
        'PYTHONDONTWRITEBYTECODE': '1',
    }
    for key in ('LD_LIBRARY_PATH', 'SYSTEMROOT', 'GITHUB_ACTIONS', 'COR_LINUX_GUEST'):
        if key in os.environ:
            environment[key] = os.environ[key]
    return environment


def exercise_read_only(report):
    data = report/'uninitialized'
    for arguments in (('node', 'list'), ('connection', 'list'), ('service', 'status')):
        value = cli(data, *arguments)
        require(not data.exists(), f'Read-only query created its data directory: {arguments}')
        if arguments[0] != 'service':
            require(value['offline'] and value['items'] == [], 'Offline query invented live results')
    for arguments in (('node', 'select'), ('node', 'select', 'PROXY'),
                      ('connection', 'show', 'missing'),
                      ('connection', 'list', '--watch')):
        result = subprocess.run([str(CLI), '--data-dir', str(data), *arguments],
                                stdin=subprocess.DEVNULL, text=True, capture_output=True, timeout=15)
        require(result.returncode != 0, f'Noninteractive or offline operation succeeded: {arguments}')
        require(not data.exists(), f'Rejected operation started a backend: {arguments}')


def exercise_picker(data):
    import pty
    import select

    group = '默认策略'
    for answer, expected in ((b'DIRECT\n1\n', 0), (b'q\n', 1), (None, 130)):
        master, slave = pty.openpty()
        child = subprocess.Popen([str(CLI), '--lang=zh-CN', '--data-dir', str(data),
                                  'node', 'select', group],
                                 stdin=slave, stdout=slave, stderr=slave, start_new_session=True)
        os.close(slave)
        try:
            output = bytearray()
            deadline = time.monotonic()+20
            while '输入编号'.encode() not in output:
                require(time.monotonic() < deadline and child.poll() is None,
                        'Interactive node selection did not prompt')
                if select.select([master], [], [], .1)[0]:
                    output.extend(os.read(master, 8192))
            if answer is None:
                child.send_signal(signal.SIGINT)
            else:
                os.write(master, answer)
            require(child.wait(timeout=15) == expected, 'Interactive selection returned the wrong exit code')
            members = cli(data, 'node', 'list', group)['items']
            require([row['name'] for row in members if row['selected']] == ['DIRECT'],
                    'Selection, cancellation or Ctrl+C changed the wrong node')
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=5)
            os.close(master)


def exercise(package, report, phase):
    report.mkdir(parents=True, exist_ok=True)
    exercise_read_only(report)
    data = report/'profile'
    data.mkdir(mode=0o700, exist_ok=True)
    environment = dict(os.environ)
    for key in ('DISPLAY', 'WAYLAND_DISPLAY', 'WAYLAND_SOCKET', 'DBUS_SESSION_BUS_ADDRESS'):
        environment.pop(key, None)
    with (report/f'{phase}-daemon.log').open('w') as log:
        daemon = subprocess.Popen(
            [CLI, '--data-dir', data, '--resources', APP/'resources', 'run', '--no-core', '--quiet'],
            env=environment, stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT,
            start_new_session=True)
        directories = []
        checks = {}
        try:
            wait_for(lambda: endpoint(data), 'Isolated update daemon did not start')
            original_endpoint = endpoint(data)
            before = (data/'settings.json').read_bytes()
            nodes = cli(data, 'node', 'list')
            connections = cli(data, 'connection', 'list')
            require(nodes['offline'] and connections['offline'], 'Stopped core was reported live')
            require(not cli(data, 'status')['running'], 'Read-only queries started a stopped core')
            require(endpoint(data) == original_endpoint, 'Read-only queries replaced the backend')
            require((data/'settings.json').read_bytes() == before, 'Read-only queries changed settings')
            checks['read_only_queries_do_not_initialize_or_start'] = True
            cli(data, 'config', 'set', 'update_prereleases', 'true')
            original = endpoint(data)['pid']
            if phase == 'denied':
                invoke(['/usr/bin/sudo', '-n', '-v'])
                directory = stage(package, data, False)
                directories.append(directory)
                status = run_helper(directory, data)
                require(status['state'] == 'failed' and status['error'],
                        f'Denied sudo was reported as {status["state"]}: {status["message"]}')
                require('未获得安装授权' in status['message'],
                        f'Noninteractive sudo denial was not diagnosed: {status["message"]}')
                require(endpoint(data)['pid'] == original, 'Authorization denial stopped the daemon')
                require(cli(data, 'config', 'get', 'update_prereleases')['update_prereleases'],
                        'Authorization denial changed the update channel')
                checks['noninteractive_authorization_denial_keeps_daemon'] = True
            else:
                for running in (False, True):
                    if running:
                        cli(data, 'proxy', 'off')
                        cli(data, 'start')
                    directory = stage(package, data, running, start_after_install=True)
                    directories.append(directory)
                    payload = directory/'package.deb'
                    payload.write_bytes(b'not a Debian archive\n')
                    plan = json.loads((directory/'plan.json').read_text())
                    plan['sha256'] = sha256(payload)
                    write_json(directory/'plan.json', plan)
                    status = run_helper(directory, data)
                    require(status['state'] == 'failed' and status['error'], 'Invalid DEB was reported successful')
                    require('DEB 安装失败' in status['message'], 'dpkg failure detail was lost')
                    require('已恢复更新前' in status['message'], 'Failed installation did not recover')
                    require(cli(data, 'status')['running'] == running, 'Recovery changed the core running state')
                    require(cli(data, 'config', 'get', 'update_prereleases')['update_prereleases'],
                            'Recovery lost the prerelease setting')
                    checks[f'dpkg_failure_recovers_{"core" if running else "daemon_only"}'] = True
                for running in (False, True):
                    if running:
                        cli(data, 'start')
                    else:
                        cli(data, 'stop')
                        cli(data, 'config', 'get', 'update_prereleases')
                    original = endpoint(data)['pid']
                    directory = stage(package, data, running, start_after_install=False)
                    directories.append(directory)
                    original_settings = (data/'settings.json').read_bytes()
                    original_binary = sha256(CLI)
                    status = run_helper(directory, data)
                    require(status['state'] == 'succeeded' and not status['error'],
                            'Valid DEB installation failed')
                    require(endpoint(data)['pid'] != original, 'Successful update reused the old daemon')
                    require(cli(data, 'status')['running'] == running,
                            'Successful update changed the core running state')
                    require((data/'settings.json').read_bytes() == original_settings,
                            'Successful update changed settings')
                    require(sha256(CLI) == original_binary,
                            'Reinstall did not preserve the verified CLI bytes')
                    require(not directory.exists(), 'Successful helper did not clean its temporary directory')
                    checks[f'real_deb_install_restores_{"core" if running else "daemon_only"}'] = True
                cli(data, 'stop')
                cli(data, 'config', 'get', 'update_prereleases')
                directory = stage(package, data, False, start_after_install=True)
                directories.append(directory)
                status = run_helper(directory, data)
                require(status['state'] == 'succeeded' and not status['error'],
                        'Install with automatic startup failed')
                require(cli(data, 'status')['running'],
                        'Successful install did not automatically start the previously stopped core')
                require('后台和内核已启动' in status['message'],
                        'Successful startup was not reported')
                checks['successful_install_starts_previously_stopped_core'] = True
                exercise_picker(data)
                checks['terminal_picker_search_cancel_and_interrupt'] = True
            write_json(report/f'{phase}-result.json', {'status': 'passed', 'checks': checks})
        except Exception as error:
            write_json(report/f'{phase}-result.json',
                       {'status': 'failed', 'checks': checks, 'error': str(error)})
            raise
        finally:
            with contextlib.suppress(Exception):
                cli(data, 'stop')
            with contextlib.suppress(ProcessLookupError):
                os.killpg(daemon.pid, signal.SIGTERM)
            try:
                daemon.wait(timeout=10)
            except subprocess.TimeoutExpired:
                os.killpg(daemon.pid, signal.SIGKILL)
                daemon.wait(timeout=5)
            for directory in directories:
                shutil.rmtree(directory, ignore_errors=True)


def exercise_service(package, report):
    report.mkdir(parents=True, exist_ok=True)
    data = report/'profile'
    data.mkdir(mode=0o700, exist_ok=True)
    service = 'clash-of-rust-cli.service'
    unit = Path.home()/'.config/systemd/user'/service
    directories = []
    checks = {}
    try:
        cli(data, 'config', 'set', 'update_prereleases', 'true')
        cli(data, 'proxy', 'off')
        cli(data, 'service', 'install', '--yes')
        service_status = cli(data, 'service', 'status')
        require(service_status['installed'] and service_status['enabled']
                and service_status['active'] is False,
                'Installed but inactive service was not distinguished')
        original_unit = unit.read_bytes()
        for managed in (False, True):
            cli(data, 'start')
            original = endpoint(data)['pid']
            service_status = cli(data, 'service', 'status')
            require(service_status['ownership'] == ('service' if managed else 'detached'),
                    'Service status did not distinguish detached ownership')
            require(service_status['owner_pid'] == original, 'Service status returned a stale owner')
            if managed:
                require(int(invoke(['systemctl', '--user', 'show', service, '-p', 'MainPID', '--value'])
                            .stdout.strip()) == original, 'The previous update did not restore service ownership')
                require(service in Path(f'/proc/{original}/cgroup').read_text(),
                        'The daemon is outside its systemd service')
            else:
                require(int(invoke(['systemctl', '--user', 'show', service, '-p', 'MainPID', '--value'])
                            .stdout.strip()) == 0, 'The detached scenario unexpectedly started the service')
            recovery = {
                'unit_file': str(unit), 'unit_sha256': sha256(unit),
                'enabled': 'enabled', 'tun_authorization': False,
            }
            original_settings = (data/'settings.json').read_bytes()
            directory = stage(package, data, True, user_service=recovery)
            directories.append(directory)
            status = run_helper(directory, data)
            require(status['state'] == 'succeeded' and not status['error'],
                    'Service-managed update failed: '+status['message'])
            current = endpoint(data)['pid']
            require(current != original, 'Update left the old service process running')
            require(current == int(invoke(['systemctl', '--user', 'show', service, '-p', 'MainPID', '--value'])
                                   .stdout.strip()), 'Updated daemon is outside the original service')
            service_status = cli(data, 'service', 'status')
            require(service_status['active'] and service_status['ownership'] == 'service'
                    and service_status['main_pid'] == current,
                    'Updated service status does not match the actual process')
            require(cli(data, 'status')['running'], 'Updated service did not restore the core')
            require(unit.read_bytes() == original_unit, 'Update rewrote the login service')
            require(invoke(['systemctl', '--user', 'is-enabled', service]).stdout.strip() == 'enabled',
                    'Update disabled the login service')
            require((data/'settings.json').read_bytes() == original_settings,
                    'Service recovery changed settings')
            checks['service_restore' if managed else 'enabled_service_adopts_detached_daemon'] = True
        cli(data, 'stop')
        cli(data, 'config', 'get', 'update_prereleases')
        directory = stage(package, data, False, user_service=recovery, start_after_install=True)
        directories.append(directory)
        status = run_helper(directory, data)
        service_status = cli(data, 'service', 'status')
        require(status['state'] == 'succeeded' and not status['error']
                and cli(data, 'status')['running'],
                'Automatic startup did not recover the core')
        require(service_status['active'] and service_status['ownership'] == 'service'
                and service_status['main_pid'] == endpoint(data)['pid'],
                'Automatic startup bypassed the matching enabled service')
        require(unit.read_bytes() == original_unit, 'Automatic startup rewrote the login service')
        checks['stopped_core_auto_starts_in_original_service'] = True
        write_json(report/'service-result.json', {'status': 'passed', 'checks': checks})
    except Exception as error:
        write_json(report/'service-result.json', {'status': 'failed', 'checks': checks, 'error': str(error)})
        raise
    finally:
        subprocess.run(['systemctl', '--user', 'stop', service], capture_output=True, timeout=50)
        with contextlib.suppress(Exception):
            cli(data, 'service', 'remove', '--yes')
        with contextlib.suppress(ProcessLookupError, TypeError):
            current = endpoint(data)
            if current:
                os.kill(current['pid'], signal.SIGTERM)
        for directory in directories:
            shutil.rmtree(directory, ignore_errors=True)


def exercise_arch(package, version, report):
    require(os.geteuid() != 0, 'Arch update must be tested as an ordinary user')
    report.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='cor-arch-update-') as temporary:
        data = Path(temporary)/'profile'
        log_path = report/'arch-update-daemon.log'
        with log_path.open('w') as log:
            daemon = subprocess.Popen(
                [CLI, '--data-dir', data, '--resources', APP/'resources', 'run', '--no-core', '--quiet'],
                stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
            directory = None
            try:
                original = wait_for(lambda: endpoint(data), 'Arch update daemon did not start')['pid']
                cli(data, 'config', 'set', 'update_prereleases', 'true')
                settings = (data/'settings.json').read_bytes()
                directory = stage(package, data, False, arch_version=version)
                result = run_helper(directory, data)
                require(result['state'] == 'succeeded' and not result['error'],
                        'Arch terminal handoff failed: '+result['message'])
                require(endpoint(data)['pid'] != original, 'Arch update did not restore the daemon')
                require(not cli(data, 'status')['running'], 'Arch update started the stopped core')
                require((data/'settings.json').read_bytes() == settings, 'Arch update changed settings')
                write_json(report/'arch-update.json', {'status': 'passed', 'version': version})
            finally:
                current = endpoint(data)
                if current:
                    with contextlib.suppress(ProcessLookupError):
                        os.kill(current['pid'], signal.SIGTERM)
                if daemon.poll() is None:
                    daemon.terminate()
                daemon.wait(timeout=30)
                if directory:
                    with contextlib.suppress(FileNotFoundError):
                        shutil.rmtree(directory)


def default_data():
    return Path.home()/'.local/share/clashofrust'


ACCOUNT_DIRECTORIES = ('XDG_CONFIG_HOME', 'XDG_DATA_HOME', 'XDG_CACHE_HOME', 'XDG_STATE_HOME',
                       'XDG_RUNTIME_DIR', 'DBUS_SESSION_BUS_ADDRESS')


def startup_files(user):
    config = Path.home()/'.config'
    return {'linger': Path('/var/lib/systemd/linger')/user,
            'service': config/'systemd/user/clash-of-rust-cli.service',
            'desktop': config/'autostart/clash-of-rust.desktop',
            'record': default_data()/'autostart.json'}


def enable_boot(user):
    data = default_data()
    data.mkdir(parents=True, mode=0o700, exist_ok=True)
    # systemd passes /etc/environment on, where GitHub's image sets the runner's own directories.
    override = Path.home()/'.config/environment.d/zz-account.conf'
    override.parent.mkdir(parents=True, exist_ok=True)
    override.write_text(''.join(f'{key}={os.environ[key]}\n' for key in ACCOUNT_DIRECTORIES))
    require(not any(path.exists() for path in startup_files(user).values()),
            'The disposable account already starts something')
    cli(data, 'proxy', 'off')
    require(cli(data, 'autostart')['mode'] == 'off', 'Autostart was not off initially')
    require(cli(data, 'autostart', 'boot')['mode'] == 'boot', 'Autostart did not switch to boot')
    require(all(path.exists() for path in startup_files(user).values()),
            'Boot startup did not install every part')


def direct_request(port):
    """Fetch a local page through the proxy without leaving this machine."""
    import http.server
    import threading
    import urllib.request

    class Page(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(204)
            self.end_headers()

        def log_message(self, *_):
            pass

    with http.server.HTTPServer(('127.0.0.1', 0), Page) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            opener = urllib.request.build_opener(urllib.request.ProxyHandler(
                {'http': f'http://127.0.0.1:{port}'}))
            with opener.open(f'http://127.0.0.1:{server.server_port}/', timeout=15) as reply:
                return reply.status
        finally:
            server.shutdown()


@contextlib.contextmanager
def late_display(log):
    """A remote desktop: an X server appears, with the name of a missing Wayland compositor."""
    read_fd, write_fd = os.pipe()
    try:
        display = subprocess.Popen(
            ['Xvfb', '-displayfd', str(write_fd), '-screen', '0', '1280x900x24', '-nolisten', 'tcp', '-ac'],
            pass_fds=(write_fd,), stdout=log, stderr=subprocess.STDOUT)
    finally:
        os.close(write_fd)
    try:
        with os.fdopen(read_fd) as output:
            number = output.readline().strip()
        require(number.isdecimal(), 'Xvfb did not start')
        yield dict(os.environ, DISPLAY=':'+number, WAYLAND_DISPLAY='remote-desktop-missing',
                   XDG_CURRENT_DESKTOP='XFCE', SLINT_BACKEND='winit-software')
    finally:
        display.terminate()
        display.wait(timeout=10)


def exercise_boot(user, report):
    """The background already runs without a login; a display arrives later."""
    data = default_data()
    checks = {}

    def core():
        return invoke(['ps', '-o', 'pid=', '--ppid', endpoint(data)['pid']]).stdout.split()

    def running():
        state = cli(data, 'service', 'status')
        return state if state['ownership'] == 'service' and cli(data, 'status')['running'] else None

    owner = wait_for(running, 'The service did not start the proxy before a login')['owner_pid']
    environment = dict(entry.split('=', 1) for entry in
                       Path(f'/proc/{owner}/environ').read_text().split('\0') if '=' in entry)
    require('DISPLAY' not in environment and 'WAYLAND_DISPLAY' not in environment,
            'The background already had a display')
    foreign = {key: environment.get(key) for key in ACCOUNT_DIRECTORIES
               if environment.get(key) not in (None, os.environ[key])}
    require(not foreign, f'The service runs with directories of another account: {foreign}')
    port = json.loads((data/'settings.json').read_text())['mixed_port']
    require(direct_request(port) == 204, 'The proxy did not carry traffic before a login')
    checks['proxy_works_before_any_login'] = True
    before = core()
    require(len(before) == 1, f'Expected one core, found {before}')

    with (report/'boot-daemon.log').open('w') as log, late_display(log) as env:
        # The same command that the desktop entry runs, then a click on the icon.
        with subprocess.Popen([APP/'clash-of-rust', '--background'], env=env, stdin=subprocess.DEVNULL,
                              stdout=log, stderr=subprocess.STDOUT) as desktop:
            try:
                wait_for(lambda: (data/'desktop-startup.json').exists(), 'The desktop program did not start')
                time.sleep(3)
                require(desktop.poll() is None, 'The desktop program exited on the remote display')

                def window():
                    return '"Clash of Rust' in invoke(['xwininfo', '-root', '-tree'], env=env).stdout

                require(not window(), 'Background startup opened the window')
                invoke([APP/'clash-of-rust'], env=env)
                wait_for(window, 'The window did not open on the remote display')
                checks['window_opens_on_a_late_x11_display'] = True
                require(endpoint(data)['pid'] == owner and core() == before,
                        'The desktop program replaced the running background')
                checks['desktop_attaches_to_the_boot_background'] = True
            finally:
                desktop.kill()
    require(cli(data, 'status')['running'] and endpoint(data)['pid'] == owner,
            'Losing the remote desktop stopped the proxy')
    checks['proxy_survives_the_remote_desktop'] = True

    files = startup_files(user)
    require(json.loads(files['record'].read_text())['lingering'], 'Lingering was not recorded as ours')
    try:
        mode = cli(data, 'autostart', 'login')['mode']
    except subprocess.CalledProcessError:
        # What the service itself sees when it asks systemd.
        subprocess.run(['systemctl', '--user', 'is-enabled', files['service'].name], check=False, timeout=30,
                       env=dict(environment, SYSTEMD_LOG_LEVEL='debug'), stdout=sys.stderr)
        subprocess.run(['ls', '-ldn', '/run/user', *Path('/run/user').iterdir()], check=False, timeout=10,
                       stdout=sys.stderr)
        raise
    require(mode == 'login', 'Autostart did not switch to login')
    require([name for name, path in files.items() if path.exists()] == ['desktop'],
            'Login startup left boot parts behind')
    require(cli(data, 'autostart', 'off')['mode'] == 'off' and not files['desktop'].exists(),
            'Autostart did not switch off')
    checks['switching_back_removes_only_our_changes'] = True
    write_json(report/'boot-result.json', {'status': 'passed', 'checks': checks})


def restart_without_login(user, uid):
    """What a reboot does for this account: everything ends, then logind starts lingering users."""
    unit = f'user@{uid}.service'
    invoke(['sudo', '-n', 'systemctl', 'stop', unit])
    subprocess.run(['sudo', '-n', 'pkill', '-TERM', '-u', user], check=False, timeout=10)
    wait_for(lambda: subprocess.run(['pgrep', '-u', user], stdout=subprocess.DEVNULL,
                                    timeout=10).returncode == 1,
             'Processes of the disposable account survived')
    invoke(['sudo', '-n', 'systemctl', 'restart', 'systemd-logind.service'])
    wait_for(lambda: subprocess.run(['systemctl', 'is-active', '--quiet', unit],
                                    timeout=10).returncode == 0,
             'logind did not start the user without a login')


def main():
    from linux_guest_environment import is_disposable_test_environment
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--package', required=True, type=Path)
    parser.add_argument('--phase', choices=('denied', 'allowed', 'service', 'boot-enable', 'boot'))
    parser.add_argument('--arch-version')
    parser.add_argument('--report', type=Path, default=REPORT/'terminal-update')
    args = parser.parse_args()
    if sys.platform != 'linux' or not is_disposable_test_environment():
        raise RuntimeError('Terminal installation tests require a disposable Actions Linux runner or VM')
    package = args.package.resolve(strict=True)
    if args.arch_version:
        exercise_arch(package, args.arch_version, args.report.resolve())
        return
    if args.phase:
        require(os.geteuid() != 0, 'Terminal update must be tested as an ordinary user')
        if args.phase == 'service':
            exercise_service(package, args.report.resolve())
        elif args.phase == 'boot-enable':
            enable_boot(os.environ['USER'])
        elif args.phase == 'boot':
            exercise_boot(os.environ['USER'], args.report.resolve())
        else:
            exercise(package, args.report.resolve(), args.phase)
        return
    if missing := [package for program, package in (('Xvfb', 'xvfb'), ('xwininfo', 'x11-utils'))
                   if not shutil.which(program)]:
        from linux_apt import install
        install(missing, timeout=300, no_recommends=True)
    user = 'corupdate'+uuid.uuid4().hex[:8]
    uid = None
    sudoers = Path('/etc/sudoers.d')/user
    with tempfile.TemporaryDirectory(prefix='cor-installed-update-') as temporary:
        staging = Path(temporary)
        staging.chmod(0o755)
        staged = staging/package.name
        shutil.copy2(package, staged)
        staged.chmod(0o644)
        driver = stage_test_driver(staging)
        args.report.mkdir(parents=True, exist_ok=True)
        try:
            invoke(['sudo', '-n', 'useradd', '--create-home', '--user-group', '--shell', '/bin/bash', user])
            uid = invoke(['id', '-u', user]).stdout.strip()
            home = Path(invoke(['getent', 'passwd', user]).stdout.strip().split(':')[5])
            environment = phase_environment(user, uid, home)
            for phase in ('denied', 'allowed', 'service', 'boot-enable', 'boot'):
                output = staging/phase
                invoke(['sudo', '-n', 'install', '-d', '-m', '0700', '-o', user, '-g', user, output])
                if phase in ('denied', 'allowed'):
                    command = '/usr/bin/true' if phase == 'denied' else '/usr/bin/dpkg'
                    with (staging/'sudoers').open('w') as stream:
                        stream.write(f'{user} ALL=(root) NOPASSWD: {command}\n')
                    invoke(['sudo', '-n', 'install', '-m', '0440', staging/'sudoers', sudoers])
                    invoke(['sudo', '-n', 'visudo', '-cf', sudoers])
                if phase == 'service':
                    invoke(['sudo', '-n', 'systemctl', 'start', f'user@{uid}.service'])
                if phase == 'boot':
                    restart_without_login(user, uid)
                command = [
                    'sudo', '-n', '-u', user, '-H', 'env', '-i',
                    *(f'{key}={value}' for key, value in environment.items()),
                    sys.executable, driver,
                    '--package', staged, '--phase', phase, '--report', output,
                ]
                result = subprocess.run(list(map(str, command)), cwd=staging,
                                        capture_output=True, text=True, timeout=600)
                (args.report/f'{phase}-output.log').write_text(result.stdout+result.stderr)
                for name in (f'{phase}-result.json', f'{phase}-daemon.log'):
                    source = output/name
                    present = subprocess.run(['sudo', '-n', 'test', '-f', source], timeout=10)
                    if present.returncode == 0:
                        invoke(['sudo', '-n', 'install', '-m', '0644', '-o', str(os.getuid()),
                                '-g', str(os.getgid()), source, args.report/name])
                if result.returncode:
                    print((result.stdout+result.stderr)[-8000:], file=sys.stderr, flush=True)
                result.check_returncode()
            print('Installed terminal update: sudo denial, real dpkg failures, recovery, reinstall '
                  'and startup at boot passed',
                  flush=True)
        finally:
            invoke(['sudo', '-n', 'rm', '-f', sudoers, Path('/var/lib/systemd/linger')/user])
            if uid is not None:
                subprocess.run(['sudo', '-n', 'systemctl', 'stop', f'user@{uid}.service'],
                               check=False, timeout=60)
            subprocess.run(['sudo', '-n', 'pkill', '-TERM', '-u', user], check=False, timeout=10)
            subprocess.run(['sudo', '-n', 'userdel', '--remove', user], check=False, timeout=30)
            invoke(['sudo', '-n', 'chown', '-R', f'{os.getuid()}:{os.getgid()}', staging])


if __name__ == '__main__':
    main()
