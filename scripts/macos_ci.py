"""Native macOS CI/install checks with durable logs, crash reports and step summaries."""
import argparse
import contextlib
import json
import os
from pathlib import Path
import plistlib
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import urllib.request

from build_support import ROOT, host_arch, run, validate_binary_arch, validate_resources, write_json
from macos_package import disk_image

REPORT = ROOT/'target/macos-report'


def suite(name, operation):
    REPORT.mkdir(parents=True, exist_ok=True)
    path = REPORT/'report.json'
    report = json.loads(path.read_text()) if path.exists() else {'schema': 1, 'status': 'running', 'suites': []}
    entry = {'name': name, 'status': 'running'}
    report['suites'] = [e for e in report['suites'] if e.get('name') != name]
    report['suites'].append(entry)
    write_json(path, report)
    started = time.monotonic()
    print('::group::'+name, flush=True)
    try:
        result = operation()
        entry['status'] = 'passed'
        if result is not None: entry['details'] = result
        return result
    except BaseException as error:
        entry.update(status='failed', error=str(error))
        report['status'] = 'failed'
        raise
    finally:
        entry['duration_seconds'] = round(time.monotonic()-started, 3)
        latest = json.loads(path.read_text())
        latest['suites'] = [entry if e.get('name') == name and e.get('status') == 'running' else e for e in latest['suites']]
        if entry['status'] == 'failed': latest['status'] = 'failed'
        write_json(path, latest)
        print('::endgroup::', flush=True)


def logged(name, command, env=None, timeout=300):
    REPORT.mkdir(parents=True, exist_ok=True)
    import threading
    with (REPORT/(name+'.log')).open('w') as log:
        process = subprocess.Popen([str(v) for v in command], cwd=ROOT, env=env,
                                   stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                   text=True, encoding='utf-8', errors='replace')
        def copy_output():
            for line in process.stdout:
                log.write(line)
                log.flush()
                sys.stdout.write(line)
                sys.stdout.flush()
        reader = threading.Thread(target=copy_output, daemon=True)
        reader.start()
        try:
            result = process.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
            raise
        finally:
            reader.join(timeout=5)
    if result:
        raise RuntimeError(f'{name} exited {result}; full output: {name}.log')


@contextlib.contextmanager
def mounted(package):
    with tempfile.TemporaryDirectory(prefix='clash-dmg-') as temporary:
        mount = Path(temporary)/'volume'
        disk_image(['attach', package, '-readonly', '-nobrowse', '-noautoopen', '-mountpoint', mount], timeout=60)
        try: yield mount
        finally: disk_image(['detach', mount], timeout=60)


def wait_for_window(inspect, process, label, timeout=30):
    deadline = time.monotonic()+timeout
    observations = []
    while True:
        if process.poll() is not None:
            raise RuntimeError(f'GUI exited while waiting for {label} window: {process.returncode}')
        result, owned = inspect(label)
        observations.append(result)
        write_json(REPORT/(label+'-window-observations.json'), observations)
        if result['windows']:
            return result, owned
        if time.monotonic() >= deadline:
            raise RuntimeError(
                f'Core is healthy but macOS reports no usable {label} window within {timeout} seconds; '
                f"candidates: {json.dumps(result.get('candidates', []), sort_keys=True)}")
        time.sleep(.5)


def descendants(process):
    parents, commands = {}, {}
    for row in subprocess.check_output(['/bin/ps','-axww','-o','pid=,ppid=,comm='],text=True).splitlines():
        parts = row.split(None, 2)
        if len(parts) == 3:
            pid, parent = map(int,parts[:2])
            parents[pid], commands[pid] = parent, parts[2]
    owned = {process.pid}
    while extra := {pid for pid,parent in parents.items() if parent in owned} - owned:
        owned |= extra
    return {pid:commands.get(pid,'') for pid in owned}


def cleanup_gui(process, controller_port, label, primary_error=None):
    try:
        process.terminate()
        try: process.wait(timeout=10)
        except subprocess.TimeoutExpired: process.kill(); process.wait()
        if controller_port is not None:
            import socket
            deadline = time.monotonic()+5
            while time.monotonic() < deadline:
                try:
                    with socket.create_connection(('127.0.0.1', controller_port), timeout=.2): pass
                except OSError: break
                time.sleep(.1)
            else:
                try: os.killpg(process.pid, signal.SIGTERM)
                except ProcessLookupError: pass
                raise RuntimeError('GUI termination left its core listening')
    except Exception as error:
        write_json(REPORT/(label+'-cleanup-error.json'), {
            'error': str(error), 'primary_error': str(primary_error) if primary_error else None})
        if primary_error is None:
            raise


def verify_cli_path(app, env, home, process):
    profile = home/'.zprofile'
    marker = '# >>> Clash of Rust cor >>>'
    link = home/'.local/share/clash-of-rust/bin/cor'
    deadline = time.monotonic()+10
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError(f'GUI exited before configuring cor PATH: {process.returncode}')
        if profile.is_file() and marker in profile.read_text(encoding='utf-8').splitlines():
            break
        time.sleep(.1)
    else:
        raise RuntimeError('The installed app did not configure cor PATH')
    if profile.read_text(encoding='utf-8').splitlines().count(marker) != 1:
        raise RuntimeError('The zsh profile contains duplicate cor configuration')
    if not link.is_symlink() or link.resolve(strict=True) != (app/'Contents/MacOS/cor').resolve(strict=True):
        raise RuntimeError('The cor link does not point to the installed app')

    def login_shell(command):
        return run(['/bin/zsh', '-lc', command], env=env, capture_output=True,
                   encoding='utf-8', timeout=15).stdout.strip()

    if login_shell('command -v cor') != str(link):
        raise RuntimeError('A new zsh login shell did not resolve the installed cor link')
    guide = json.loads(login_shell('cor agent guide --lang=en --json'))['data']
    if not guide['markdown'].startswith('# Clash of Rust'):
        raise RuntimeError('The installed cor did not return the English agent guide')
    status = json.loads(login_shell('cor status --json'))['data']
    if status['running'] is not True:
        raise RuntimeError('The installed cor cannot see the running desktop backend')
    report = json.loads(login_shell('cor diagnose --offline --json'))['data']
    resources = report['resources'].get('Ok')
    expected_resources = (app/'Contents/Resources/resources').resolve(strict=True)
    if resources is None or Path(resources).resolve(strict=True) != expected_resources:
        raise RuntimeError('The installed cor cannot find bundled resources through PATH')
    return {'shell': 'zsh', 'bundled_resources': True, 'desktop_backend': True}


def gui_smoke(app, label, cli_home, verify_windows):
    # Private data directory avoids existing profiles and proxy journals.
    with tempfile.TemporaryDirectory(prefix='clash-gui-') as temporary:
        env = dict(os.environ, CLASH_OF_RUST_DATA_DIR=temporary,
                   HOME=str(cli_home), ZDOTDIR=str(cli_home), SHELL='/bin/zsh')
        binary = app/'Contents/MacOS/clash-of-rust'
        with (REPORT/(label+'-gui.log')).open('w') as log:
            process = subprocess.Popen([binary], env=env, stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
            version = None
            primary_error = None
            try:
                deadline = time.monotonic()+45
                proxy = urllib.request.build_opener(urllib.request.ProxyHandler({}))
                version = None
                while time.monotonic() < deadline:
                    if process.poll() is not None: raise RuntimeError(f'GUI exited early: {process.returncode}')
                    try:
                        settings = next(Path(temporary).rglob('settings.json'))
                        value = json.loads(settings.read_text())
                        request = urllib.request.Request(f"http://127.0.0.1:{value['controller_port']}/version", headers={'Authorization': 'Bearer '+value['secret']})
                        with proxy.open(request, timeout=1) as response: version = json.load(response)
                        break
                    except (OSError, KeyError, StopIteration, json.JSONDecodeError): time.sleep(.2)
                if not version: raise RuntimeError('GUI did not start a healthy core within 45 seconds')
                suite('Installed cor on the shell PATH', lambda: verify_cli_path(app, env, cli_home, process))
                if not verify_windows:
                    return {'core': version}
                # Core readiness alone cannot prove that a GUI window was created.
                swift = REPORT/'windows.swift'
                swift.write_text('''import Foundation
import CoreGraphics
import AppKit
let pids = Set(CommandLine.arguments.dropFirst().compactMap(Int.init))
let windows = CGWindowListCopyWindowInfo(.optionAll, kCGNullWindowID) as? [[String: Any]] ?? []
let candidates = windows.filter {
    guard let pid = $0[kCGWindowOwnerPID as String] as? Int else { return false }
    return pids.contains(pid)
}.map { window -> [String: Any] in
    let bounds = window[kCGWindowBounds as String] as? [String: Any] ?? [:]
    let checks = [
        "normal_layer": (window[kCGWindowLayer as String] as? Int) == 0,
        "onscreen": (window[kCGWindowIsOnscreen as String] as? Bool) == true,
        "minimum_width": ((bounds["Width"] as? NSNumber)?.doubleValue ?? 0) >= 800,
        "minimum_height": ((bounds["Height"] as? NSNumber)?.doubleValue ?? 0) >= 450
    ]
    return ["window": window, "checks": checks, "accepted": checks.values.allSatisfy { $0 }]
}
let matching = candidates.filter { $0["accepted"] as? Bool == true }.compactMap {
    $0["window"] as? [String: Any]
}
let screens = NSScreen.screens.map {
    ["x": $0.frame.origin.x, "y": $0.frame.origin.y,
     "width": $0.frame.width, "height": $0.frame.height,
     "scale": $0.backingScaleFactor]
}
let policies = Dictionary(uniqueKeysWithValues: pids.compactMap { pid -> (String, Int)? in
    guard let app = NSRunningApplication(processIdentifier: pid_t(pid)) else { return nil }
    return (String(pid), app.activationPolicy.rawValue)
})
let apps = NSWorkspace.shared.runningApplications.filter {
    !$0.isTerminated && ($0.bundleIdentifier == "org.clashofrust.desktop" || $0.bundleIdentifier == "org.clashofrust.desktop.renderer")
}.map { ["pid": Int($0.processIdentifier), "bundle": $0.bundleIdentifier ?? "", "policy": $0.activationPolicy.rawValue] as [String: Any] }
let domain = UserDefaults.standard.persistentDomain(forName: "com.apple.dock") ?? [:]
let tiles = ["persistent-apps", "recent-apps"].flatMap { domain[$0] as? [[String: Any]] ?? [] }
let helperTiles = tiles.filter {
    let tile = $0["tile-data"] as? [String: Any] ?? [:]
    let file = tile["file-data"] as? [String: Any] ?? [:]
    let path = (file["_CFURLString"] as? String ?? "").removingPercentEncoding ?? ""
    return tile["bundle-identifier"] as? String == "org.clashofrust.desktop.renderer" || path.contains("Clash of Rust UI.app")
}.count
let result: [String: Any] = ["windows": matching, "candidates": candidates, "screens": screens,
    "activation": policies, "applications": apps, "helper_dock_entries": helperTiles]
let data = try JSONSerialization.data(withJSONObject: result, options: [.prettyPrinted, .sortedKeys])
FileHandle.standardOutput.write(data)
''')
                query = REPORT/'inspect-windows'
                subprocess.run(['/usr/bin/swiftc',swift,'-o',query],check=True,timeout=120)
                def inspect_window(label):
                    owned = descendants(process)
                    output = subprocess.check_output([query, *map(str,sorted(owned))], timeout=15)
                    result = json.loads(output)
                    write_json(REPORT/(label+'-windows.json'), result)
                    return result, owned
                result, owned = wait_for_window(inspect_window, process, label)
                renderers = {pid for pid,command in owned.items() if Path(command).name == 'clash-desktop-ui'}
                cores = {pid for pid,command in owned.items() if Path(command).name == 'mihomo'}
                if len(renderers) != 1: raise RuntimeError('Installed GUI must have exactly one renderer process')
                if not cores: raise RuntimeError('Installed GUI has no owned core process')
                def verify_identity(result, renderers):
                    if result['activation'].get(str(process.pid)) != 0:
                        raise RuntimeError('Resident owner must retain the regular Dock application identity')
                    owners = {a['pid'] for a in result['applications'] if a['bundle']=='org.clashofrust.desktop'}
                    helpers = {a['pid'] for a in result['applications'] if a['bundle']=='org.clashofrust.desktop.renderer'}
                    if owners != {process.pid} or helpers != renderers:
                        raise RuntimeError('Renderer reused the owner identity or a stale application registration survived')
                    if any(result['activation'].get(str(pid)) != 1 for pid in renderers):
                        raise RuntimeError('Renderer must use accessory activation without a second Dock icon')
                    if result['helper_dock_entries']:
                        raise RuntimeError('Renderer appeared in Dock or recent-application preferences')
                verify_identity(result,renderers)
                # Exercise the process boundary without AppleScript/Accessibility
                # permission: terminate only our renderer, then use LaunchServices
                # to reopen the app. The native owner and core must survive.
                for cycle in range(5):
                    previous = renderers
                    for pid in previous: os.kill(pid, signal.SIGTERM)
                    deadline = time.monotonic()+10
                    while previous & descendants(process).keys() and time.monotonic() < deadline:
                        time.sleep(.1)
                    if previous & descendants(process).keys(): raise RuntimeError('Renderer did not exit')
                    time.sleep(1.2)  # Let the owner's reaper acknowledge EOF.
                    if process.poll() is not None: raise RuntimeError('Renderer exit also terminated the resident owner')
                    subprocess.run(['/usr/bin/open','-a',str(app)],check=True,timeout=15)
                    deadline = time.monotonic()+30
                    while time.monotonic() < deadline:
                        current = descendants(process)
                        renderers = {pid for pid,command in current.items() if Path(command).name == 'clash-desktop-ui'}
                        if renderers: break
                        if process.poll() is not None: raise RuntimeError('Owner exited while reopening GUI')
                        time.sleep(.2)
                    else: raise RuntimeError('LaunchServices did not restore the renderer')
                    restored, current = wait_for_window(
                        inspect_window, process, f'{label}-reopened-{cycle}')
                    renderers = {pid for pid,command in current.items() if Path(command).name == 'clash-desktop-ui'}
                    verify_identity(restored,renderers)
                    if cores != {pid for pid,command in current.items() if Path(command).name == 'mihomo'}:
                        raise RuntimeError('Core restarted after the renderer exited')
                    if previous & current.keys(): raise RuntimeError('Old renderer survived its termination request')
                with proxy.open(request,timeout=2) as response:
                    if json.load(response) != version: raise RuntimeError('Core API changed after GUI recovery')
                return {'core': version, 'window_count': len(result['windows']),
                        'renderer_accessory': True, 'renderer_agent_bundle': True, 'reopen_cycles': 5,
                        'helper_dock_entries': 0, 'reopened_after_renderer_exit': True, 'core_pid_preserved': True}
            except BaseException as error:
                primary_error = error
                try: owned = descendants(process)
                except Exception: owned = {}
                for pid, command in owned.items():
                    if Path(command).name not in ('clash-of-rust', 'clash-desktop-ui'):
                        continue
                    try: logged(f'{label}-thread-sample-{pid}', ['/usr/bin/sample', str(pid), '2'], timeout=10)
                    except Exception as sample_error:
                        (REPORT/(f'{label}-sample-{pid}-error.txt')).write_text(str(sample_error))
                # A native crash can precede the core readiness response. Reap
                # this isolated launch before collecting a fresh debugger trace.
                try: os.killpg(process.pid, signal.SIGTERM)
                except ProcessLookupError: pass
                try: startup_backtrace(binary, label)
                except Exception as error:
                    (REPORT/(label+'-backtrace-error.txt')).write_text(str(error))
                raise
            finally:
                # GUI shutdown by SIGTERM is also a useful abnormal-exit check:
                # its ordinary core must not remain listening afterwards.
                cleanup_gui(process, value['controller_port'] if version else None, label, primary_error)


def startup_backtrace(binary, label):
    """Capture native startup faults that occur before macOS writes an .ips file."""
    with tempfile.TemporaryDirectory(prefix='clash-startup-trace-') as directory:
        env = dict(os.environ, CLASH_OF_RUST_DATA_DIR=directory, RUST_BACKTRACE='full')
        command = ['/usr/bin/lldb', '--batch', '-o', 'settings set target.disable-aslr false',
                   '-o', 'run', '-k', 'thread backtrace all', '-k', 'register read',
                   '-o', 'quit', '--', str(binary)]
        with (REPORT/(label+'-native-backtrace.log')).open('w') as output:
            process = subprocess.Popen(command, env=env, cwd=ROOT, stdout=output,
                                       stderr=subprocess.STDOUT, start_new_session=True)
            try:
                process.wait(timeout=45)
            except subprocess.TimeoutExpired:
                output.write('\nDebugger launch did not stop within 45 seconds.\n')
            finally:
                try: os.killpg(process.pid, signal.SIGTERM)
                except ProcessLookupError: pass
                try: process.wait(timeout=5)
                except subprocess.TimeoutExpired: process.kill(); process.wait()
        print((REPORT/(label+'-native-backtrace.log')).read_text(), flush=True)


def package_tests(package, manifest, build):
    from macos_test_network import guarded_tests
    with guarded_tests():
        suite('Installed package verification', lambda: installed_package_tests(package, manifest, build))
    path = REPORT/'report.json'
    report = json.loads(path.read_text())
    report['status'] = 'passed'
    write_json(path, report)


def installed_package_tests(package, manifest, build):
    from ci_test_policy import desktop_ui_tests, extended_tests, proxy_benchmark
    from macos_package import APP_NAME, BUNDLE_ID, INSTALL_COMMAND, UI_APP, UI_BUNDLE_ID
    with mounted(package) as volume:
        command = volume/'Install and Open.command'
        if command.is_symlink() or command.read_bytes() != INSTALL_COMMAND.read_bytes() or not os.access(command, os.X_OK):
            raise ValueError('DMG install command is missing, modified or not executable')
        run(['/bin/sh', '-n', command])
        app = volume/APP_NAME
        info = plistlib.loads((app/'Contents/Info.plist').read_bytes())
        if (info['CFBundleIdentifier'], info['ClashOfRustVersion'], info['LSMinimumSystemVersion']) != (BUNDLE_ID, manifest['version'], '14.0'):
            raise ValueError('Installed app metadata differs from CI')
        for name in ('clash-of-rust', 'clash-tun-launcher', 'cor'):
            validate_binary_arch(app/'Contents/MacOS'/name, 'macos', manifest['arch'])
        helper_info = plistlib.loads((app/UI_APP/'Contents/Info.plist').read_bytes())
        if helper_info['CFBundleIdentifier'] != UI_BUNDLE_ID or helper_info.get('LSUIElement') is not True:
            raise ValueError('Renderer must have a unique agent application identity before launch')
        validate_binary_arch(app/UI_APP/'Contents/MacOS/clash-desktop-ui','macos',manifest['arch'])
        validate_binary_arch(app/'Contents/Resources/resources/mihomo', 'macos', manifest['arch'])
        validate_resources(app/'Contents/Resources/resources', 'macos')
        suite('Sealed app signature', lambda: logged('codesign', ['/usr/bin/codesign', '--verify', '--deep', '--strict', app]))
        with tempfile.TemporaryDirectory(prefix='clash-install-') as temporary:
            home = Path(temporary).resolve()
            installed = home/'Applications'/APP_NAME
            installed.parent.mkdir()
            run(['/usr/bin/ditto', app, installed])
            verify_windows = extended_tests() or desktop_ui_tests()
            label = 'Installed GUI, window and bundled core' if verify_windows else 'Installed app startup'
            suite(label, lambda: gui_smoke(installed, 'installed', home, verify_windows))
            suite('Installed system proxy and TUN', lambda: logged('installed-proxy-modes',
                [sys.executable, ROOT/'scripts/test-proxy-modes.py',
                 '--test-binary', build/manifest['tests']['core_integration'],
                 '--bundle', installed], timeout=450 if proxy_benchmark() else 300))


def copy_runner_network_report():
    from macos_test_network import SNAPSHOT as test_snapshot, REPORT as test_report
    for source in (test_snapshot, test_report):
        if source.is_file():
            shutil.copy2(source, REPORT/source.name)


def diagnostics(arch):
    REPORT.mkdir(parents=True, exist_ok=True)
    copy_runner_network_report()
    from macos_runner_network import observation
    write_json(REPORT/'diagnostic-network.json', observation())
    commands = {'system': ['/usr/bin/sw_vers'], 'kernel': ['/usr/bin/uname', '-a'],
                'hardware': ['/usr/sbin/sysctl', 'hw.ncpu', 'hw.memsize', 'hw.model'],
                'proxy': ['/usr/sbin/scutil', '--proxy'], 'dns': ['/usr/sbin/scutil', '--dns'],
                'routes': ['/usr/sbin/netstat', '-rn'],
                'tcp': ['/usr/sbin/netstat', '-anv', '-p', 'tcp'],
                'interfaces': ['/sbin/ifconfig'],
                'session': ['/bin/launchctl', 'print', f'gui/{os.getuid()}'],
                'processes': ['/bin/ps', '-axo', 'pid,ppid,uid,stat,comm'],
                'unified-log': ['/usr/bin/log', 'show', '--last', '15m', '--style', 'compact', '--predicate', 'process == "clash-of-rust" OR process == "clash-desktop-ui" OR process == "clash-tun-launcher" OR process == "mihomo"']}
    for name, command in commands.items():
        try: logged('diagnostic-'+name, command, timeout=30)
        except Exception as error: (REPORT/(name+'-collection-error.txt')).write_text(str(error))
    for crash_dir in (Path.home()/'Library/Logs/DiagnosticReports', Path('/Library/Logs/DiagnosticReports')):
        for path in crash_dir.glob('*'):
            if path.name.startswith(('clash', 'mihomo')) and path.is_file():
                try: shutil.copy2(path, REPORT/path.name)
                except OSError: pass
    for pid in subprocess.check_output(['/usr/bin/pgrep', '-x', 'clash-of-rust'], text=True).split() if subprocess.run(['/usr/bin/pgrep', '-x', 'clash-of-rust'], capture_output=True).returncode == 0 else []:
        try: logged('thread-sample-'+pid, ['/usr/bin/sample', pid, '2'], timeout=10)
        except Exception: pass
    report_path = REPORT/'report.json'
    report = json.loads(report_path.read_text()) if report_path.exists() else {'schema': 1, 'status': 'not_run', 'suites': []}
    report['arch'] = arch
    report['manual_checks'] = ['Administrator authorization dialogs require manual interaction', 'Reboot/login, sleep/wake and monitor scaling require a physical or interactive remote Mac']
    write_json(report_path, report)
    summary = os.environ.get('GITHUB_STEP_SUMMARY')
    if summary:
        with open(summary, 'a') as stream:
            stream.write(f'### macOS {arch} diagnostics\n\n| Check | Result | Seconds |\n|---|---|---|\n')
            for entry in report['suites']: stream.write(f"| {entry['name']} | {entry['status']} | {entry.get('duration_seconds', '')} |\n")
            stream.write('\nFull logs, window metadata and crash reports are in the macOS report artifact. Authorization dialogs, reboot/login and physical display tests remain manual.\n')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('operation', choices=('ci', 'diagnostics', 'network-check'))
    parser.add_argument('--arch', choices=('x64', 'arm64'), required=True)
    args = parser.parse_args()
    if sys.platform != 'darwin' or host_arch() != args.arch: raise ValueError('A matching native macOS runner is required')
    if args.operation == 'network-check':
        from macos_test_network import recover
        try:
            recover()
        finally:
            REPORT.mkdir(parents=True, exist_ok=True)
            copy_runner_network_report()
        return
    if args.operation == 'diagnostics': diagnostics(args.arch); return
    # All compilation, including failures, has a durable full-output transcript.
    if REPORT.is_symlink():
        REPORT.unlink()
    elif REPORT.exists():
        shutil.rmtree(REPORT)
    REPORT.mkdir(parents=True, exist_ok=True)
    copy_runner_network_report()
    planned = ['Compile and Clippy']
    write_json(REPORT/'report.json', {'schema': 1, 'arch': args.arch, 'status': 'running',
               'suites': [{'name': name, 'status': 'not_run'} for name in planned]})
    for name, command in [('proxy', ['/usr/sbin/scutil', '--proxy']),
                          ('routes', ['/usr/sbin/netstat', '-rn']), ('interfaces', ['/sbin/ifconfig'])]:
        logged('baseline-'+name, command)
    suite('Compile and Clippy', lambda: logged('ci', [sys.executable, ROOT/'scripts/run-ci.py', '--system', 'macos', '--arch', args.arch], timeout=3300))
    report = json.loads((REPORT/'report.json').read_text()); report['status'] = 'passed'; write_json(REPORT/'report.json', report)


if __name__ == '__main__': main()
