"""Offline tests for resource validation and clean package staging."""
import ast
import contextlib
from dataclasses import replace
import hashlib
import json
import logging
import re
from pathlib import Path
import signal
import socket
import shlex
import stat
import tempfile
import threading
import time
import tomllib
import struct
import shutil
import subprocess
import unittest
from unittest.mock import MagicMock, call, patch
import build_support as build
import android as android_build
import android_apk
import windows_ci as windows
import windows_update_tests
import macos_ci as macos
from test_macos_runner_network import MacosRunnerNetworkTests
from test_macos_test_network import MacosTestNetworkTests
from test_cli_tui import CliTuiTests
from test_linux_update_compatibility import LinuxPublishedUpdateTests
import workflow_storage as storage
import workflow_artifacts
import action_cache as local_cache
import linux_apt
import linux_ci
import linux_desktop_login
import linux_gui
import linux_mint_desktop
import linux_mint_install
import ubuntu_vm_environment
import tun_dns_fixture
import tun_ipv6_lifecycle
import build_inputs
import ci_test_policy
import proxy_benchmark
import compatibility
import os
import copy
import importlib.util
import io
import platform
import sys
import urllib.error
import urllib.parse
import urllib.request
import zipfile
import tarfile
import xml.etree.ElementTree as ET
from contextlib import contextmanager, nullcontext
from types import SimpleNamespace

_spec = importlib.util.spec_from_file_location('publish_release', build.ROOT/'scripts/publish-release.py')
release = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(release)

_memory_spec = importlib.util.spec_from_file_location('memory_benchmark', build.ROOT/'scripts/run-memory-benchmark.py')
memory_benchmark = importlib.util.module_from_spec(_memory_spec)
_memory_spec.loader.exec_module(memory_benchmark)

_release_package_spec = importlib.util.spec_from_file_location(
    'release_package', build.ROOT/'scripts/test-release-package.py')
release_package = importlib.util.module_from_spec(_release_package_spec)
_release_package_spec.loader.exec_module(release_package)

_cli_update_spec = importlib.util.spec_from_file_location(
    'cli_update', build.ROOT/'scripts/test-cli-update.py')
cli_update = importlib.util.module_from_spec(_cli_update_spec)
_cli_update_spec.loader.exec_module(cli_update)

_preview_spec = importlib.util.spec_from_file_location(
    'preview_slint', build.ROOT/'scripts/preview-slint.py')
preview_slint = importlib.util.module_from_spec(_preview_spec)
_preview_spec.loader.exec_module(preview_slint)

_linux_tun_spec = importlib.util.spec_from_file_location(
    'linux_tun_test', build.ROOT/'scripts/test-linux-tun.py')
linux_tun_test = importlib.util.module_from_spec(_linux_tun_spec)
_linux_tun_spec.loader.exec_module(linux_tun_test)

class TunDnsFixtureTests(unittest.TestCase):
    @unittest.skipUnless(sys.platform == 'linux', 'Linux namespace signal handling')
    def test_tun_namespace_children_can_terminate_when_unshare_ignores_signals(self):
        import pwd

        term_handler = signal.signal(signal.SIGTERM, signal.SIG_IGN)
        int_handler = signal.signal(signal.SIGINT, signal.SIG_IGN)
        try:
            with patch.object(sys, 'argv', ['test-linux-tun.py', '--test-binary', sys.executable,
                                            '--uid', '1000', '--inside-namespace']), \
                    patch.object(os, 'geteuid', return_value=0), \
                    patch.object(pwd, 'getpwuid', return_value=SimpleNamespace(pw_uid=1000, pw_gid=1000)), \
                    patch.object(linux_tun_test, 'isolated_resolved', return_value=nullcontext()), \
                    patch.object(linux_tun_test, 'isolated_uplink', return_value=nullcontext()), \
                    patch.object(linux_tun_test, 'run'):
                linux_tun_test.main()
            fixture = subprocess.run([sys.executable, '-c',
                                      'import os, signal; os.kill(os.getpid(), signal.SIGTERM)'],
                                     timeout=5)
            self.assertEqual(fixture.returncode, -signal.SIGTERM)
            self.assertIs(signal.getsignal(signal.SIGINT), signal.default_int_handler)
        finally:
            signal.signal(signal.SIGTERM, term_handler)
            signal.signal(signal.SIGINT, int_handler)

    def test_tun_namespace_reserves_the_traffic_budget_after_cli_checks(self):
        import pwd
        for machine, flags, timeout in (
                ('x86_64', ['--with-user-tests'], 520),
                ('x86_64', ['--tcg'], 1480),
                ('x86_64', ['--with-user-tests', '--tcg'], 3000),
                ('aarch64', [], 520),
                ('aarch64', ['--tcg'], 1480),
                ('aarch64', ['--with-user-tests'], 800),
                ('aarch64', ['--with-user-tests', '--tcg'], 3000),
                ('aarch64', ['--proxy-benchmark'], 640),
                ('aarch64', ['--with-user-tests', '--proxy-benchmark'], 920)):
            with self.subTest(machine=machine, flags=flags), \
                    patch.object(sys, 'argv', ['test-linux-tun.py', '--test-binary', sys.executable,
                                              '--uid', '1000', *flags]), \
                    patch.object(pwd, 'getpwuid', return_value=SimpleNamespace(pw_uid=1000)), \
                    patch.object(linux_tun_test, 'platform', SimpleNamespace(machine=lambda: machine)), \
                    patch.object(linux_tun_test, 'os', MagicMock(geteuid=lambda: 0)), \
                    patch.object(linux_tun_test, 'run') as execute:
                linux_tun_test.main()
            self.assertEqual(execute.call_args.kwargs['timeout'], timeout)
            command = execute.call_args.args[0]
            self.assertEqual(command[:6],
                             ['unshare', '--net', '--pid', '--mount-proc', '--kill-child', '--'])
            self.assertEqual(command[-len(flags):] if flags else [], flags)

    def test_downloaded_core_repeats_the_traffic_budget_and_is_always_reset(self):
        import pwd
        with patch.object(sys, 'argv', ['test-linux-tun.py', '--test-binary', sys.executable,
                                        '--uid', '1000', '--downloaded-core', '/fixture/v1.2.3']), \
                patch.object(pwd, 'getpwuid', return_value=SimpleNamespace(pw_uid=1000)), \
                patch.object(linux_tun_test, 'os', MagicMock(geteuid=lambda: 0)), \
                patch.object(linux_tun_test, 'run') as execute:
            linux_tun_test.main()
        self.assertEqual(execute.call_args.kwargs['timeout'], 280 + 2 * 240)
        self.assertIn(Path('/fixture/v1.2.3'), execute.call_args.args[0])

        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)/'v1.2.3'
            directory.mkdir()
            (directory/'mihomo').write_bytes(b'core')
            (directory/'manifest.json').write_text(json.dumps({'tag': 'v1.2.3', 'sha256': 'a'*64}))
            commands = []
            exists = iter((False, True))
            with patch.object(linux_tun_test, 'run', side_effect=lambda command: commands.append(command)), \
                    patch.object(Path, 'exists', lambda path: next(exists)), \
                    patch.object(Path, 'stat', lambda path: SimpleNamespace(st_uid=0, st_mode=0o100755)):
                with self.assertRaisesRegex(RuntimeError, 'original failure'):
                    linux_tun_test.downloaded_core_checks(
                        directory, MagicMock(side_effect=RuntimeError('original failure')))
        self.assertEqual([command[1] for command in commands],
                         ['--sync-mihomo-core', '--reset-mihomo-core'])
        self.assertEqual(commands[0][2:], [directory/'mihomo', 'a'*64, 'v1.2.3'])

    def test_downloaded_core_differs_from_the_bundled_one_on_every_platform(self):
        import downloaded_core
        bundled = build_inputs.approved()['upstream']['mihomo']['tag_name']
        self.assertNotEqual(downloaded_core.VERSION, bundled,
                            'Pin another official release so the native checks cover a different core')
        self.assertEqual(set(downloaded_core.ARCHIVES), {
            (system, arch) for system in ('linux', 'macos', 'windows') for arch in ('x64', 'arm64')})
        for (system, arch), (name, digest) in downloaded_core.ARCHIVES.items():
            self.assertRegex(digest, r'^[0-9a-f]{64}$')
            self.assertIn({'macos': 'darwin'}.get(system, system), name)
            self.assertIn({'x64': 'amd64-compatible'}.get(arch, arch), name)
            self.assertTrue(name.endswith('.zip' if system == 'windows' else '.gz'))
            self.assertIn(downloaded_core.VERSION, name)

    def test_downloaded_core_fixture_matches_the_application_layout_and_is_removed(self):
        import gzip
        import downloaded_core
        with tempfile.TemporaryDirectory() as root:
            def fetch(url, destination, digest):
                destination.parent.mkdir(parents=True)
                destination.write_bytes(gzip.compress(b'core'))
            with patch.object(downloaded_core, 'ROOT', Path(root)), \
                    patch.object(downloaded_core, 'host_system', return_value='linux'), \
                    patch.object(downloaded_core, 'host_arch', return_value='x64'), \
                    patch.object(downloaded_core, 'download', side_effect=fetch), \
                    downloaded_core.fixture() as directory:
                core, digest, version = downloaded_core.identity(directory)
                self.assertEqual((core.name, version), ('mihomo', directory.name))
                self.assertEqual(digest, hashlib.sha256(b'core').hexdigest())
                self.assertTrue(core.stat().st_mode & 0o111)
            self.assertFalse(directory.parent.exists())
            self.assertEqual(list((Path(root)/'bin').iterdir()), [])

    def test_android_core_fixture_carries_a_matching_manifest_and_is_removed(self):
        import io
        import tarfile
        import downloaded_core
        name = downloaded_core.ANDROID_ARCHIVE[0]
        with tempfile.TemporaryDirectory() as root:
            def fetch(url, destination, digest):
                destination.parent.mkdir(parents=True)
                with tarfile.open(destination, 'w:gz') as package:
                    entry = tarfile.TarInfo(name.removesuffix('.tar.gz')+'/oxidepath')
                    entry.size = 4
                    package.addfile(entry, io.BytesIO(b'core'))
            with patch.object(downloaded_core, 'ROOT', Path(root)), \
                    patch.object(downloaded_core, 'download', side_effect=fetch), \
                    downloaded_core.android_fixture() as (core, manifest):
                self.assertEqual((core.name, core.read_bytes()), ('oxidepath', b'core'))
                saved = json.loads(manifest.read_text())
                self.assertEqual(saved['sha256'], hashlib.sha256(b'core').hexdigest())
                self.assertEqual(saved['tag'], downloaded_core.ANDROID_VERSION)
            self.assertFalse(core.parent.exists())
            self.assertEqual(list((Path(root)/'bin').iterdir()), [])

    def test_downloaded_core_can_be_fetched_beforehand_for_a_container(self):
        import downloaded_core
        with tempfile.TemporaryDirectory() as root, \
                patch.object(downloaded_core, 'host_system', return_value='linux'), \
                patch.object(downloaded_core, 'host_arch', return_value='x64'), \
                patch.object(downloaded_core, 'download') as download:
            archive = downloaded_core.fetch(root)
        name, digest = downloaded_core.ARCHIVES['linux', 'x64']
        self.assertEqual(archive, Path(root)/'bin'/name)
        self.assertEqual(download.call_args.kwargs, {'digest': digest})

    def test_fixture_uses_the_guest_system_ca_bundle(self):
        debian = '/etc/ssl/certs/ca-certificates.crt'
        fedora = '/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem'
        suse = '/etc/ssl/ca-bundle.pem'
        for choices, expected in (((debian, fedora), debian), ((fedora,), fedora), ((suse,), suse)):
            with self.subTest(choices=choices), \
                    patch.object(Path, 'is_file', lambda path: str(path) in choices):
                self.assertEqual(linux_tun_test.system_ca_bundle(), Path(expected))
        with patch.object(Path, 'is_file', return_value=False):
            with self.assertRaisesRegex(RuntimeError, 'no recognized system CA bundle'):
                linux_tun_test.system_ca_bundle()

    def query(self, name, kind):
        labels = b''.join(bytes([len(label)]) + label.encode('ascii') for label in name.split('.'))
        return struct.pack('!HHHHHH', 1, 0x0100, 1, 0, 0, 0) + labels + b'\0' + struct.pack('!HH', kind, 1)

    def test_subscription_failure_output_keeps_error_and_redacts_private_details(self):
        secret = 'test-controller-secret'
        directory = Path('/tmp/private-test-directory')
        url = 'https://fixture.test/secret-path?query=secret-value#fragment'
        output = json.dumps({'data': [{
            'id': 'direct-fallback', 'name': 'fixture', 'updated': False,
            'error': f'download failed: {url}; {secret}; {directory}/data',
            'extra': 'discard-this-field',
        }]})
        detail = linux_tun_test.subscription_update_stdout(output, secret, directory)
        row = json.loads(detail)[0]
        self.assertEqual(row['id'], 'direct-fallback')
        self.assertFalse(row['updated'])
        self.assertIn('download failed', row['error'])
        for private in (secret, str(directory), url, 'secret-value', 'discard-this-field'):
            self.assertNotIn(private, detail)
        self.assertEqual(linux_tun_test.subscription_update_stdout('', secret, directory), '[empty]')
        self.assertIn('omitted', linux_tun_test.subscription_update_stdout('{', secret, directory))
        oversized = json.dumps({'data': [{'error': 'x'*5000}]})
        self.assertEqual(len(linux_tun_test.subscription_update_stdout(oversized, secret, directory)), 4096)

    def test_subscription_dns_events_keep_only_a_bounded_timeline(self):
        from collections import deque

        with patch.object(tun_dns_fixture, 'SUBSCRIPTION_EVENTS', deque(maxlen=128)), \
                patch.dict(tun_dns_fixture.METRICS, tun_dns_fixture.METRICS.copy()):
            for kind, bootstrap in ((1, True), (1, False), (28, False)):
                answer = tun_dns_fixture.dns_response(self.query('updates.fixture.test', kind), bootstrap)
                tun_dns_fixture.record_update_dns(
                    'updates.fixture.test', kind, 'bootstrap' if bootstrap else 'direct', answer)
            events = list(tun_dns_fixture.SUBSCRIPTION_EVENTS)
            self.assertEqual([(event['qtype'], event['answers']) for event in events],
                             [('A', 0), ('A', 1), ('AAAA', 1)])
            self.assertEqual([event['monotonic_ns'] for event in events],
                             sorted(event['monotonic_ns'] for event in events))
            for index in range(130):
                tun_dns_fixture.record_subscription_event('sample', index=index)
            self.assertEqual(len(tun_dns_fixture.SUBSCRIPTION_EVENTS), 128)
            self.assertEqual(tun_dns_fixture.SUBSCRIPTION_EVENTS[0]['index'], 2)

    def test_subscription_http_events_record_completed_and_interrupted_responses(self):
        import asyncio
        from collections import deque
        from unittest.mock import AsyncMock

        async def request(path, failure=None):
            reader = MagicMock()
            reader.readuntil = AsyncMock(return_value=f'GET {path} HTTP/1.1\r\n\r\n'.encode())
            writer = MagicMock()
            writer.get_extra_info.side_effect = lambda name: (
                ('192.0.2.254', 80) if name == 'sockname' else ('192.0.2.1', 12345))
            writer.drain = AsyncMock(side_effect=failure)
            await tun_dns_fixture.http(reader, writer)
            writer.close.assert_called_once()
            return writer.write.call_args.args[0]

        with patch.object(tun_dns_fixture, 'SUBSCRIPTION_EVENTS', deque(maxlen=128)), \
                patch.dict(tun_dns_fixture.SUBSCRIPTION_REQUESTS, started=0, drained=0, incomplete=0):
            asyncio.run(request('/subscription.yaml'))
            asyncio.run(request('/subscription.yaml', OSError('fixture disconnect')))
            response = asyncio.run(request('/diagnostics'))
            report = json.loads(response.split(b'\r\n\r\n', 1)[1])
        self.assertEqual(report['subscription_requests'], {'started': 2, 'drained': 1, 'incomplete': 1})
        events = report['events']
        self.assertEqual([(event['event'], event['request_id']) for event in events],
                         [('http_start', 1), ('http_finish', 1), ('http_start', 2), ('http_finish', 2)])
        self.assertEqual(events[1]['body_bytes'], 36)
        self.assertIsNone(events[3]['body_bytes'])

    def test_update_addresses_stay_outside_tun_traffic_targets(self):
        import ipaddress
        for kind, offset in ((1, 0), (28, 1)):
            with self.subTest(kind=kind):
                query = self.query('updates.fixture.test', kind)
                answer = tun_dns_fixture.dns_response(query, False)
                length = 16 if kind == 28 else 4
                self.assertEqual(str(ipaddress.ip_address(answer[-length:])),
                                 tun_dns_fixture.UPDATES[offset])
                query = self.query('web.fixture.test', kind)
                answer = tun_dns_fixture.dns_response(query, False)
                self.assertEqual(str(ipaddress.ip_address(answer[-length:])),
                                 tun_dns_fixture.WEBSITE[offset])
                if kind == 1:
                    self.assertNotIn(ipaddress.ip_address(tun_dns_fixture.UPDATES[offset]),
                                     ipaddress.ip_network('203.0.113.0/24'))

    def test_update_lookup_is_not_allowed_through_private_bootstrap(self):
        with patch.dict(tun_dns_fixture.METRICS, tun_dns_fixture.METRICS.copy()):
            for kind in (1, 28):
                answer = tun_dns_fixture.dns_response(self.query('updates.fixture.test', kind), True)
                self.assertEqual(struct.unpack_from('!H', answer, 6)[0], 0)

    def test_bootstrap_caches_positive_node_answers_only(self):
        for name, kind, bootstrap, expected_ttl in (
                ('node.fixture.test', 1, True, 30),
                ('node6.fixture.test', 28, True, 30),
                ('node6.fixture.test', 1, True, None),
                ('node.fixture.test', 1, False, 0),
                ('web.fixture.test', 1, False, 0)):
            with self.subTest(name=name, kind=kind, bootstrap=bootstrap):
                query = self.query(name, kind)
                answer = tun_dns_fixture.dns_response(query, bootstrap)
                self.assertEqual(struct.unpack_from('!H', answer, 6)[0], int(expected_ttl is not None))
                if expected_ttl is not None:
                    self.assertEqual(struct.unpack_from('!I', answer, len(query)+6)[0], expected_ttl)

    def test_managed_direct_probe_delegates_dns_and_preserves_http_target(self):
        for bound_type, bound in ((1, b'\x7f\x00\x00\x01'),
                                  (4, b'\0'*16),
                                  (3, b'\x09localhost')):
            with self.subTest(bound_type=bound_type):
                connection = MagicMock()
                connection.recv.side_effect = [
                    b'\x05', b'\x00', bytes([5, 0, 0, bound_type]),
                    *([bound[:1], bound[1:]+b'\0\0'] if bound_type == 3 else [bound+b'\0\0']),
                ]
                connection.makefile.return_value = io.BytesIO(
                    b'HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok')
                with patch.object(linux_tun_test.socket, 'create_connection') as connect:
                    connect.return_value.__enter__.return_value = connection
                    self.assertEqual(linux_tun_test.socks_http(
                        '127.0.0.1', 7898, 'http://updates.fixture.test:8080/subscription.yaml?test=1'), b'ok')
                self.assertEqual(connection.sendall.call_args_list[0].args[0], b'\x05\x01\x00')
                self.assertEqual(connection.sendall.call_args_list[1].args[0],
                                 b'\x05\x01\x00\x03\x14updates.fixture.test\x1f\x90')
                self.assertEqual(connection.sendall.call_args_list[2].args[0],
                                 b'GET /subscription.yaml?test=1 HTTP/1.1\r\n'
                                 b'Host: updates.fixture.test:8080\r\nConnection: close\r\n\r\n')

    def test_managed_direct_probe_rejects_refused_and_truncated_tunnels(self):
        for fragments, expected in (([b'\x05\xff'], RuntimeError),
                                    ([b'\x05\x00', b'\x05\x05\x00\x01'], RuntimeError),
                                    ([b'\x05\x00', b''], EOFError)):
            with self.subTest(fragments=fragments):
                connection = MagicMock()
                connection.recv.side_effect = fragments
                with patch.object(linux_tun_test.socket, 'create_connection') as connect:
                    connect.return_value.__enter__.return_value = connection
                    with self.assertRaises(expected):
                        linux_tun_test.socks_http('127.0.0.1', 7898, 'http://updates.fixture.test/')
                connection.makefile.assert_not_called()


class TunIpv6LifecycleTests(unittest.TestCase):
    def test_protected_observed_ipv6_routes_require_the_corresponding_warning(self):
        for kind in ('tun', 'other'):
            for warning in (False, True):
                with self.subTest(kind=kind, warning=warning):
                    current = {'uid': 0, 'ipv6': {'state': 'observed', 'kind': kind}}
                    routes = {'warnings': ['tun_ipv6_route_bypass'] if warning else []}
                    with patch.object(tun_ipv6_lifecycle.subprocess, 'run') as probe:
                        if warning == (kind == 'other'):
                            tun_ipv6_lifecycle.check_protected_ipv6_route(routes, current)
                        else:
                            with self.assertRaises(AssertionError):
                                tun_ipv6_lifecycle.check_protected_ipv6_route(routes, current)
                        probe.assert_not_called()

    def test_protected_unknown_ipv6_requires_an_independent_unreachable_route(self):
        current = {'uid': 1000, 'ipv6': {'state': 'unknown', 'reason': 'tcp_route_unavailable'}}
        result = subprocess.CompletedProcess([], 2, '', 'RTNETLINK answers: Network is unreachable\n')
        with patch.object(tun_ipv6_lifecycle.subprocess, 'run', return_value=result) as probe:
            tun_ipv6_lifecycle.check_protected_ipv6_route({'warnings': []}, current)
        self.assertEqual(probe.call_args.args[0], [
            'ip', '-j', '-6', 'route', 'get', '2606:4700:4700::1111',
            'uid', '1000', 'ipproto', 'tcp', 'dport', '443',
        ])
        self.assertEqual(probe.call_args.kwargs['env']['LC_ALL'], 'C')
        self.assertEqual(current['ipv6'], {'state': 'unknown', 'reason': 'tcp_route_unavailable'})

    def test_unknown_ipv6_cannot_pass_on_permission_errors_or_a_changed_route(self):
        current = {'uid': 0, 'ipv6': {'state': 'unknown', 'reason': 'tcp_route_unavailable'}}
        for code, output, error in (
                (0, '[{"dev":"uplink"}]', ''),
                (0, '[{"dev":"CorRootTest"}]', ''),
                (1, '', 'ip: command not found'),
                (2, '', 'RTNETLINK answers: Permission denied'),
                (2, '[{"dev":"uplink"}]', 'Network is unreachable')):
            with self.subTest(code=code, output=output, error=error), \
                    patch.object(tun_ipv6_lifecycle.subprocess, 'run',
                                 return_value=subprocess.CompletedProcess([], code, output, error)):
                with self.assertRaisesRegex(AssertionError, 'unconfirmed'):
                    tun_ipv6_lifecycle.check_protected_ipv6_route({'warnings': []}, current)

    def test_invalid_ipv6_samples_and_unexpected_warnings_remain_failures(self):
        samples = (
            {'state': 'observed'},
            {'state': 'unknown', 'reason': 'route_query_timeout'},
            {'state': 'unknown', 'reason': 'ip_command_unavailable'},
        )
        for sample in samples:
            with self.subTest(sample=sample), \
                    patch.object(tun_ipv6_lifecycle.subprocess, 'run') as probe:
                with self.assertRaises(AssertionError):
                    tun_ipv6_lifecycle.check_protected_ipv6_route(
                        {'warnings': []}, {'uid': 0, 'ipv6': sample})
                probe.assert_not_called()
        result = subprocess.CompletedProcess([], 2, '', 'RTNETLINK answers: Network is unreachable\n')
        with patch.object(tun_ipv6_lifecycle.subprocess, 'run', return_value=result), \
                self.assertRaises(AssertionError):
            tun_ipv6_lifecycle.check_protected_ipv6_route(
                {'warnings': ['tun_ipv6_route_bypass']},
                {'uid': 0, 'ipv6': {'state': 'unknown', 'reason': 'tcp_route_unavailable'}})


class UbuntuVmTests(unittest.TestCase):
    def test_vm_tools_use_the_same_signed_https_sources_for_update_and_install(self):
        standard = 'https://archive.ubuntu.com/ubuntu'
        ports = 'https://ports.ubuntu.com/ubuntu-ports'
        for version, codename, arch, archive in (
                ('22.04', 'jammy', 'arm64', ports),
                ('24.04', 'noble', 'x64', standard),
                ('24.04', 'noble', 'arm64', ports),
                ('26.04', 'resolute', 'arm64', standard)):
            with self.subTest(version=version, arch=arch):
                release = {'ID': 'ubuntu', 'VERSION_ID': version}

                def check_update(arguments, timeout):
                    source = next(value for value in arguments if value.startswith('Dir::Etc::sourcelist='))
                    sources = Path(source.split('=', 1)[1]).read_text().splitlines()
                    self.assertEqual(len(sources), 3)
                    self.assertIn(f'{archive} {codename} ', sources[0])
                    self.assertIn(f'{archive} {codename}-updates ', sources[1])
                    security = ports if archive == ports else 'https://security.ubuntu.com/ubuntu'
                    self.assertIn(f'{security} {codename}-security ', sources[2])
                    self.assertTrue(all('signed-by=/usr/share/keyrings/ubuntu-archive-keyring.gpg'
                                        in row for row in sources))
                    self.assertIn('APT::Update::Error-Mode=any', arguments)
                    self.assertIn('Dir::Etc::sourceparts=-', arguments)
                    self.assertEqual(arguments[-1], 'update')
                    self.assertEqual(timeout, 360)

                with patch.dict(os.environ, {'GITHUB_ACTIONS': 'true'}), \
                        patch.object(linux_apt.platform, 'freedesktop_os_release', return_value=release), \
                        patch.object(linux_apt, 'host_arch', return_value=arch), \
                        patch.object(linux_apt, 'privileged', side_effect=check_update) as update, \
                        patch.object(linux_apt, 'install') as install:
                    linux_apt.install_vm_tools(['qemu-system'])
                install.assert_called_once_with(['qemu-system', 'qemu-utils', 'cloud-image-utils'],
                                                1200, True, options=update.call_args.args[0][:-3])

    def test_vm_tools_retry_the_signed_index_before_installing(self):
        failure = subprocess.CalledProcessError(100, ['apt-get', 'update'])
        release = {'ID': 'ubuntu', 'VERSION_ID': '24.04'}
        for results, success in (([failure, None], True), ([failure]*3, False)):
            with self.subTest(success=success), \
                    patch.dict(os.environ, {'GITHUB_ACTIONS': 'true'}), \
                    patch.object(linux_apt.platform, 'freedesktop_os_release', return_value=release), \
                    patch.object(linux_apt, 'host_arch', return_value='x64'), \
                    patch.object(linux_apt, 'privileged', side_effect=results) as update, \
                    patch.object(linux_apt.time, 'sleep') as sleep, \
                    patch.object(linux_apt, 'install') as install:
                if success:
                    linux_apt.install_vm_tools(['qemu-system-x86'])
                    install.assert_called_once()
                else:
                    with self.assertRaises(subprocess.CalledProcessError):
                        linux_apt.install_vm_tools(['qemu-system-x86'])
                    install.assert_not_called()
                self.assertEqual(update.call_count, len(results))
                self.assertEqual([call.args for call in sleep.call_args_list], [(5,), (15,)][:len(results)-1])
                self.assertTrue(all(call == update.call_args for call in update.call_args_list))

    def test_apt_sources_use_native_official_suites(self):
        for arch, native, base in (
                ('arm64', 'arm64', 'https://ports.ubuntu.com/ubuntu-ports'),
                ('x64', 'amd64', 'https://archive.ubuntu.com/ubuntu')):
            with self.subTest(arch=arch):
                sources = ubuntu_vm_environment.sources(arch).splitlines()
                self.assertEqual(len(sources), 3)
                for source, suite in zip(sources, ('focal', 'focal-updates', 'focal-security')):
                    origin = 'https://security.ubuntu.com/ubuntu' if arch == 'x64' and suite == 'focal-security' else base
                    self.assertTrue(source.startswith('deb [arch=' + native + ' signed-by='))
                    self.assertIn(f'] {origin} {suite} main universe restricted multiverse', source)

    def test_vm_ssh_retries_transient_timeouts_before_the_boot_deadline(self):
        clock = [0.0]
        attempts = []
        process = MagicMock()
        process.poll.return_value = None

        def execute(command, **kwargs):
            attempts.append(kwargs['timeout'])
            clock[0] += 1
            if len(attempts) == 1:
                raise subprocess.TimeoutExpired(command, kwargs['timeout'])
            return subprocess.CompletedProcess(command, 1 if len(attempts) == 2 else 0)

        def sleep(seconds):
            clock[0] += seconds

        with patch.object(linux_ci.time, 'monotonic', side_effect=lambda: clock[0]), \
                patch.object(linux_ci.time, 'sleep', side_effect=sleep), \
                patch.object(linux_ci.subprocess, 'run', side_effect=execute):
            linux_ci.wait_vm_ssh(process, ['ssh', 'guest'], timeout=30)
        self.assertEqual(attempts, [15, 15, 15])

    def test_vm_ssh_never_outlives_the_total_deadline_or_a_dead_guest(self):
        clock = [0.0]
        process = MagicMock()
        process.poll.return_value = None

        def execute(command, **kwargs):
            clock[0] += kwargs['timeout']
            raise subprocess.TimeoutExpired(command, kwargs['timeout'])

        def sleep(seconds):
            clock[0] += seconds

        with patch.object(linux_ci.time, 'monotonic', side_effect=lambda: clock[0]), \
                patch.object(linux_ci.time, 'sleep', side_effect=sleep), \
                patch.object(linux_ci.subprocess, 'run', side_effect=execute) as commands:
            with self.assertRaisesRegex(TimeoutError, 'SSH-ready'):
                linux_ci.wait_vm_ssh(process, ['ssh', 'guest'], timeout=18)
            self.assertEqual(clock[0], 18)
            self.assertEqual(commands.call_count, 1)
            process.poll.return_value = 1
            with self.assertRaisesRegex(RuntimeError, 'exited during boot'):
                linux_ci.wait_vm_ssh(process, ['ssh', 'guest'])
            self.assertEqual(commands.call_count, 1)

    def test_vm_ssh_detects_terminal_boot_failure_only_in_current_console_output(self):
        process = MagicMock()
        process.poll.return_value = None
        with tempfile.TemporaryDirectory() as temporary:
            console = Path(temporary)/'serial.log'
            old_boot = b'You are in emergency mode.\r\n'
            console.write_bytes(old_boot + b'Booting Fedora Linux')
            with patch.object(linux_ci.subprocess, 'run',
                              return_value=subprocess.CompletedProcess(['ssh'], 0)) as attempt:
                with self.assertRaisesRegex(RuntimeError, 'entered emergency mode'):
                    linux_ci.wait_vm_ssh(process, ['ssh'], console=console)
                attempt.assert_not_called()
                linux_ci.wait_vm_ssh(process, ['ssh'], console=console, console_offset=len(old_boot))
                attempt.assert_called_once()
                with console.open('ab') as stream:
                    stream.write(b'\nKernel panic - not syncing: fixture')
                with self.assertRaisesRegex(RuntimeError, 'reported a kernel panic'):
                    linux_ci.wait_vm_ssh(process, ['ssh'], console=console, console_offset=len(old_boot))
                self.assertEqual(attempt.call_count, 1)
                console.write_bytes(b'Generating "/run/initramfs/rdsosreport.txt"\r\n'
                                    b'Entering emergency mode. Exit the shell to continue.\r\n')
                with self.assertRaisesRegex(RuntimeError, 'entered emergency mode'):
                    linux_ci.wait_vm_ssh(process, ['ssh'], console=console)
                self.assertEqual(attempt.call_count, 1)

    def test_vm_reboot_checks_a_fresh_ssh_connection_and_rejects_the_previous_boot(self):
        guest = object.__new__(linux_ci.VmGuest)
        guest.target = linux_ci.target_for('debian', '13', 'x64')
        guest.ssh = ['ssh', '-o', 'ControlPath=existing', 'guest']
        guest.process = MagicMock()
        with tempfile.TemporaryDirectory() as temporary, \
                patch.object(guest, 'output', return_value='previous-boot\n'), \
                patch.object(guest, 'remote') as remote, \
                patch.object(guest, 'close_ssh') as close, \
                patch.object(linux_ci, 'wait_vm_ssh') as ready, \
                patch.object(guest, 'wait_cloud_init') as cloud_init:
            guest.console_path = Path(temporary)/'serial.log'
            guest.console_path.write_bytes(b'earlier boot')
            guest.reboot()
        close.assert_called_once_with()
        self.assertEqual(ready.call_args.args, (
            guest.process, ['ssh', '-o', 'ControlPath=none', '-o', 'ControlPath=existing', 'guest']))
        self.assertIn('test "$boot_id" != previous-boot', ready.call_args.kwargs['ready_command'])
        self.assertEqual(ready.call_args.kwargs['console_offset'], len(b'earlier boot'))
        self.assertIn('systemctl reboot', remote.call_args_list[0].args[0])
        cloud_init.assert_called_once_with()

    def test_fedora_uki_retains_the_official_gpt_geometry(self):
        guest = object.__new__(linux_ci.VmGuest)
        guest.target = linux_ci.target_for('fedora', '45', 'arm64')
        with tempfile.TemporaryDirectory() as temporary, patch.object(linux_ci, 'run') as command:
            guest.directory = Path(temporary)
            guest.disk = guest.directory/'disk.qcow2'
            guest.cloud_disk(guest.directory/'upstream.qcow2', 'ssh-ed25519 fixture')
            self.assertEqual(command.call_args.args[0][-1], guest.disk)
            user = json.loads((guest.directory/'user-data').read_text().split('\n', 1)[1])
            self.assertEqual(user['growpart'], {'mode': 'off'})
            self.assertIs(user['resize_rootfs'], False)

    def test_fedora_cloud_seed_preserves_the_image_hostname(self):
        guest = object.__new__(linux_ci.VmGuest)
        with tempfile.TemporaryDirectory() as temporary, patch.object(linux_ci, 'run'):
            guest.directory = Path(temporary)
            guest.disk = guest.directory/'disk.qcow2'
            for suite, release in (('fedora', '44'), ('debian', '12')):
                with self.subTest(suite=suite):
                    guest.target = linux_ci.target_for(suite, release, 'x64')
                    guest.cloud_disk(guest.directory/'upstream.qcow2', 'fixture-public-key')
                    user = json.loads((guest.directory/'user-data').read_text().split('\n', 1)[1])
                    metadata = (guest.directory/'meta-data').read_text()
                    self.assertEqual(user.get('preserve_hostname', False), suite == 'fedora')
                    self.assertEqual('local-hostname:' in metadata, suite != 'fedora')

    def test_fedora_uki_grows_only_the_verified_root_after_boot(self):
        guest = object.__new__(linux_ci.VmGuest)
        guest.monitor_path = Path('/private/guest/qmp.sock')
        with patch.object(guest, 'output', return_value='/dev/vda2 btrfs\n'), \
                patch.object(guest, 'remote') as remote, patch('linux_vm_monitor.Monitor') as monitor:
            guest.expand_fedora_uki_disk()
        monitor.assert_called_once_with(guest.monitor_path)
        monitor.return_value.execute.assert_called_once_with(
            'block_resize', {'device': 'compatdisk', 'size': 24 * 1024**3})
        monitor.return_value.close.assert_called_once_with()
        self.assertIn('sudo growpart /dev/vda 2 && sudo btrfs filesystem resize max /', remote.call_args.args[0])
        with patch.object(guest, 'output', return_value='/dev/vdb2 btrfs\n'), \
                patch.object(guest, 'remote') as remote, patch('linux_vm_monitor.Monitor') as monitor:
            with self.assertRaisesRegex(RuntimeError, 'unexpected root layout'):
                guest.expand_fedora_uki_disk()
            monitor.assert_not_called()
            remote.assert_not_called()

    def test_vm_accepts_cloud_init_recoverable_errors_only_after_completion(self):
        for code, status, fatal in ((2, 'done', False), (2, 'error', True),
                                    (1, 'done', True), (124, 'running', True)):
            with self.subTest(code=code, status=status), tempfile.TemporaryDirectory() as temporary:
                guest = object.__new__(linux_ci.VmGuest)
                guest.target = linux_ci.target_for('fedora', '44', 'x64')
                guest.directory = Path('official-image')
                text = f'status: {status}\nrecoverable_errors:\n  WARNING: test warning\n'
                failure = subprocess.CalledProcessError(code, ['cloud-init'], output=text, stderr='')
                with patch.object(linux_ci, 'REPORT', Path(temporary)), \
                        patch.object(guest, 'remote', side_effect=failure) as command:
                    if fatal:
                        with self.assertRaises(subprocess.CalledProcessError):
                            guest.wait_cloud_init()
                    else:
                        guest.wait_cloud_init()
                self.assertIn('cloud-init status --wait --long', command.call_args.args[0])
                self.assertEqual((Path(temporary)/'official-image-cloud-init-status.txt').read_text(), text)

    @unittest.skipUnless(sys.platform == 'linux', 'Linux KVM device API')
    def test_kvm_requires_successful_vm_creation(self):
        import fcntl

        with patch.object(linux_ci, 'open', create=True) as open_device, \
                patch.object(fcntl, 'ioctl', side_effect=[linux_ci.KVM_API_VERSION, 73]) as ioctl, \
                patch.object(linux_ci.os, 'close') as close_fd:
            device = open_device.return_value.__enter__.return_value
            self.assertTrue(linux_ci.kvm_available())
            open_device.assert_called_once_with('/dev/kvm', 'r+b')
            self.assertEqual(ioctl.call_args_list, [
                call(device, linux_ci.KVM_GET_API_VERSION), call(device, linux_ci.KVM_CREATE_VM, 0),
            ])
            close_fd.assert_called_once_with(73)
            open_device.return_value.__exit__.assert_called_once()

            ioctl.side_effect = [linux_ci.KVM_API_VERSION, PermissionError('KVM_CREATE_VM denied')]
            with contextlib.redirect_stdout(io.StringIO()) as log:
                self.assertFalse(linux_ci.kvm_available())
            self.assertIn('KVM_CREATE_VM denied', log.getvalue())
            close_fd.assert_called_once()

            open_device.side_effect = FileNotFoundError('/dev/kvm is absent')
            with contextlib.redirect_stdout(io.StringIO()) as log:
                self.assertFalse(linux_ci.kvm_available())
            self.assertIn('/dev/kvm is absent', log.getvalue())

    def test_arm_vm_adds_desktop_resources_only_for_desktop_validation(self):
        for suite, release, needs_gpu, kvm in (
            ('ubuntu', '20.04', False, False), ('debian', '13', True, False),
            ('opensuse', '16.0', True, False), ('debian', '13', True, True),
            ('fedora', '44', True, False), ('fedora', '45', True, False),
            ('fedora', '45', True, True),
            ('pop', '24.04', True, False), ('pop', '24.04', False, False),
        ):
            with self.subTest(suite=suite, desktop=needs_gpu, kvm=kvm), \
                    tempfile.TemporaryDirectory() as temporary:
                directory = Path(temporary)
                target = replace(linux_ci.target_for(suite, release, 'x64'), arch='arm64',
                                 full_desktop=needs_gpu,
                                 writable_arm_uefi=(suite, release) in (('fedora', '45'), ('pop', '24.04')))

                def create_key(command, **kwargs):
                    if command[0] == 'ssh-keygen':
                        Path(command[-1]).with_suffix('.pub').write_text('fixture public key')

                with patch.object(linux_ci, 'REPORT', directory), \
                        patch.object(linux_ci, 'host_arch', return_value='arm64'), \
                        patch.object(linux_ci.os, 'sched_getaffinity', return_value={0, 1, 2, 3}), \
                        patch.object(linux_ci, 'run', side_effect=create_key), \
                        patch.object(linux_ci.socket, 'socket') as socket, \
                        patch.object(linux_ci.shutil, 'copyfile') as copy_firmware, \
                        patch.object(linux_ci.VmGuest, 'cloud_disk', return_value=directory/'seed.img'), \
                        patch.object(linux_ci.VmGuest, 'expand_fedora_uki_disk') as expand, \
                        patch('linux_vm_monitor.SoftwareDisplay'), \
                        patch('pop_live_install.install') as install_iso, \
                        patch.object(linux_ci.subprocess, 'Popen') as boot, \
                        patch.object(linux_ci, 'wait_vm_ssh'), \
                        patch.object(linux_ci.VmGuest, 'wait_cloud_init'), \
                        patch.object(linux_ci.VmGuest, 'output', side_effect=[
                            'aarch64\n', f'{target.os_release_id}\n{target.os_release_version}\n',
                            '5.4.0-fixture\n']):
                    socket.return_value.__enter__.return_value.getsockname.return_value = ('127.0.0.1', 4321)
                    guest = linux_ci.VmGuest(directory/'base.qcow2', directory, 'fixture', target,
                                             kvm=kvm, timings={})
                    guest.console.close()
                command = boot.call_args.args[0]
                machine = 'virt,gic-version=host,accel=kvm' if kvm else 'virt,accel=tcg'
                cpu = 'host' if kvm else 'cortex-a72'
                self.assertEqual(command[:5], ['qemu-system-aarch64', '-machine', machine, '-cpu', cpu])
                self.assertIn(f'COR_LINUX_VM_ACCELERATION={"kvm" if kvm else "tcg"} ', guest.environment)
                self.assertIn(f'COR_CI_EXTENDED_TESTS={str(needs_gpu).lower()} ', guest.environment)
                if target.writable_arm_uefi:
                    variables = guest.directory/'aavmf-vars.fd'
                    copy_firmware.assert_called_once_with(Path('/usr/share/AAVMF/AAVMF_VARS.fd'), variables)
                    self.assertNotIn('-bios', command)
                    self.assertIn('if=pflash,format=raw,readonly=on,file=/usr/share/AAVMF/AAVMF_CODE.fd',
                                  command)
                    self.assertIn(f'if=pflash,format=raw,file={variables}', command)
                else:
                    copy_firmware.assert_not_called()
                    self.assertIn('/usr/share/qemu-efi-aarch64/QEMU_EFI.fd', command)
                if (suite, release) == ('fedora', '45') and not kvm:
                    self.assertEqual(command[command.index('-smbios') + 1],
                                     'type=11,value=io.systemd.stub.kernel-cmdline-extra='
                                     'systemd.default_device_timeout_sec=180')
                else:
                    self.assertNotIn('-smbios', command)
                if (suite, release) == ('fedora', '45'):
                    expand.assert_called_once_with()
                    self.assertTrue(any('if=virtio,id=compatdisk' in argument for argument in command))
                else:
                    expand.assert_not_called()
                if suite == 'pop':
                    install_iso.assert_called_once()
                    self.assertEqual(install_iso.call_args.kwargs['architecture'], 'aarch64')
                    self.assertNotIn('-vga', command)
                    self.assertNotIn('virtio-gpu-pci', command)
                    self.assertEqual(command.count('virtio-gpu-gl-pci'), int(needs_gpu))
                else:
                    install_iso.assert_not_called()
                    self.assertEqual('virtio-gpu-pci' in command, needs_gpu)
                self.assertEqual(command[command.index('-qmp')+1],
                                 f'unix:{guest.monitor_path},server=on,wait=off')
                self.assertEqual(command[command.index('-display')+1],
                                 'sdl,gl=on' if suite == 'pop' and needs_gpu else 'none')
                self.assertEqual(command[command.index('-smp')+1], '4' if kvm or needs_gpu else '2')

    def test_mint_automatic_boot_preserves_the_image_uuid_and_rejects_non_casper_media(self):
        source = ('menuentry "Start Linux Mint" {\n'
                  '  linux /casper/vmlinuz boot=casper uuid=fixture username=mint '
                  'iso-scan/filename=${iso_path} quiet splash --\n'
                  '  initrd /casper/initrd.lz\n}\n')
        config = linux_mint_install.automatic_grub(source)
        self.assertIn('boot=casper uuid=fixture username=mint automatic-ubiquity', config)
        self.assertIn('file=/cdrom/preseed/cor.cfg', config)
        self.assertIn('initrd /casper/initrd.lz', config)
        self.assertIn('systemd.journald.forward_to_console=1', config)
        self.assertNotIn('debug-ubiquity', config)
        self.assertNotIn('iso-scan/filename', config)
        self.assertNotIn('quiet splash', config)
        with self.assertRaisesRegex(ValueError, 'expected Casper boot menu'):
            linux_mint_install.automatic_grub('linux /boot/vmlinuz boot=live --')

    def test_mint_installer_derives_new_config_from_read_only_grub(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            original = directory/'signed.iso'
            source = 'linux /casper/vmlinuz boot=casper quiet splash --\n'

            def xorriso(arguments, **kwargs):
                if '-extract' in arguments:
                    extracted = arguments[-1]
                    extracted.write_text(source)
                    extracted.chmod(0o444)
                else:
                    replacement = arguments[arguments.index('-map') + 1]
                    self.assertIn('automatic-ubiquity', replacement.read_text())
                    arguments[arguments.index('-outdev') + 1].write_bytes(b'installer')

            with patch.object(linux_mint_install, 'run', side_effect=xorriso), \
                    patch.object(linux_mint_install.subprocess, 'check_output', return_value='hashed\n'):
                media = linux_mint_install.installation_media(original, directory, 'public key')
            extracted = directory/'source-grub.cfg'
            self.assertEqual(extracted.read_text(), source)
            self.assertEqual(extracted.stat().st_mode & 0o777, 0o444)
            self.assertIn('d-i netcfg/enable boolean false', (directory/'preseed/cor.cfg').read_text())
            self.assertEqual(media.read_bytes(), b'installer')

    def test_mint_installer_requires_completion_and_only_reboots_the_installed_disk(self):
        cases = [
            ('', 'did not finish'),
            ('cor-mint-installer-prompt', 'required manual input'),
            ('cor-mint-installer-failure', 'unrecoverable error'),
            (linux_mint_install.INSTALL_MARKER+'\ncor-mint-finish-failure', 'could not provision'),
            (linux_mint_install.INSTALL_MARKER, None),
        ]
        for serial_lines, failure in cases:
            with self.subTest(serial_lines=serial_lines), tempfile.TemporaryDirectory() as temporary:
                directory = Path(temporary)
                original = directory/'signed.iso'
                derived = directory/'installer.iso'
                original.touch()
                derived.touch()
                console = directory/'installer.log'

                def boot(arguments, **kwargs):
                    self.assertEqual(arguments[:2], ['qemu-system-x86_64', '-serial'])
                    self.assertIn('-no-reboot', arguments)
                    self.assertEqual(arguments[arguments.index('-nic') + 1], 'none')
                    self.assertNotIn('-netdev', arguments)
                    self.assertIn(derived, arguments)
                    self.assertFalse(original.exists())
                    kwargs['stdout'].write(serial_lines+'\n')

                with patch.object(linux_mint_install, 'installation_media', return_value=derived), \
                        patch.object(linux_mint_install, 'run', side_effect=boot):
                    args = (original, directory, 'public key',
                            ['qemu-system-x86_64', '-serial', 'stdio'], console)
                    if failure is None:
                        linux_mint_install.install(*args)
                    else:
                        with self.assertRaisesRegex(RuntimeError, failure):
                            linux_mint_install.install(*args)
                self.assertEqual(derived.exists(), failure is not None)
        guest = object.__new__(linux_ci.VmGuest)
        guest.target = linux_ci.target_for('linuxmint', '22.3', 'x64')
        with patch.object(guest, 'remote') as command:
            guest.wait_cloud_init()
        command.assert_not_called()

    def test_arch_desktop_setup_does_not_require_a_fixed_os_version(self):
        import linux_gnome_login

        report = {}
        desktop = linux_desktop_login.GNOME_WAYLAND
        with patch.object(linux_desktop_login, 'run') as execute, \
                patch.object(linux_desktop_login, 'install') as install, \
                patch.object(linux_desktop_login, 'native_gnome_session', return_value='gnome'), \
                patch.object(linux_gnome_login, 'install') as probe, \
                patch.object(linux_desktop_login, 'boot_id', return_value='fixture-boot'), \
                patch.object(linux_desktop_login, 'sha256', return_value='fixture-digest'), \
                patch.object(Path, 'read_text', return_value='Exec=clash-of-rust\n'):
            linux_desktop_login.prepare(report, desktop, {'ID': 'arch'})
        install.assert_not_called()
        probe.assert_called_once_with(linux_desktop_login.as_user)
        self.assertEqual(execute.call_args_list[0], call(['sudo', 'systemctl', 'mask', 'sleep.target']))
        self.assertTrue(any(call.args[0] == ['sudo', 'tee', '/etc/gdm/custom.conf']
                            for call in execute.call_args_list))
        self.assertEqual(report, {'menu_sha256': 'fixture-digest', 'boot_id': 'fixture-boot'})

    def test_ubuntu_desktop_uses_its_packaged_gdm_configuration(self):
        import linux_gnome_login

        for release, backend in (('20.04', 'false'), ('22.04', 'false'),
                                 ('24.04', 'false'), ('26.04', 'true')):
            identity = {'ID': 'ubuntu', 'VERSION_ID': release}
            desktop = linux_desktop_login.desktop_for_release(identity)
            with self.subTest(release=release), \
                    patch.object(linux_desktop_login, 'run') as execute, \
                    patch.object(linux_desktop_login, 'install') as install, \
                    patch.object(linux_desktop_login, 'native_gnome_session', return_value='gnome') as session, \
                    patch.object(linux_gnome_login, 'install'), \
                    patch.object(linux_desktop_login, 'boot_id', return_value='fixture-boot'), \
                    patch.object(linux_desktop_login, 'sha256', return_value='fixture-digest'), \
                    patch.object(Path, 'read_text', return_value='Exec=clash-of-rust\n'):
                linux_desktop_login.prepare({}, desktop, identity)
            packages = install.call_args.args[0]
            self.assertIn('gdm3', packages)
            appindicator = ('gnome-shell-ubuntu-extensions' if release == '26.04'
                            else 'gnome-shell-extension-appindicator')
            self.assertIn(appindicator, packages)
            self.assertEqual('xserver-xorg' in packages, backend == 'false')
            directory = 'wayland-sessions' if backend == 'true' else 'xsessions'
            session.assert_called_once_with(Path('/usr/share')/directory, desktop)
            config, = (call.kwargs['input'] for call in execute.call_args_list
                       if call.args[0] == ['sudo', 'tee', '/etc/gdm3/custom.conf'])
            self.assertIn(f'WaylandEnable={backend}\n', config)
        self.assertIsNone(linux_desktop_login.desktop_for_release({'ID': 'ubuntu', 'VERSION_ID': '16.04'}))

    def test_ubuntu_gnome_shell_startup_budget_is_limited_to_disposable_arm64_tcg_guests(self):
        dropin = Path('/etc/systemd/user/org.gnome.Shell@x11.service.d/90-cor-compatibility-tcg.conf')
        for arch, acceleration, guest, disposable, expected in (
                ('aarch64', 'tcg', 'true', True, True),
                ('aarch64', 'kvm', 'true', True, False),
                ('aarch64', 'tcg', 'true', False, False),
                ('aarch64', 'tcg', 'false', True, False),
                ('x86_64', 'tcg', 'true', True, False)):
            with self.subTest(arch=arch, acceleration=acceleration, guest=guest, disposable=disposable), \
                    patch.dict(os.environ, {'COR_LINUX_VM_ACCELERATION': acceleration, 'COR_LINUX_GUEST': guest}), \
                    patch.object(linux_desktop_login, 'run') as execute, \
                    patch.object(linux_desktop_login, 'install_login_dependencies'), \
                    patch.object(linux_desktop_login, 'native_gnome_session', return_value='gnome'), \
                    patch.object(linux_desktop_login, 'is_disposable_test_environment',
                                 return_value=disposable), \
                    patch.object(linux_desktop_login.platform, 'machine', return_value=arch), \
                    patch.object(linux_desktop_login, 'boot_id', return_value='fixture-boot'), \
                    patch.object(linux_desktop_login, 'sha256', return_value='fixture-digest'), \
                    patch.object(Path, 'read_text', return_value='Exec=clash-of-rust\n'):
                linux_desktop_login.prepare({}, linux_desktop_login.UBUNTU_GNOME,
                                            {'ID': 'ubuntu', 'VERSION_ID': '24.04'})
                overrides = [call.kwargs['input'] for call in execute.call_args_list
                             if call.args[0] == ['sudo', 'tee', dropin]]
                self.assertEqual(overrides, ['[Service]\nTimeoutStartSec=360s\n'] if expected else [])

    def test_fedora_uses_the_gnome_template_for_the_tcg_login_budget(self):
        dropin = Path('/etc/systemd/user/org.gnome.Shell@.service.d/90-cor-compatibility-tcg.conf')
        with patch.dict(os.environ, {'COR_LINUX_VM_ACCELERATION': 'tcg', 'COR_LINUX_GUEST': 'true'}), \
                patch.object(linux_desktop_login.platform, 'machine', return_value='aarch64'), \
                patch.object(linux_desktop_login, 'is_disposable_test_environment', return_value=True), \
                patch.object(linux_desktop_login, 'run') as execute:
            linux_desktop_login.configure_gnome_tcg_budget(linux_desktop_login.GNOME_WAYLAND, 'fedora')
        self.assertEqual(execute.call_args.args[0], ['sudo', 'tee', dropin])
        self.assertEqual(execute.call_args.kwargs['input'], '[Service]\nTimeoutStartSec=360s\n')

    def test_debian_desktop_setup_installs_screenshot_tool(self):
        for version in ('12', '13'):
            with self.subTest(version=version), \
                    patch.object(linux_desktop_login, 'run'), \
                    patch.object(linux_desktop_login, 'install') as install, \
                    patch.object(linux_desktop_login, 'boot_id', return_value='fixture-boot'), \
                    patch.object(linux_desktop_login, 'sha256', return_value='fixture-digest'), \
                    patch.object(Path, 'read_text', return_value='Exec=clash-of-rust\n'):
                linux_desktop_login.prepare({}, linux_desktop_login.GNOME,
                                            {'ID': 'debian', 'VERSION_ID': version})
                packages = install.call_args.args[0]
                self.assertIn('gnome-screenshot', packages)
                self.assertEqual('gnome-session-xsession' in packages, version == '13')

    def test_bookworm_desktop_preserves_initrd_only_for_the_expected_apt_plan(self):
        desktop_packages = ('Inst fuse3:arm64 (3.14.0-4 Debian:12/oldstable [arm64])\n'
                            'Inst gdm3 (43.0-3 Debian:12/oldstable [arm64])\n')
        for initrd_ok, output, expected in (
                (True, desktop_packages, True),
                (True, desktop_packages + 'Inst linux-image-arm64 (6.1 Debian:12 [arm64])\n', False),
                (True, desktop_packages + 'Inst udev [252.38] (252.39 Debian:12 [arm64])\n', False),
                (True, desktop_packages + 'Remv fuse [2.9.9]\n', False),
                (True, desktop_packages.splitlines()[1], False),
                (False, desktop_packages, False)):
            with self.subTest(initrd_ok=initrd_ok, output=output), \
                    patch.object(Path, 'stat', return_value=MagicMock(st_mode=stat.S_IFREG,
                                                                    st_size=int(initrd_ok))), \
                    patch.object(linux_desktop_login, 'run', return_value=MagicMock(stdout=output)) as execute:
                self.assertEqual(linux_desktop_login.bookworm_desktop_needs_only_new_packages(['gdm3']), expected)
                if initrd_ok:
                    self.assertEqual(execute.call_args.args[0][-4:],
                                     ['--simulate', '--no-install-recommends', 'install', 'gdm3'])
                else:
                    execute.assert_not_called()

    def test_bookworm_desktop_restores_initramfs_configuration_when_install_exits(self):
        failure = subprocess.CalledProcessError(1, ['apt-get', 'install'])
        environment = {'COR_LINUX_GUEST': 'true', 'GITHUB_ACTIONS': 'true'}
        for acceleration, release, safe_plan, error, override in (
                ('tcg', '12', True, None, True),
                ('tcg', '12', True, failure, True),
                ('tcg', '12', False, None, False),
                ('tcg', '13', True, None, False),
                ('kvm', '12', True, None, False)):
            with self.subTest(acceleration=acceleration, release=release, safe_plan=safe_plan, error=error), \
                    tempfile.TemporaryDirectory() as temporary, \
                    patch.dict(os.environ, dict(environment, COR_LINUX_VM_ACCELERATION=acceleration)), \
                    patch.object(linux_desktop_login.platform, 'machine', return_value='aarch64'), \
                    patch.object(linux_desktop_login, 'bookworm_desktop_needs_only_new_packages',
                                 return_value=safe_plan), \
                    patch.object(linux_desktop_login, 'install', side_effect=error) as install, \
                    patch.object(linux_desktop_login, 'run') as execute:
                config = Path(temporary)/'update-initramfs.conf'
                original = b'update_initramfs=yes\n'
                config.write_bytes(original)
                with patch.object(linux_desktop_login, 'INITRAMFS_CONFIG', config):
                    if error:
                        with self.assertRaises(subprocess.CalledProcessError):
                            linux_desktop_login.install_login_dependencies(
                                linux_desktop_login.GNOME, {'ID': 'debian', 'VERSION_ID': release})
                    else:
                        linux_desktop_login.install_login_dependencies(
                            linux_desktop_login.GNOME, {'ID': 'debian', 'VERSION_ID': release})
                self.assertIn('gdm3', install.call_args.args[0])
                expected_timeout = 1800
                if acceleration == 'tcg' and release == '12':
                    expected_timeout = 600 if override else 1320
                self.assertEqual(install.call_args.kwargs['timeout'], expected_timeout)
                self.assertEqual([item.kwargs['input'] for item in execute.call_args_list],
                                 [original + b'\nupdate_initramfs=no\n', original] if override else [])

    def test_gnome_login_probe_writes_settings_without_activating_gvfs(self):
        import linux_gnome_login

        with patch.object(linux_gui, 'output', return_value='GNOME Shell 49.1'), \
                patch.object(linux_gui, 'appindicator_extension', return_value='fixture-appindicator'), \
                patch.object(linux_gnome_login, 'run') as execute:
            linux_gnome_login.install(linux_desktop_login.as_user)
        execute.assert_called_with(linux_desktop_login.as_user(
            'env', 'GIO_USE_VFS=local', 'dbus-run-session', '--', 'gsettings', 'set',
            'org.gnome.shell', 'enabled-extensions',
            repr(['fixture-appindicator', linux_gnome_login.UUID])))

    def test_tumbleweed_sets_the_autologin_user_in_the_gdm_sysconfig_backend(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary)/'displaymanager'
            initial = '# DISPLAYMANAGER_AUTOLOGIN=\nDISPLAYMANAGER_AUTOLOGIN=""\nOTHER="yes"\n'
            with patch.object(linux_desktop_login, 'DISPLAYMANAGER_SYSCONFIG', path), \
                    patch.object(linux_desktop_login, 'run') as execute:
                for invalid in ('# missing\n', initial+initial):
                    path.write_text(invalid)
                    with self.assertRaisesRegex(RuntimeError, 'Expected one DISPLAYMANAGER_AUTOLOGIN'):
                        linux_desktop_login.configure_tumbleweed_autologin()
                execute.assert_not_called()
                path.write_text(initial)
                linux_desktop_login.configure_tumbleweed_autologin()
            self.assertEqual(execute.call_args.args[0], ['sudo', 'tee', path])
            self.assertEqual(execute.call_args.kwargs['input'], initial.replace(
                'AUTOLOGIN=""', f'AUTOLOGIN="{linux_desktop_login.USER}"'))

    def test_real_x11_login_retries_stale_client_ids_but_requires_a_successful_listing(self):
        stale = subprocess.CalledProcessError(1, ['wmctrl'], stderr='X Error: BadWindow')
        unavailable = subprocess.CalledProcessError(1, ['wmctrl'], stderr='Cannot open display')
        with patch.object(linux_desktop_login, 'desktop_call', side_effect=[
                stale, '0x004000 0 test-host Clash of Rust\n0x008000 0 test-host Settings',
                '', unavailable,
        ]) as command, patch.object(linux_gui.time, 'sleep'):
            self.assertEqual(linux_desktop_login.x11_windows({}), ['0x004000'])
            self.assertEqual(linux_desktop_login.x11_windows({}), [])
            with self.assertRaisesRegex(RuntimeError, 'Cannot open display'):
                linux_desktop_login.x11_windows({})
        self.assertEqual(command.call_count, 4)

    def test_arm64_tcg_login_uses_larger_budgets_for_the_same_state_checks(self):
        with patch.object(linux_desktop_login.platform, 'machine', return_value='x86_64'):
            self.assertEqual(linux_desktop_login.guest_budget(90, 300), 90)
        for machine in ('aarch64', 'arm64'):
            with self.subTest(machine=machine), \
                    patch.object(linux_desktop_login.platform, 'machine', return_value=machine):
                self.assertEqual(linux_desktop_login.guest_budget(90, 300), 300)

    def test_real_login_failure_preserves_candidate_and_notifier_host_state(self):
        desktop = linux_desktop_login.GNOME
        trace = {'kind': 'desktop_startup', 'schema': 1, 'session_id': 'first',
                 'background_requested': False, 'pid': os.getpid(),
                 'status': {'window_visible': True, 'tray_state': 'failed', 'tray_error': 'No tray host'}}
        login, environment = {'session': 'active'}, {'DISPLAY': ':0'}

        def wait(description, probe, **kwargs):
            result = probe()
            if result is None:
                raise TimeoutError(description)
            return result

        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            (directory/'prepare.json').write_text('{"boot_id":"old"}')
            report = {}
            path = '/home/cor-desktop-login/.local/share/clashofrust/desktop-startup.json'
            with patch.object(linux_desktop_login, 'REPORT', directory), \
                    patch.object(linux_desktop_login, 'boot_id', return_value='new'), \
                    patch.object(linux_desktop_login.pwd, 'getpwnam',
                                 return_value=SimpleNamespace(pw_uid=os.getuid())), \
                    patch.object(linux_desktop_login, 'active_desktop', return_value=(login, environment)), \
                    patch.object(linux_desktop_login, 'wait_for', side_effect=wait) as wait_for, \
                    patch.object(linux_desktop_login, 'output', side_effect=[path, json.dumps(trace)]*2), \
                    patch.object(linux_desktop_login, 'desktop_call', return_value='b true') as query:
                with self.assertRaisesRegex(RuntimeError, 'initialization failed: No tray host'):
                    linux_desktop_login.verify('first-login', report, desktop)
            self.assertEqual([poll.kwargs['timeout'] for poll in wait_for.call_args_list], [180, 200])
            self.assertEqual(report['login'], login)
            self.assertEqual(report['startup_observed'], trace)
            self.assertEqual(report['notifier_host_state'], 'b true')
            self.assertEqual(query.call_args.args[0], environment)
            self.assertEqual(query.call_args.args[-1], 'IsStatusNotifierHostRegistered')

    def test_debian_login_waits_share_a_stage_deadline(self):
        login = {'session': 'active'}
        trace = {'pid': 100, 'session_id': 'first'}
        clock = SimpleNamespace(monotonic=MagicMock(side_effect=[0, 0, 170, 281]))
        outcomes = [(login, {}), trace, TimeoutError('tray never registered')]
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            (directory/'prepare.json').write_text('{"boot_id":"old"}')
            with patch.object(linux_desktop_login, 'REPORT', directory), \
                    patch.object(linux_desktop_login, 'boot_id', return_value='new'), \
                    patch.object(linux_desktop_login.pwd, 'getpwnam',
                                 return_value=SimpleNamespace(pw_uid=1001)), \
                    patch.object(linux_desktop_login, 'desktop_call'), \
                    patch.object(linux_desktop_login, 'time', clock), \
                    patch.object(linux_desktop_login, 'wait_for', side_effect=outcomes) as wait_for:
                with self.assertRaisesRegex(TimeoutError, 'tray never registered'):
                    linux_desktop_login.verify('first-login', {}, linux_desktop_login.GNOME)
        self.assertEqual([poll.kwargs['timeout'] for poll in wait_for.call_args_list], [180, 130, 19])

    def test_cosmic_first_login_verifies_authorization_without_a_screenshot_portal(self):
        login = {'session': 'active'}
        trace = {'pid': 100, 'session_id': 'first'}
        authorization = {'session': 'active', 'production_action': linux_gui.ACTION,
                         'cancel_preserved_permissions': True, 'accept_granted_helper': True}
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            (directory/'prepare.json').write_text('{"boot_id":"old","menu_sha256":"menu"}')
            report = {}
            with patch.object(linux_desktop_login, 'REPORT', directory), \
                    patch.object(linux_desktop_login, 'boot_id', return_value='new'), \
                    patch.object(linux_desktop_login.pwd, 'getpwnam',
                                 return_value=SimpleNamespace(pw_uid=1001)), \
                    patch.object(linux_desktop_login, 'active_desktop', return_value=(login, {})), \
                    patch.object(linux_desktop_login, 'startup', return_value=trace), \
                    patch.object(linux_desktop_login, 'owner_tray', return_value=('tray.bus', '/tray')), \
                    patch.object(linux_desktop_login, 'desktop_call'), \
                    patch.object(linux_desktop_login, 'sha256', return_value='menu'), \
                    patch.object(linux_desktop_login, 'output',
                                 side_effect=['Exec=cor --background', '600:regular file',
                                              json.dumps(authorization)]), \
                    patch('linux_cosmic_windows.windows', return_value=['Clash of Rust']):
                linux_desktop_login.verify('first-login', report, linux_desktop_login.COSMIC)
            self.assertEqual(report['foreground_windows'], ['Clash of Rust'])
            self.assertEqual(report['authorization'], authorization)

    def test_gnome_failure_screenshot_uses_the_real_session_and_validates_png(self):
        environment = {'DISPLAY': ':0', 'DBUS_SESSION_BUS_ADDRESS': 'unix:path=/run/user/1001/bus'}
        image = b'\x89PNG\r\n\x1a\nfixture'
        with tempfile.TemporaryDirectory() as temporary, \
                patch.object(linux_desktop_login, 'REPORT', Path(temporary)), \
                patch.object(linux_desktop_login.pwd, 'getpwnam', return_value=SimpleNamespace(pw_uid=1001)), \
                patch.object(linux_desktop_login, 'active_desktop', return_value=({}, environment)) as active, \
                patch.object(linux_desktop_login.subprocess, 'check_output', return_value=image), \
                patch.object(linux_desktop_login.subprocess, 'run') as execute:
            name = linux_desktop_login.capture_gnome_failure('first-login', linux_desktop_login.UBUNTU_GNOME)
            active.assert_called_once_with(1001, linux_desktop_login.UBUNTU_GNOME)
            self.assertEqual((Path(temporary)/name).read_bytes(), image)
            command = execute.call_args_list[0]
            self.assertIn('DISPLAY=:0', command.args[0])
            self.assertIn('DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1001/bus', command.args[0])
            self.assertIn('gnome-screenshot', command.args[0])
            self.assertEqual(command.kwargs['timeout'], 30)
            self.assertIn('rm', execute.call_args_list[1].args[0])

        with tempfile.TemporaryDirectory() as temporary, \
                patch.object(linux_desktop_login, 'REPORT', Path(temporary)), \
                patch.object(linux_desktop_login.pwd, 'getpwnam', return_value=SimpleNamespace(pw_uid=1001)), \
                patch.object(linux_desktop_login, 'active_desktop', return_value=({}, environment)), \
                patch.object(linux_desktop_login.subprocess, 'check_output', return_value=b'invalid'), \
                patch.object(linux_desktop_login.subprocess, 'run') as execute:
            with self.assertRaisesRegex(RuntimeError, 'invalid or oversized'):
                linux_desktop_login.capture_gnome_failure('first-login')
            self.assertEqual(list(Path(temporary).iterdir()), [])
            self.assertEqual(execute.call_count, 2)

        with patch.object(linux_desktop_login.pwd, 'getpwnam', return_value=SimpleNamespace(pw_uid=1001)), \
                patch.object(linux_desktop_login, 'active_desktop', return_value=({}, environment)), \
                patch.object(linux_desktop_login.subprocess, 'run',
                             side_effect=[subprocess.CalledProcessError(1, 'gnome-screenshot'), None]) as execute:
            with self.assertRaises(subprocess.CalledProcessError):
                linux_desktop_login.capture_gnome_failure('first-login')
            self.assertEqual(execute.call_count, 2)

    def test_all_real_desktop_logins_stop_on_terminal_tray_failure(self):
        desktops = (linux_desktop_login.GNOME, linux_desktop_login.POP_GNOME,
                    linux_desktop_login.ZORIN_GNOME, linux_desktop_login.CINNAMON,
                    linux_desktop_login.COSMIC, linux_desktop_login.GNOME_WAYLAND)
        for desktop in desktops:
            with self.subTest(desktop=desktop.name), tempfile.TemporaryDirectory() as temporary:
                directory = Path(temporary)
                (directory/'prepare.json').write_text('{"boot_id":"old"}')
                with patch.object(linux_desktop_login, 'REPORT', directory), \
                        patch.object(linux_desktop_login, 'boot_id', return_value='new'), \
                        patch.object(linux_desktop_login.pwd, 'getpwnam',
                                     return_value=SimpleNamespace(pw_uid=1001)), \
                        patch.object(linux_desktop_login, 'active_desktop', return_value=({}, {})), \
                        patch.object(linux_desktop_login, 'wait_for',
                                     side_effect=lambda description, probe, **kwargs: probe()), \
                        patch.object(linux_desktop_login, 'startup',
                                     side_effect=RuntimeError('tray failed')) as startup, \
                        patch.object(linux_desktop_login, 'startup_record', return_value={}), \
                        patch.object(linux_desktop_login, 'desktop_call', return_value='b true'):
                    with self.assertRaisesRegex(RuntimeError, 'tray failed'):
                        linux_desktop_login.verify('first-login', {}, desktop)
                self.assertTrue(startup.call_args.kwargs['fail_on_tray_error'])

    def test_mint_login_requires_lightdm_x11_and_the_matching_cinnamon_session(self):
        for pam, shell_session, found in (('lightdm-autologin', 'c2', True),
                                          ('lightdm', 'c2', False),
                                          ('lightdm-autologin', 'c1', False)):
            with self.subTest(pam=pam, shell_session=shell_session):
                with patch.object(linux_desktop_login, 'output', side_effect=[
                    'c2 1001 cor-desktop-login seat0',
                    f'Type=x11\nClass=user\nState=active\nService={pam}\nDesktop=cinnamon',
                    f'DISPLAY=:0\0XAUTHORITY=/tmp/auth\0XDG_SESSION_ID={shell_session}\0',
                ]), patch.object(linux_desktop_login.subprocess, 'run',
                                 return_value=SimpleNamespace(stdout='307\n')) as shell:
                    observation = linux_desktop_login.active_desktop(1001, linux_desktop_login.CINNAMON)
                if found:
                    self.assertEqual(observation[0]['shell_pid'], 307)
                    self.assertEqual(observation[1]['DBUS_SESSION_BUS_ADDRESS'], 'unix:path=/run/user/1001/bus')
                    self.assertEqual(shell.call_args.args[0][-1], 'cinnamon')
                else:
                    self.assertIsNone(observation)

    def test_gnome_wayland_login_binds_the_session_to_the_shell_bus_owner_and_socket(self):
        for local, session, owner, socket_present, expected in (
                (True, '36', 'u 4428', True, True),
                (False, '36', 'u 4428', True, False),
                (True, '35', 'u 4428', True, False),
                (True, '36', 'u 4429', True, False),
                (True, '36', 'u 4428', False, False)):
            with self.subTest(local=local, session=session, owner=owner, socket_present=socket_present), \
                    patch.object(linux_desktop_login, 'output', side_effect=[
                        '36 1001 cor-desktop-login seat0',
                        'Type=wayland\nClass=user\nState=active\nService=gdm-autologin\n'
                        f'Seat=seat0\nRemote={"no" if local else "yes"}',
                        'XDG_CURRENT_DESKTOP=GNOME\0',
                        session,
                    ]), patch.object(linux_desktop_login.subprocess, 'run',
                                     return_value=SimpleNamespace(stdout='4428\n')), \
                    patch.object(linux_desktop_login, 'desktop_call', side_effect=[
                        owner, 'WAYLAND_DISPLAY=wayland-0\nXDG_CURRENT_DESKTOP=GNOME',
                    ]), patch.object(linux_desktop_login, 'desktop_wayland_sockets',
                                     return_value={'wayland-0'} if socket_present else set()):
                active = linux_desktop_login.active_desktop(1001, linux_desktop_login.GNOME_WAYLAND, 'wayland')
            if expected:
                login, environment = active
                self.assertEqual((login['session'], login['shell_pid']), ('36', 4428))
                self.assertEqual(environment['WAYLAND_DISPLAY'], 'wayland-0')
            else:
                self.assertIsNone(active)

    def test_mint_cinnamon_prompt_uses_the_session_and_types_the_password_through_stdin(self):
        with tempfile.TemporaryDirectory() as temporary:
            password = Path(temporary)/'test-password'
            password.write_text('test123')
            requests = [MagicMock(), MagicMock()]
            for request, code in zip(requests, (126, 0)):
                request.poll.return_value = None
                request.wait.return_value = code

            @contextmanager
            def process(command, log, *, stop_group):
                self.assertEqual(command[:2], ['pkexec', '--disable-internal-agent'])
                self.assertFalse(stop_group)
                yield requests.pop(0)

            keys = []
            locate = MagicMock(side_effect=['42', '42', None, '43', None])

            def run(command, **kwargs):
                keys.append(command)
                if command[1] == 'type':
                    self.assertEqual(kwargs['input'], 'test123')

            with patch.object(linux_gui, 'process', side_effect=process), \
                    patch.object(linux_gui, 'tun_permissions',
                                 side_effect=[('', 0o755), ('', 0o755),
                                              ('cap_net_admin,cap_net_raw=ep', 0o4755)]), \
                    patch.object(linux_gui, 'run', side_effect=run), \
                    patch.object(linux_gui, 'output', side_effect=['42', '43', '43']), \
                    patch.object(linux_gui.time, 'sleep'):
                result = linux_gui.verify_authorization(io.StringIO(), password, locate)
            self.assertTrue(result['cancel_preserved_permissions'])
            self.assertTrue(result['accept_granted_helper'])
            self.assertEqual([command[1:] for command in keys], [
                ['windowactivate', '--sync', '42'],
                ['key', 'Escape'], ['windowactivate', '--sync', '43'],
                ['windowfocus', '--sync', '43'],
                ['type', '--clearmodifiers', '--delay', '10', '--file', '-'], ['key', 'Return'],
            ])
            self.assertEqual(locate.call_count, 5)

    def test_mint_22_authorization_waits_for_cinnamon_running(self):
        with tempfile.TemporaryDirectory() as temporary:
            home = Path(temporary)
            (home/linux_mint_desktop.PASSWORD_FILE).touch()
            with patch.object(Path, 'home', return_value=home), \
                    patch.dict(os.environ, {'DISPLAY': ':0', 'XDG_SESSION_TYPE': 'x11'}), \
                    patch.object(linux_mint_desktop.os, 'geteuid', return_value=1001), \
                    patch.object(linux_mint_desktop.platform, 'freedesktop_os_release',
                                 return_value={'ID': 'linuxmint', 'VERSION_ID': '22.3'}), \
                    patch.object(linux_mint_desktop, 'require_logind_session', return_value='c1'), \
                    patch.object(linux_mint_desktop, 'tun_permissions', return_value=('', 0o755)), \
                    patch.object(linux_mint_desktop, 'cinnamon_eval', side_effect=[False, True]) as shell, \
                    patch.object(linux_gui.time, 'sleep'), \
                    patch.object(linux_mint_desktop, 'verify_authorization', return_value={}) as verify:
                def verify_after_shell(*args):
                    self.assertEqual(shell.call_count, 2)
                    return {}
                verify.side_effect = verify_after_shell
                linux_mint_desktop.authorization()
            self.assertIn('RunState.RUNNING', shell.call_args.args[-1])
            verify.assert_called_once()

    def test_mint_native_authorization_rejects_a_report_from_another_login(self):
        value = json.dumps({'session': 'c3', 'production_action': linux_gui.ACTION,
                            'cancel_preserved_permissions': True, 'accept_granted_helper': True})
        with patch.object(linux_mint_desktop, 'output', return_value=value):
            result = linux_mint_desktop.authorization_result(Path('/guest'), 'fixture', 'c3')
            self.assertEqual(result['session'], 'c3')
            with self.assertRaisesRegex(RuntimeError, 'different desktop session'):
                linux_mint_desktop.authorization_result(Path('/guest'), 'fixture', 'c2')

    def test_mint_desktop_dependencies_use_the_installed_shell_and_agent(self):
        with patch.dict(os.environ, {'COR_CI_EXTENDED_TESTS': 'true'}), \
                patch.object(platform, 'freedesktop_os_release', return_value={'ID': 'linuxmint'}):
            dependencies = release_package.compatibility_dependencies()
        self.assertIn('xdotool', dependencies)
        self.assertIn('wmctrl', dependencies)
        self.assertNotIn('gnome-shell', dependencies)
        self.assertNotIn('policykit-1-gnome', dependencies)

    def test_mint_desktop_system_proxy_checks_the_session_and_restores_settings(self):
        for port, after, error in (('49152', 'original', None),
                                   ('7897', 'original', 'did not apply'),
                                   ('49152', 'changed', 'restore')):
            with self.subTest(port=port, after=after), \
                    patch.object(linux_mint_desktop, 'output', side_effect=[
                        *(['original'] * 4), "'manual'", "'127.0.0.1'", port, *([after] * 4),
                    ]), patch.object(linux_mint_desktop, 'cli') as cli:
                if error is None:
                    linux_mint_desktop.verify_system_proxy(49152)
                else:
                    with self.assertRaisesRegex(RuntimeError, error):
                        linux_mint_desktop.verify_system_proxy(49152)
                self.assertEqual(cli.call_args_list, [call('proxy', 'system'), call('proxy', 'off')])

    def test_mint_native_wayland_checks_the_private_runtime_as_the_desktop_user(self):
        with patch.object(linux_desktop_login, 'output', return_value='wayland-0\n') as output:
            sockets = linux_desktop_login.desktop_wayland_sockets('/run/user/1001')
        self.assertEqual(sockets, {'wayland-0'})
        output.assert_called_once_with([
            'sudo', '-H', '-u', linux_desktop_login.USER, '--', 'find', '/run/user/1001',
            '-maxdepth', '1', '-type', 's', '(', '-name', 'wayland-*', '-o', '-name', 'cor-wayland', ')',
            '-printf', r'%f\n',
        ], cwd='/')

    def test_mint_native_gui_requires_a_fresh_session_with_no_running_core(self):
        for backend, previous in (('x11', 'background-login'), ('wayland', 'x11')):
            with self.subTest(backend=backend), tempfile.TemporaryDirectory() as temporary:
                directory = Path(temporary)
                (directory/f'{previous}.json').write_text('{"boot_id":"previous","success":true}')
                environment = {'XDG_RUNTIME_DIR': '/run/user/1001'}
                with patch.object(linux_desktop_login, 'REPORT', directory), \
                        patch.object(linux_desktop_login, 'boot_id', return_value='previous') as boot, \
                        patch.object(linux_desktop_login.pwd, 'getpwnam',
                                     return_value=SimpleNamespace(pw_uid=1001)), \
                        patch.object(linux_desktop_login, 'active_desktop', return_value=(
                            {'session': 'c2'}, environment)) as active, \
                        patch.object(linux_desktop_login, 'desktop_wayland_sockets',
                                     return_value={'wayland-0'}) as sockets, \
                        patch.object(linux_desktop_login, 'core_processes', side_effect=[{400: 300}, {}]) as cores, \
                        patch.object(linux_desktop_login, 'verify_cinnamon_gui', return_value={'tray': True}) as gui, \
                        patch.object(linux_desktop_login, 'run'):
                    with self.assertRaisesRegex(RuntimeError, 'requires a new boot'):
                        linux_desktop_login.verify_native_cinnamon({}, backend)
                    active.assert_not_called()
                    boot.return_value = 'current'
                    with self.assertRaisesRegex(RuntimeError, 'unexpected cores before GUI launch'):
                        linux_desktop_login.verify_native_cinnamon({}, backend)
                    gui.assert_not_called()
                    report = {}
                    linux_desktop_login.verify_native_cinnamon(report, backend)
                self.assertEqual(active.call_args_list, [call(1001, linux_desktop_login.CINNAMON, backend)] * 2)
                self.assertEqual(cores.call_args_list, [call(uid=1001)] * 2)
                expected = {'XDG_RUNTIME_DIR': '/run/user/1001'}
                if backend == 'wayland':
                    expected['WAYLAND_DISPLAY'] = 'wayland-0'
                    self.assertEqual(sockets.call_args_list, [call('/run/user/1001')] * 2)
                else:
                    sockets.assert_not_called()
                gui.assert_called_once_with(expected, backend)
                self.assertEqual(report['gui'], {'tray': True})

    def test_guest_report_preserves_only_complete_generated_archives(self):
        for result, body, state in ((0, b'', 'not_generated'),
                                    (0, b'complete report', 'saved'),
                                    (1, b'partial report', 'transfer_failed'),
                                    ('timeout', b'partial report', 'transfer_failed')):
            with self.subTest(result=result, state=state), tempfile.TemporaryDirectory() as temporary:
                report = Path(temporary)
                guest = object.__new__(linux_ci.VmGuest)
                guest.ssh = ['ssh', 'guest']
                guest.directory = report / 'warm'

                def transfer(command, **kwargs):
                    kwargs['stdout'].write(body)
                    if result == 'timeout':
                        raise subprocess.TimeoutExpired(command, kwargs['timeout'])
                    return subprocess.CompletedProcess(command, result, stderr=b'fixture failure')

                with patch.object(linux_ci, 'REPORT', report), \
                        patch.object(guest, 'output', return_value='boot analysis\n'), \
                        patch.object(linux_ci.subprocess, 'run', side_effect=transfer):
                    guest.preserve()
                self.assertEqual(json.loads((report/'vm-guest-report-status.json').read_text()),
                                 {'schema': 1, 'state': state})
                archive = report/'vm-guest-report.tar.gz'
                self.assertEqual(archive.exists(), state == 'saved')
                if state == 'saved':
                    self.assertEqual(archive.read_bytes(), body)
                self.assertEqual((report / 'warm-cloud-init.txt').read_text(), 'boot analysis\n')
                self.assertFalse(list(report.glob('guest-report-*')))

    def test_environment_resolution_is_opt_in_and_requires_linux_inputs(self):
        with tempfile.TemporaryDirectory() as temporary, patch.dict(os.environ, {}, clear=True), \
                patch.object(ubuntu_vm_environment, 'run') as execute:
            self.assertEqual(ubuntu_vm_environment.freeze(Path(temporary), {})['status'], 'disabled')
            execute.assert_not_called()
        with tempfile.TemporaryDirectory() as temporary, patch.dict(os.environ, {
                'GITHUB_ACTIONS': 'true', 'COR_UBUNTU_VM_INPUTS': 'true'}, clear=True), \
                patch.object(ubuntu_vm_environment, 'run') as execute:
            self.assertEqual(ubuntu_vm_environment.freeze(Path(temporary), {})['status'], 'disabled')
            execute.assert_not_called()

    def test_vm_candidate_download_failure_prevents_guest_tests(self):
        from concurrent.futures import Future
        failed = Future()
        failed.set_exception(ValueError('Package receipt mismatch'))
        guest = MagicMock()
        timings = {}
        with self.assertRaisesRegex(ValueError, 'receipt mismatch'):
            linux_ci.verify_vm_package(guest, Path('/unused'), 123,
                                       package_future=failed, timings=timings)
        guest.remote.assert_not_called()
        self.assertIn('package_remaining_wait', timings)

    def test_basic_vm_verifies_the_installed_package_without_desktop_or_lifecycle(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            archive = directory/'package.tar.gz'
            archive.touch()
            for suite, targets in linux_ci.TARGETS.items():
                if suite == 'ubuntu':
                    continue
                with self.subTest(suite=suite), \
                        patch.object(linux_ci, 'fetch_vm_package', return_value=archive), \
                        patch.object(linux_ci, 'collect_arch_package') as collect:
                    guest = MagicMock(target=targets[0], environment='guest ', architecture='x86_64', kvm=True)
                    timings = {}
                    linux_ci.verify_vm_package(guest, directory, 123, timings=timings)
                    self.assertEqual(guest.remote.call_count, 2)
                    self.assertIn('--linux-compat', guest.remote.call_args.args[0])
                    if suite == 'arch':
                        collect.assert_called_once_with(guest, directory, 123)
                    else:
                        collect.assert_not_called()
                    self.assertNotIn('package_lifecycle', timings)
                    guest.reboot.assert_not_called()
                    guest.python.assert_not_called()

    def test_arch_package_collection_requires_the_tested_candidate_and_receipt(self):
        name = 'Clash-of-Rust-0.7.3-linux-x86_64.pkg.tar.zst'
        source = {'version': '0.7.3', 'commit': 'a' * 40, 'sha256': 'b' * 64}
        candidate = b'verified Arch package'
        receipt = {'schema': 1, 'commit': source['commit'], 'ci_run_id': 123,
                   'source_sha256': source['sha256'], 'package': name,
                   'sha256': hashlib.sha256(candidate).hexdigest()}
        for change, payload, valid in (
                ({}, candidate, True),
                ({'commit': 'c' * 40}, candidate, False),
                ({'ci_run_id': 124}, candidate, False),
                ({'source_sha256': 'd' * 64}, candidate, False),
                ({'package': 'other.pkg.tar.zst'}, candidate, False),
                ({}, b'modified Arch package', False)):
            with self.subTest(change=change, valid=valid), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                dist = root/'dist'
                dist.mkdir()
                (dist/'package-receipt.json').write_text(json.dumps(source))
                directory = root/'work'
                directory.mkdir()
                files = {'arch-receipt.json': json.dumps(receipt | change).encode(), name: payload}
                guest = MagicMock()

                def transfer(command, *, stdout, timeout):
                    filename = command.rsplit('/', 1)[-1]
                    stdout.write(files[filename])

                guest.remote.side_effect = transfer
                with patch.object(linux_ci, 'ROOT', root):
                    if valid:
                        linux_ci.collect_arch_package(guest, directory, 123)
                    else:
                        with self.assertRaisesRegex(ValueError, 'differs from the installed candidate'):
                            linux_ci.collect_arch_package(guest, directory, 123)
                self.assertEqual((dist/'linux-arch').exists(), valid)
                if valid:
                    self.assertEqual((dist/'linux-arch'/name).read_bytes(), candidate)
                    self.assertEqual(json.loads((dist/'linux-arch'/'arch-receipt.json').read_text()),
                                     receipt)

    def test_only_debian_arm64_tcg_guests_use_fast_initramfs_compression(self):
        for suite, release, arch, kvm in (
                ('debian', '12', 'arm64', False), ('debian', '13', 'arm64', False),
                ('debian', '12', 'arm64', True), ('debian', '12', 'x64', False),
                ('ubuntu', '20.04', 'arm64', False)):
            with self.subTest(suite=suite, release=release, arch=arch, kvm=kvm), \
                    patch.object(linux_ci, 'guest_deb_downloads'):
                guest = MagicMock(target=replace(linux_ci.target_for(suite, release, 'x64'), arch=arch),
                                  architecture='aarch64' if arch == 'arm64' else 'x86_64', kvm=kvm)
                linux_ci.prepare_vm_guest(guest, Path('/unused'))
                guest.python.assert_called_once_with(
                    'from linux_apt import update_indexes; update_indexes()', timeout=1050)
                if suite == 'debian' and arch == 'arm64' and not kvm:
                    guest.remote.assert_called_once_with(
                        'sudo tee /etc/initramfs-tools/conf.d/zz-cor-ci-compression >/dev/null',
                        input='COMPRESSLEVEL=1\n', text=True, timeout=15)
                else:
                    guest.remote.assert_not_called()

    def test_debian_package_runs_boot_checks_before_upgrade_and_stops_on_login_failure(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            archive = directory/'package.tar.gz'
            archive.touch()
            for failed in (False, True):
                with self.subTest(failed=failed), \
                        patch.object(linux_ci, 'fetch_vm_package', return_value=archive):
                    guest = MagicMock(target=replace(linux_ci.target_for('debian', '13', 'x64'), full_desktop=True),
                                      environment='guest ', architecture='x86_64', kvm=True)
                    if failed:
                        guest.remote.side_effect = [None, None, None, RuntimeError('GDM did not open')]
                        with self.assertRaisesRegex(RuntimeError, 'GDM did not open'):
                            linux_ci.verify_vm_package(guest, directory, 123)
                    else:
                        linux_ci.verify_vm_package(guest, directory, 123)
                    commands = [(method, args[0].split()[-1] if method == 'remote' else None)
                                for method, args, _ in guest.method_calls]
                    expected = [('remote', '~/cor-source'), ('remote', 'x64'),
                                ('remote', 'prepare'), ('reboot', None), ('remote', 'first-login')]
                    if failed:
                        expected.append(('capture_desktop_failure', None))
                        guest.capture_desktop_failure.assert_called_once_with('first-login')
                    else:
                        expected.extend([('reboot', None), ('remote', 'background-login'), ('python', None)])
                    self.assertEqual(commands, expected)
                    self.assertEqual(guest.remote.call_args_list[3].kwargs['timeout'], 420)
                    self.assertEqual(guest.python.called, not failed)

    def test_other_desktop_vm_captures_the_screen_when_login_fails(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            archive = directory/'package.tar.gz'
            archive.touch()
            guest = MagicMock(target=replace(linux_ci.target_for('fedora', '44', 'x64'), full_desktop=True),
                              environment='guest ', architecture='x86_64', kvm=True)
            guest.remote.side_effect = [None, None, None, RuntimeError('GDM did not open')]
            with patch.object(linux_ci, 'fetch_vm_package', return_value=archive):
                with self.assertRaisesRegex(RuntimeError, 'GDM did not open'):
                    linux_ci.verify_vm_package(guest, directory, 123)
            guest.capture_desktop_failure.assert_called_once_with('first-login')
            guest.python.assert_not_called()

    def test_ubuntu_hosted_login_vm_installs_candidate_then_verifies_both_logins_and_lifecycle(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            archive = directory/'package.tar.gz'
            archive.touch()
            guest = MagicMock(target=replace(linux_ci.target_for('ubuntu', '26.04', 'arm64'),
                                             full_desktop=True),
                              environment='guest ', architecture='aarch64', kvm=False)
            with patch.object(linux_ci, 'fetch_vm_package', return_value=archive):
                linux_ci.verify_vm_package(guest, directory, 123)
        commands = [invocation.args[0].split()[-1] for invocation in guest.remote.call_args_list]
        self.assertEqual(commands, ['~/cor-source', '--prepare-desktop-login',
                                    'prepare', 'first-login', 'background-login'])
        self.assertEqual(guest.reboot.call_count, 2)
        self.assertIn('deb_upgrade_and_uninstall', guest.python.call_args.args[0])

    def test_debian_desktop_failure_uses_bounded_headless_screenshot(self):
        import linux_vm_monitor

        guest = object.__new__(linux_ci.VmGuest)
        guest.target = linux_ci.target_for('debian', '13', 'x64')
        guest.display = None
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            guest.monitor_path = directory/'qmp.sock'
            filename = 'debian-failure-first-login'
            with patch.object(linux_ci, 'REPORT', directory), \
                    patch.object(linux_vm_monitor, 'Monitor') as monitor, \
                    patch.object(linux_vm_monitor.subprocess, 'run') as fallback:
                connection = monitor.return_value
                guest.capture_desktop_failure('first-login')
                monitor.assert_called_once_with(guest.monitor_path, handshake_timeout=5)
                connection.execute.assert_called_once_with('screendump', {
                    'filename': str(directory/(filename+'.png')), 'format': 'png',
                })
                self.assertEqual(json.loads((directory/(filename+'.json')).read_text()), {
                    'method': 'qmp', 'screenshot': filename+'.png',
                })
                connection.execute.side_effect = linux_vm_monitor.MonitorError({'desc': 'no surface'})
                guest.capture_desktop_failure('first-login')
                self.assertIn('no surface', json.loads((directory/(filename+'.json')).read_text())['error'])
                self.assertEqual(connection.close.call_count, 2)
                fallback.assert_not_called()

    def test_arm64_installed_candidate_uses_an_extended_tcg_budget(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            archive = directory/'package.tar.gz'
            archive.touch()
            guest = MagicMock(target=replace(linux_ci.target_for('debian', '13', 'x64'),
                                             arch='arm64', full_desktop=True),
                              environment='guest ', architecture='aarch64', kvm=False)
            timings = {}
            with patch.object(linux_ci, 'fetch_vm_package', return_value=archive):
                linux_ci.verify_vm_package(guest, directory, 123, timings=timings)
            timeouts = [call.kwargs.get('timeout') for call in guest.remote.call_args_list]
            self.assertIn(3600, timeouts)
            self.assertIn(1800, timeouts)
            self.assertGreaterEqual(timings['installed_candidate'], 0)
            self.assertGreaterEqual(timings['package_lifecycle'], 0)

    def test_bookworm_tcg_limits_slow_phases_and_captures_lifecycle_timeout(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            archive = directory/'package.tar.gz'
            archive.touch()
            guest = MagicMock(target=replace(linux_ci.target_for('debian', '12', 'x64'),
                                             arch='arm64', full_desktop=True),
                              environment='guest ', architecture='aarch64', kvm=False)
            guest.python.side_effect = subprocess.TimeoutExpired(['ssh'], 420)
            with patch.object(linux_ci, 'fetch_vm_package', return_value=archive):
                with self.assertRaises(subprocess.TimeoutExpired):
                    linux_ci.verify_vm_package(guest, directory, 123)
            self.assertEqual([item.kwargs['timeout'] for item in guest.remote.call_args_list],
                             [300, 2520, 1440, 420, 420])
            self.assertEqual(guest.reboot.call_args_list, [call(timeout=240), call(timeout=240)])
            self.assertEqual(guest.python.call_args.kwargs['timeout'], 420)
            guest.capture_desktop_failure.assert_called_once_with('package-lifecycle')

    def test_candidate_failure_captures_desktop_before_propagating_failure(self):
        for failure in (subprocess.TimeoutExpired(['ssh'], 3600), subprocess.CalledProcessError(1, ['ssh'])):
            with self.subTest(failure=type(failure)), tempfile.TemporaryDirectory() as temporary:
                directory = Path(temporary)
                archive = directory/'package.tar.gz'
                archive.touch()
                guest = MagicMock(target=linux_ci.target_for('debian', '13', 'x64'),
                                  environment='guest ', architecture='x86_64', kvm=True)
                guest.remote.side_effect = [None, failure]
                timings = {}
                with patch.object(linux_ci, 'fetch_vm_package', return_value=archive):
                    with self.assertRaises(type(failure)) as raised:
                        linux_ci.verify_vm_package(guest, directory, 123, timings=timings)
                self.assertIs(raised.exception, failure)
                guest.capture_desktop_failure.assert_called_once_with('installed-candidate')
                guest.reboot.assert_not_called()
                self.assertGreaterEqual(timings['installed_candidate'], 0)
                self.assertNotIn('package_lifecycle', timings)

    def test_mint_package_runs_native_x11_and_wayland_before_upgrade_and_uninstall(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            archive = directory/'package.tar.gz'
            archive.touch()
            with patch.object(linux_ci, 'fetch_vm_package', return_value=archive):
                guest = MagicMock(target=replace(linux_ci.target_for('linuxmint', '22.3', 'x64'),
                                                 full_desktop=True),
                                  environment='guest ', architecture='x86_64', kvm=True)
                linux_ci.verify_vm_package(guest, directory, 123)
            self.assertEqual(guest.reboot.call_count, 4)
            commands = [(method, args[0].split()[-1] if method == 'remote' else None)
                        for method, args, _ in guest.method_calls]
            self.assertEqual(commands[-8:], [
                ('remote', 'background-login'), ('remote', 'prepare-x11'), ('reboot', None),
                ('remote', 'x11'), ('remote', 'prepare-wayland'), ('reboot', None),
                ('remote', 'wayland'), ('python', None),
            ])

    def test_vm_retries_frozen_apt_on_the_same_verified_public_image(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            archive = root/'source.tar.gz'
            archive.touch()
            base = root/'focal.img'
            python = root/'python.tar.gz'
            public_image = {'url': 'https://cloud-images.ubuntu.com/focal/image.img', 'sha256': 'a'*64}
            linux = {'architectures': {'x64': {'cloud': public_image, 'python': {'sha256': 'b'*64}}}}
            frozen = {'status': 'frozen'}
            snapshot = {'ubuntu_vm_environments': {'x64': frozen, 'arm64': {'status': 'disabled'}}}
            original = MagicMock(boot_seconds=2)
            retry = MagicMock(kernel='5.4.0-216-generic', kvm=False, boot_seconds=1, stage_seconds=1)
            with patch.dict(os.environ, {'RUNNER_TEMP': temporary}), \
                    patch.object(build_inputs, 'manifest', return_value=snapshot), \
                    patch.object(ubuntu_vm_environment, 'verify_frozen', return_value=True), \
                    patch.object(linux_ci, 'REPORT', root/'report'), \
                    patch.object(linux_ci, 'inputs', return_value=linux), \
                    patch.object(linux_ci, 'host_arch', return_value='x64'), \
                    patch.object(linux_ci, 'kvm_available', return_value=False) as accelerator, \
                    patch.object(linux_ci, 'tools_directory', return_value=root), \
                    patch.object(linux_ci, 'vm_source_archive', return_value=archive), \
                    patch.object(linux_ci, 'download', side_effect=[base, python]) as download, \
                    patch.object(linux_ci, 'VmGuest', side_effect=[original, retry]) as boot, \
                    patch.object(linux_ci, 'prepare_vm_guest',
                                 side_effect=[subprocess.CalledProcessError(1, 'apt'), None]) as prepare, \
                    patch.object(linux_ci, 'fetch_vm_package', return_value=root/'package.tar.gz') as package, \
                    patch.object(linux_ci, 'verify_vm_package') as application:
                linux_ci.vm_test(123, linux_ci.target_for('ubuntu', '20.04', 'x64'))
            self.assertEqual(download.call_args_list[0], call(public_image, base))
            self.assertEqual(download.call_count, 2)
            self.assertEqual([attempt.args[0] for attempt in boot.call_args_list], [base, base])
            self.assertEqual([attempt.kwargs['kvm'] for attempt in boot.call_args_list], [False, False])
            accelerator.assert_called_once_with()
            self.assertEqual(prepare.call_args_list[0].args[2], frozen)
            self.assertEqual(prepare.call_args_list[1].args[:1], (retry,))
            original.close.assert_called_once()
            retry.close.assert_called_once()
            package.assert_called_once()
            self.assertIs(application.call_args.args[0], retry)
            self.assertFalse(application.call_args.kwargs['frozen'])
            report = json.loads((root/'report/linux-vm.json').read_text())
            self.assertEqual(report['apt_inputs'], 'current')
            self.assertEqual(report['acceleration'], 'tcg')
            self.assertGreaterEqual(report['timings_seconds']['image_download_and_verify'], 0)
            self.assertGreaterEqual(report['timings_seconds']['python_download_and_verify'], 0)
            self.assertEqual(report['timings_seconds']['final_guest_boot'], 1)
            self.assertEqual(report['cloud_sha256'], public_image['sha256'])
            self.assertTrue(report['success'])

    def test_vm_boot_failure_report_keeps_runner_and_acceleration(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            archive = root/'source.tar.gz'
            archive.touch()
            target = linux_ci.target_for('fedora', '45', 'x64')
            linux = {'architectures': {'x64': {'python': {}}}}
            with patch.dict(os.environ, {'RUNNER_TEMP': temporary, 'ImageVersion': '20261119.1'}), \
                    patch.object(linux_ci, 'REPORT', root/'report'), \
                    patch.object(linux_ci, 'inputs', return_value=linux), \
                    patch.object(linux_ci, 'tools_directory', return_value=root), \
                    patch.object(linux_ci, 'vm_source_archive', return_value=archive), \
                    patch.object(linux_ci, 'download'), \
                    patch.object(linux_ci, 'fetch_vm_package'), \
                    patch.object(linux_ci, 'kvm_available', return_value=False), \
                    patch.object(linux_ci, 'VmGuest', side_effect=RuntimeError('emergency mode')) as boot:
                with self.assertRaisesRegex(RuntimeError, 'emergency mode'):
                    linux_ci.vm_test(123, target)
            self.assertFalse(boot.call_args.kwargs['kvm'])
            report = json.loads((root/'report/linux-vm.json').read_text())
            self.assertEqual(report['failed_stage'], 'guest_boot')
            self.assertEqual(report['runner'], 'ubuntu-24.04')
            self.assertEqual(report['runner_image'], '20261119.1')
            self.assertEqual(report['acceleration'], 'tcg')
            self.assertGreaterEqual(report['timings_seconds']['failed_guest_boot'], 0)
            self.assertFalse(report['success'])
            self.assertNotIn('kernel', report)

    def test_iso_vm_reports_install_and_disk_boot_separately(self):
        for failure in (None, 'iso_install', 'guest_boot'):
            with self.subTest(failure=failure), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                target = linux_ci.target_for('linuxmint', '22.3', 'x64')
                archive = root/'source.tar.gz'
                archive.touch()
                elapsed = 0

                def run_host(command, **kwargs):
                    if command[0] == 'ssh-keygen':
                        Path(command[-1]).with_suffix('.pub').write_text('fixture public key')

                def install(*args, **kwargs):
                    nonlocal elapsed
                    elapsed += 20
                    if failure == 'iso_install':
                        raise RuntimeError('fixture installer failure')

                def wait_for_ssh(*args, **kwargs):
                    nonlocal elapsed
                    elapsed += 7
                    if failure == 'guest_boot':
                        raise RuntimeError('fixture disk boot failure')

                with patch.dict(os.environ, {'RUNNER_TEMP': temporary}), \
                        patch.object(build_inputs, 'manifest', return_value=None), \
                        patch.multiple(linux_ci, REPORT=root/'report',
                                       inputs=MagicMock(return_value={'architectures': {'x64': {'python': {}}}}),
                                       host_arch=MagicMock(return_value='x64'),
                                       time=SimpleNamespace(monotonic=lambda: elapsed),
                                       kvm_available=MagicMock(return_value=True),
                                       tools_directory=MagicMock(return_value=root),
                                       vm_source_archive=MagicMock(return_value=archive),
                                       download=MagicMock(return_value=root/'image'), fetch_vm_package=MagicMock(),
                                       download_bounded_iso=MagicMock(return_value=root/'image'),
                                       order_image_mirrors=MagicMock(side_effect=lambda urls, _path: urls),
                                       run=MagicMock(side_effect=run_host), wait_vm_ssh=MagicMock(side_effect=wait_for_ssh),
                                       prepare_vm_guest=MagicMock(), verify_vm_package=MagicMock()), \
                        patch.object(linux_ci.socket, 'socket') as listener, \
                        patch.object(linux_ci.os, 'sched_getaffinity', return_value={0, 1, 2, 3}), \
                        patch.object(linux_ci.shutil, 'copyfile'), \
                        patch.object(linux_mint_install, 'install', side_effect=install), \
                        patch.object(linux_ci.subprocess, 'Popen') as boot, \
                        patch.multiple(linux_ci.VmGuest, create=True, stage_seconds=0, stage=MagicMock(),
                                       output=MagicMock(side_effect=['x86_64\n', 'linuxmint\n22.3\n', '6.8\n']),
                                       capture_desktop_failure=MagicMock(), close_ssh=MagicMock(), preserve=MagicMock()):
                    listener.return_value.__enter__.return_value.getsockname.return_value = ('127.0.0.1', 4321)
                    if failure:
                        with self.assertRaisesRegex(RuntimeError, 'fixture .* failure'):
                            linux_ci.vm_test(123, target)
                    else:
                        linux_ci.vm_test(123, target)

                if failure != 'iso_install':
                    command = boot.call_args.args[0]
                    self.assertEqual(command[command.index('-smp')+1], '4')
                report = json.loads((root/'report/linux-vm.json').read_text())
                timings = report['timings_seconds']
                self.assertEqual(report.get('failed_stage'), failure)
                if failure == 'iso_install':
                    self.assertEqual(timings['failed_iso_install'], 20)
                    self.assertNotIn('failed_guest_boot', timings)
                else:
                    boot_key = 'failed_guest_boot' if failure else 'final_guest_boot'
                    self.assertEqual(timings['iso_install'], 20)
                    self.assertEqual(timings[boot_key], 7)

    def test_vm_archive_omits_git_history_builds_and_other_architecture_indexes(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            snapshot = root / 'snapshot'
            snapshot.mkdir()
            (snapshot / 'inputs.json').write_text('{}')
            for arch in ('x64', 'arm64'):
                indexes = snapshot / 'vm-environment' / arch
                indexes.mkdir(parents=True)
                (indexes / 'index').write_text(arch)
            with patch.dict(os.environ, {'BUILD_INPUTS_DIR': str(snapshot)}), \
                    patch.object(linux_ci, 'host_arch', return_value='arm64'):
                archive = linux_ci.vm_source_archive(root)
            with tarfile.open(archive) as packed:
                names = packed.getnames()
                self.assertFalse(any(name.startswith(('.git/', 'crates/', 'dist/', 'target/'))
                                     for name in names))
                self.assertNotIn('dependency-snapshot/vm-environment/x64/index', names)
                self.assertIn('dependency-snapshot/vm-environment/arm64/index', names)
                self.assertIn('scripts/test-linux-tun.py', names)
                self.assertIn('scripts/tun_dns_fixture.py', names)
                self.assertIn('scripts/tun_ipv6_lifecycle.py', names)
                source = packed.extractfile('source-commit.txt').read().decode().strip()
                extracted = root / 'guest'
                packed.extractall(extracted, filter='data')
            environment = dict(os.environ, COR_LINUX_GUEST='true', GITHUB_ACTIONS='true')
            actual = subprocess.check_output([
                sys.executable, '-B', '-c',
                "import sys; sys.path.insert(0, 'scripts'); "
                "from workflow_artifacts import commit; print(commit())"],
                cwd=extracted, env=environment, text=True).strip()
            self.assertEqual(actual, source)

    def test_signed_apt_resolution_freezes_versions_without_touching_host_apt(self):
        for arch in ubuntu_vm_environment.ARCHITECTURES:
            with self.subTest(arch=arch):
                self.check_signed_apt_resolution(arch)

    def check_signed_apt_resolution(self, arch):
        changes = {'version': '1', 'index': 0}
        native = ubuntu_vm_environment.ARCHITECTURES[arch]
        base = ('https://ports.ubuntu.com/ubuntu-ports' if arch == 'arm64'
                else 'https://archive.ubuntu.com/ubuntu')

        def execute(command, **kwargs):
            apt = Path(kwargs['env']['APT_CONFIG']).parent
            self.assertIn('APT::Architecture=' + native, command)
            if command[-1] == 'update':
                changes['index'] += 1
                for suite in ('focal', 'focal-updates', 'focal-security'):
                    (apt/'lists'/('ports.ubuntu.com_' + suite + '_InRelease')).write_text(
                        'isolated signed-index stand-in ' + str(changes['index']))
                self.assertNotIn('/etc/apt/sources.list', command)
                self.assertTrue((apt/'isolated.conf').read_text().startswith('Dir::Etc::parts "-"'))
                return subprocess.CompletedProcess(command, 0)
            packages = command[command.index('--no-install-recommends') + 1:]
            lines = []
            for package in packages:
                filename = package + '_' + changes['version'] + '_' + native + '.deb'
                checksum = hashlib.sha256(filename.encode()).hexdigest()
                lines.append(f"'{base}/pool/{filename}' {filename} 10 SHA256:{checksum}")
            return subprocess.CompletedProcess(command, 0, '\n'.join(lines))

        linux = {'architectures': {arch: {'cloud': {'sha256': 'a' * 64},
                                            'python': {'sha256': 'b' * 64}}}}
        with tempfile.TemporaryDirectory() as temporary, patch.dict(os.environ, {
                'GITHUB_ACTIONS': 'true', 'COR_UBUNTU_VM_INPUTS': 'true'}, clear=True), \
                patch.object(ubuntu_vm_environment, 'run', side_effect=execute):
            root = Path(temporary)
            first = ubuntu_vm_environment.freeze(root/'first', linux, arch)
            second = ubuntu_vm_environment.freeze(root/'second', linux, arch)
            self.assertEqual(first['status'], 'frozen')
            self.assertEqual(first['descriptor'], second['descriptor'])
            self.assertNotEqual(first['files'], second['files'])
            self.assertTrue(ubuntu_vm_environment.verify_frozen(root/'first', first, linux))
            for change in ('invalid_name', 'missing_download'):
                malformed = copy.deepcopy(first)
                if change == 'invalid_name':
                    malformed['lock']['packages'][0]['name'] = '--option'
                else:
                    malformed['lock']['downloads'].clear()
                malformed['descriptor']['environment_lock_sha256'] = ubuntu_vm_environment.checksum(malformed['lock'])
                with self.subTest(change=change), self.assertRaises(ValueError):
                    ubuntu_vm_environment.verify_frozen(root/'first', malformed, linux)
            changes['version'] = '2'
            changed = ubuntu_vm_environment.freeze(root/'third', linux, arch)
            self.assertNotEqual(first['descriptor']['environment_lock_sha256'],
                                changed['descriptor']['environment_lock_sha256'])
            damaged = root/'first'/next(iter(first['files']))
            damaged.write_text('tampered')
            with self.assertRaises(ValueError):
                ubuntu_vm_environment.verify_frozen(root/'first', first, linux)

    def test_package_plan_decodes_epochs_and_rejects_duplicate_architecture(self):
        result = ubuntu_vm_environment.packages_from_plan({
            'example_1%3a2.0-1_arm64.deb': {}, 'second_3_all.deb': {}})
        self.assertEqual(result[0]['version'], '1:2.0-1')
        with self.assertRaises(ValueError):
            ubuntu_vm_environment.packages_from_plan({
                'example_1_arm64.deb': {}, 'example_2_arm64.deb': {}})

    def test_snapshot_keeps_native_environment_locks_separate(self):
        environments = {arch: {'schema': 1, 'status': 'disabled'} for arch in ubuntu_vm_environment.ARCHITECTURES}
        self.assertEqual(ubuntu_vm_environment.frozen_environments({'ubuntu_vm_environments': environments}),
                         environments)
        legacy = {'schema': 1, 'status': 'disabled'}
        self.assertEqual(ubuntu_vm_environment.frozen_environments({}), {})
        with self.assertRaises(ValueError):
            ubuntu_vm_environment.frozen_environments({'ubuntu_vm_environments': {'arm64': legacy}})
        with self.assertRaises(ValueError):
            ubuntu_vm_environment.packages_from_plan({'example_1_arm64.deb': {}}, 'x64')
        result = ubuntu_vm_environment.packages_from_plan({'example_1_amd64.deb': {}}, 'x64')
        self.assertEqual(result[0]['architecture'], 'amd64')

    def test_verified_guest_checks_its_native_frozen_environment(self):
        environments = {
            arch: {'status': 'frozen', 'lock': {'arch': arch}}
            for arch in ubuntu_vm_environment.ARCHITECTURES
        }
        linux = {'architectures': {}}
        snapshot = {'ubuntu_vm_environments': environments, 'upstream': {'linux': linux}}
        actual = {'packages': []}
        for arch in ubuntu_vm_environment.ARCHITECTURES:
            with self.subTest(arch=arch), patch.dict(os.environ, {
                    'GITHUB_ACTIONS': 'true', 'COR_UBUNTU_VM_FROZEN': 'true',
                    'BUILD_INPUTS_DIR': 'dependency-snapshot'}), \
                    patch.object(build_inputs, 'manifest', return_value=snapshot), \
                    patch.object(release_package, 'host_arch', return_value=arch), \
                    patch.object(ubuntu_vm_environment, 'verify_frozen') as verify, \
                    patch.object(ubuntu_vm_environment, 'inspect_environment', return_value=actual), \
                    patch.object(ubuntu_vm_environment, 'check_environment') as check, \
                    patch.object(release_package, 'install_packages') as install:
                release_package.prepare_compatibility_environment()
                verify.assert_called_once_with(Path('dependency-snapshot'), environments[arch], linux)
                check.assert_called_once_with(actual, environments[arch]['lock'])
                install.assert_not_called()
                verify.side_effect = ValueError('environment_mismatch')
                with self.assertRaises(ValueError):
                    release_package.prepare_compatibility_environment()
                self.assertEqual(check.call_count, 1)
                verify.side_effect = None
                environments[arch]['status'] = 'disabled'
                with self.assertRaisesRegex(ValueError, 'frozen CI environment'):
                    release_package.prepare_compatibility_environment()
                environments[arch]['status'] = 'frozen'

    def test_runner_apt_mirrors_follow_the_target_ubuntu_archive(self):
        archive = 'https://archive.ubuntu.com/ubuntu/\n'
        security = 'https://security.ubuntu.com/ubuntu/\n'
        ports = 'https://ports.ubuntu.com/ubuntu-ports/\n'
        for distribution, version, arch, mirrors in (
                ('ubuntu', '22.04', 'arm64', (ports, ports)),
                ('ubuntu', '24.04', 'arm64', (ports, ports)),
                ('ubuntu', '26.04', 'arm64', (archive, security)),
                ('ubuntu', '24.04', 'x64', (archive, security)),
                ('debian', '13', 'x64', ())):
            release = {'ID': distribution, 'VERSION_ID': version}
            with self.subTest(release=release, arch=arch), \
                    patch.dict(os.environ, {'GITHUB_ACTIONS': 'true'}, clear=True), \
                    patch.object(release_package.platform, 'freedesktop_os_release', return_value=release), \
                    patch.object(release_package, 'host_arch', return_value=arch), \
                    patch.object(release_package.Path, 'is_file', return_value=True), \
                    patch.object(release_package, 'run') as execute, \
                    patch.object(release_package, 'update_indexes') as refresh, \
                    patch.object(release_package, 'install_packages'):
                release_package.prepare_compatibility_environment()
                if mirrors and arch == 'x64':
                    refresh.assert_called_once_with(90, retry_delays=())
                else:
                    refresh.assert_called_once_with()
                self.assertEqual(tuple(record.kwargs['input'] for record in execute.call_args_list), mirrors)

    def test_x64_runner_retries_archive_and_security_with_signed_ubuntu_mirror(self):
        failure = subprocess.CalledProcessError(100, ['apt-get', 'update'])
        with patch.dict(os.environ, {'GITHUB_ACTIONS': 'true'}, clear=True), \
             patch.object(release_package.platform, 'freedesktop_os_release',
                          return_value={'ID': 'ubuntu', 'VERSION_ID': '22.04'}), \
             patch.object(release_package, 'host_arch', return_value='x64'), \
             patch.object(release_package.Path, 'is_file', return_value=True), \
             patch.object(release_package, 'run') as execute, \
             patch.object(release_package, 'update_indexes', side_effect=[failure, None]) as refresh, \
             patch.object(release_package, 'install_packages') as install:
            release_package.prepare_compatibility_environment()
        self.assertEqual(refresh.call_count, 2)
        self.assertEqual([record.kwargs['input'] for record in execute.call_args_list[-2:]],
                         [release_package.UBUNTU_MIRROR + '\n'] * 2)
        install.assert_called_once()


class BuildTests(unittest.TestCase):
    def test_release_profile_and_package_overrides_strip_symbols(self):
        manifest = tomllib.loads((build.ROOT/'Cargo.toml').read_text())
        release = manifest['profile']['release']
        self.assertEqual(release['strip'], 'symbols')
        overrides = release.get('package', {})
        self.assertTrue(overrides)
        for name, profile in overrides.items():
            with self.subTest(package=name):
                self.assertEqual(profile.get('strip'), 'symbols')

    def test_release_export_rejects_elf_symbol_tables(self):
        with tempfile.TemporaryDirectory() as temporary:
            payload = Path(temporary)
            for name in workflow_artifacts.RELEASE_BINARIES:
                (payload/name).write_bytes(b'ELF')
            stripped = '  [1] .text PROGBITS 0 1000 20\n'
            with patch.object(workflow_artifacts.subprocess, 'run',
                              return_value=subprocess.CompletedProcess([], 0, stripped)):
                workflow_artifacts.require_stripped_linux_binaries(payload)
            unstripped = stripped + '  [2] .symtab SYMTAB 0 2000 10\n'
            with patch.object(workflow_artifacts.subprocess, 'run',
                              return_value=subprocess.CompletedProcess([], 0, unstripped)):
                with self.assertRaisesRegex(ValueError, 'retains symbols'):
                    workflow_artifacts.require_stripped_linux_binaries(payload)

    def test_android_launcher_uses_a_density_sized_committed_asset(self):
        path = build.ROOT/'resources/icons/app-android.png'
        data = path.read_bytes()
        self.assertEqual(data[:8], b'\x89PNG\r\n\x1a\n')
        self.assertEqual(struct.unpack('>II', data[16:24]), (432, 432))
        self.assertLess(len(data), 200_000)
        source = (build.ROOT/'scripts/android.py').read_text()
        self.assertIn("ROOT/'resources/icons/app-android.png'", source)

    def test_apk_certificate_accepts_numbered_versioned_and_sdk_range_signers(self):
        digest = 'ab'*32
        for output in (
                f'Signer #1 certificate SHA-256 digest: {digest}\n',
                f'Signer #1 certificate SHA-256 digest: {digest.upper()} \r\n',
                f'Signer: certificate SHA-256 digest: {digest}\n',
                f'Signer #1: certificate SHA-256 digest: {digest}\n',
                f'V3.0 Signer: certificate SHA-256 digest: {digest}\n',
                f'V3.1 Signer: (minSdkVersion=33, maxSdkVersion=2147483647) '
                f'certificate SHA-256 digest: {digest}\n',
                f'V3.2 Hybrid Classical Signer: certificate SHA-256 digest: {digest}\n',
                f'Signer (minSdkVersion=28, maxSdkVersion=32) certificate SHA-256 digest: {digest}\n'
                f'Signer (minSdkVersion=33, maxSdkVersion=2147483647) certificate SHA-256 digest: {digest}\n',
                f'Signer (minSdkVersion=36 (dev release=true), maxSdkVersion=2147483647) '
                f'certificate SHA-256 digest: {digest}\n'):
            with self.subTest(output=output), \
                    patch.object(android_apk.subprocess, 'check_output', return_value=output) as execute:
                self.assertEqual(android_apk.certificate(Path('app.apk'), Path('tools')), [digest])
                self.assertIn('--print-certs', execute.call_args.args[0])
        output = (f'Signer #1 certificate SHA-256 digest: {digest}\n'
                  f'Signer #2 certificate SHA-256 digest: {"cd"*32}\n'
                  f'V3.1 Signer: certificate SHA-256 digest: {digest.upper()}\n'
                  f'Source Stamp Signer: certificate SHA-256 digest: {"ef"*32}\n'
                  f'Signer #1 public key SHA-256 digest: {"ef"*32}\n')
        with patch.object(android_apk.subprocess, 'check_output', return_value=output):
            self.assertEqual(android_apk.certificate(Path('app.apk'), Path('tools')), [digest, 'cd'*32])

    def test_apk_certificate_rejects_missing_invalid_and_source_stamp_only_identity(self):
        for output in ('', 'Verifies\n',
                       'Signer #1 public key SHA-256 digest: ' + 'a'*64 + '\n',
                       'Source Stamp Signer certificate SHA-256 digest: ' + 'a'*64 + '\n',
                       'Source Stamp Signer: certificate SHA-256 digest: ' + 'a'*64 + '\n'):
            with self.subTest(output=output), \
                    patch.object(android_apk.subprocess, 'check_output', return_value=output):
                with self.assertRaisesRegex(ValueError, 'certificate is unavailable'):
                    android_apk.certificate(Path('app.apk'), Path('tools'))
        with patch.object(android_apk.subprocess, 'check_output',
                          side_effect=subprocess.CalledProcessError(1, ['apksigner'])):
            with self.assertRaises(subprocess.CalledProcessError):
                android_apk.certificate(Path('app.apk'), Path('tools'))

    def test_apk_certificate_rejects_malformed_signer_even_beside_a_valid_one(self):
        for digest in ('xyz', 'a'*63, 'a'*65, 'a'*64 + ' trailing'):
            for prefix in ('', 'Signer #1 certificate SHA-256 digest: ' + 'b'*64 + '\n'):
                output = prefix + f'V3.0 Signer: certificate SHA-256 digest: {digest}\n'
                with self.subTest(digest=digest, valid_prefix=bool(prefix)), \
                        patch.object(android_apk.subprocess, 'check_output', return_value=output):
                    with self.assertRaisesRegex(ValueError, 'certificate digest is invalid'):
                        android_apk.certificate(Path('app.apk'), Path('tools'))

    def test_apk_resource_compression_preserves_payload_and_mmap_members(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            original, packed = root/'original.apk', root/'packed.apk'
            entries = {
                'assets/GeoIP.dat': b'geo database fixture '*10000,
                'lib/arm64-v8a/libgojni.so': b'core library fixture '*10000,
                'resources.arsc': b'resource table',
                'classes.dex': b'dex bytecode',
            }
            with zipfile.ZipFile(original, 'w') as archive:
                for name, data in entries.items():
                    method = zipfile.ZIP_DEFLATED if name.endswith('.so') else zipfile.ZIP_STORED
                    archive.writestr(name, data, compress_type=method, compresslevel=1)
                archive.writestr('META-INF/CERT.RSA', b'old signature')
                archive.writestr('META-INF/MANIFEST.MF', b'old signature manifest')
                archive.writestr('META-INF/services/example', b'preserved service')
            android_apk.recompress(original, packed)
            self.assertLess(packed.stat().st_size, original.stat().st_size)
            with zipfile.ZipFile(packed) as archive:
                for name, data in entries.items():
                    self.assertEqual(archive.read(name), data)
                self.assertEqual(archive.getinfo('assets/GeoIP.dat').compress_type, zipfile.ZIP_DEFLATED)
                self.assertEqual(archive.getinfo('resources.arsc').compress_type, zipfile.ZIP_STORED)
                self.assertEqual(archive.getinfo('classes.dex').compress_type, zipfile.ZIP_STORED)
                self.assertEqual(archive.read('META-INF/services/example'), b'preserved service')
                self.assertNotIn('META-INF/CERT.RSA', archive.namelist())
                self.assertNotIn('META-INF/MANIFEST.MF', archive.namelist())

    def test_apk_compression_requires_the_same_signer_and_preserves_old_package_on_failure(self):
        for failure in ('none', 'align', 'signer'):
            with self.subTest(failure=failure), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                apk, key = root/'app.apk', root/'debug.keystore'
                key.write_bytes(b'test keystore')
                with zipfile.ZipFile(apk, 'w') as archive:
                    archive.writestr('assets/GeoIP.dat', b'fixture '*10000)
                before = apk.read_bytes()
                commands = []
                def execute(command, **kwargs):
                    commands.append(command)
                    if '-f' in command:
                        if failure == 'align':
                            raise subprocess.CalledProcessError(1, command)
                        shutil.copyfile(command[-2], command[-1])
                    return subprocess.CompletedProcess(command, 0)
                identity = [['a'*64], ['b'*64 if failure == 'signer' else 'a'*64]]
                with patch.dict(os.environ, {'ANDROID_CI_TEST': '1', 'ANDROID_USER_HOME': str(root),
                                              'ANDROID_KEYSTORE_PATH': ''}), \
                        patch.object(android_apk, 'certificate', side_effect=identity), \
                        patch.object(android_apk.subprocess, 'run', side_effect=execute):
                    if failure == 'none':
                        result = android_apk.optimize(apk, root)
                        self.assertGreater(result['saved_bytes'], 0)
                        self.assertLess(len(apk.read_bytes()), len(before))
                        self.assertEqual(len(commands), 3)
                        self.assertIn('--v4-signing-enabled', commands[1])
                    else:
                        with self.assertRaises((subprocess.CalledProcessError, ValueError)):
                            android_apk.optimize(apk, root)
                        self.assertEqual(apk.read_bytes(), before)
                self.assertFalse(list(root.glob('.apk-compress-*')))

    def test_windows_update_gate_handles_spaces_without_quoting_the_option_name(self):
        command = windows._update_handoff_command(
            r'C:\Downloads\COR setup.exe', r'C:\Users\Test User\cor update', 123,
            r'C:\Program Files\Clash of Rust')
        self.assertIn('/CORWAITDIR="C:\\Users\\Test User\\cor update"', command)
        self.assertNotIn('"/CORWAITDIR=', command)
        self.assertTrue(command.endswith('/D=C:\\Program Files\\Clash of Rust'))
        with self.assertRaises(ValueError):
            windows._update_handoff_command('setup.exe', 'bad"path', 123, 'installed')

    def test_windows_reference_installer_refuses_changed_source(self):
        with patch.object(windows_update_tests.subprocess, 'run', return_value=
                          subprocess.CompletedProcess([], 0, b'untrusted installer')), \
                patch.object(windows_update_tests.urllib.request, 'urlopen') as download:
            with self.assertRaisesRegex(ValueError, 'source identity'):
                windows_update_tests.reference_source()
            download.assert_not_called()

    def test_windows_reference_installer_resolves_inputs_before_nsis_changes_directory(self):
        with tempfile.TemporaryDirectory(prefix='installer paths ') as temporary:
            directory = Path(temporary).resolve()
            payload = directory/'payload files'
            payload.mkdir()
            (payload/'LICENSE').write_text('fixture license')
            output = directory/'reference installer'

            def compile_installer(command):
                source = Path(command[-1])
                supplied_payload = Path(next(
                    value.removeprefix('/DPAYLOAD=') for value in command
                    if value.startswith('/DPAYLOAD=')))
                supplied_output = Path(next(
                    value.removeprefix('/DOUTPUT=') for value in command
                    if value.startswith('/DOUTPUT=')))
                self.assertEqual((source.parent/supplied_payload/'LICENSE').read_text(),
                                 'fixture license')
                self.assertTrue(supplied_payload.is_absolute())
                self.assertTrue(supplied_output.is_absolute())
                self.assertEqual(supplied_output, output/'reference-setup.exe')
                self.assertTrue(source.is_file())

            with patch.object(windows_update_tests, 'reference_source', return_value=b'fixture'), \
                    patch.object(windows_update_tests, 'file_version',
                                 return_value='0.7.2') as version, \
                    patch.object(windows_update_tests, 'nsis', return_value='makensis'), \
                    patch.object(windows_update_tests, 'run', side_effect=compile_installer):
                package = windows_update_tests.reference_installer(
                    Path(os.path.relpath(payload)), Path(os.path.relpath(output)))
                self.assertEqual(package, output/'reference-setup.exe')
                version.assert_called_once_with(payload/'clash-of-rust.exe')

    def test_windows_reference_source_fallback_is_bounded_and_checksum_verified(self):
        source = b'fixture installer source'
        digest = hashlib.sha256(source).hexdigest()
        with patch.object(windows_update_tests.subprocess, 'run', return_value=
                          subprocess.CompletedProcess([], 128, b'')), \
                patch.object(windows_update_tests, 'REFERENCE_SHA256', digest), \
                patch.object(windows_update_tests.urllib.request, 'urlopen',
                             return_value=contextlib.nullcontext(io.BytesIO(source))) as download:
            self.assertEqual(windows_update_tests.reference_source(), source)
            self.assertIn(windows_update_tests.REFERENCE_COMMIT, download.call_args.args[0])
            self.assertEqual(download.call_args.kwargs['timeout'], 30)
        with patch.object(windows_update_tests.subprocess, 'run', return_value=
                          subprocess.CompletedProcess([], 0, b'x'*(64*1024+1))):
            with self.assertRaisesRegex(ValueError, 'source identity'):
                windows_update_tests.reference_source()

    def test_windows_acl_barrier_restores_permissions_after_a_failed_assertion(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            target = directory/'settings-defaults.json'
            with patch.object(windows_update_tests.subprocess, 'check_output', return_value=
                              '"fixture","S-1-5-21-123"\n'), \
                    patch.object(windows_update_tests.subprocess, 'run') as execute:
                with self.assertRaisesRegex(AssertionError, 'fixture failure'):
                    with windows_update_tests.write_barrier(target, 'denied', directory):
                        raise AssertionError('fixture failure')
                self.assertEqual(execute.call_count, 3)
                self.assertIn('/deny', execute.call_args_list[1].args[0])
                self.assertIn('/restore', execute.call_args_list[2].args[0])

    def test_windows_update_matrix_restores_access_before_hashing_and_before_retry(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            payload = directory/'payload'
            installed = directory/'installed'
            package = directory/'candidate/setup.exe'
            reference = directory/'reference/setup.exe'
            package.parent.mkdir()
            reference.parent.mkdir()
            (directory/'target').mkdir()
            for name in (
                'clash-of-rust.exe', 'clash-desktop-ui.exe', 'cor.exe',
                'clash-tun-launcher.exe', 'resources/mihomo.exe', 'resources/GeoIP.dat',
                'resources/GeoSite.dat', 'resources/default.yaml',
                'resources/ip-check/LICENSE', 'resources/ip-check/SOURCE.md', 'uninstall.exe',
            ):
                path = payload/name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(b'original payload')
            shutil.copytree(payload, installed)
            active = []
            candidate_barriers = []
            original_hashes = windows_update_tests.installed_hashes

            @contextmanager
            def barrier(path, kind, root):
                self.assertFalse(active)
                active.append((path.relative_to(installed).as_posix(), kind))
                try:
                    yield
                finally:
                    active.clear()

            def readable_hashes(path):
                self.assertFalse(active, 'ACL must be restored before reading installed files')
                return original_hashes(path)

            def execute(installer, arguments, expected_code):
                if installer == package and expected_code == 68:
                    relative, kind = active[0]
                    candidate_barriers.append(relative)
                    file_name = relative if '/' in relative else './'+relative
                    (package.parent/'installer-failure.json').write_text(json.dumps({
                        'schema': 1, 'stage': 'preflight', 'file': file_name,
                        'win32_error': 32 if kind == 'locked' else 5,
                        'exit_code': 68,
                    }))
                elif expected_code == 0:
                    if installer == package:
                        self.assertFalse(active, 'Retry must happen after access is restored')
                    shutil.copytree(payload, installed, dirs_exist_ok=True)

            with patch.object(windows_update_tests, 'ROOT', directory), \
                    patch.object(windows_update_tests, 'os', SimpleNamespace(
                        name='nt', environ={'GITHUB_ACTIONS': 'true'})), \
                    patch.object(windows_update_tests, 'reference_installer',
                                 return_value=reference), \
                    patch.object(windows_update_tests, 'write_barrier', side_effect=barrier), \
                    patch.object(windows_update_tests, 'installed_hashes',
                                 side_effect=readable_hashes), \
                    patch.object(windows_update_tests, 'verify_independent_core') as independent:
                windows_update_tests.verify_write_failures(package, installed, payload, execute)
                independent.assert_called_once()
            report = json.loads((directory/'target/windows-update-report.json').read_text())
            self.assertTrue(report['completed'])
            self.assertEqual(len(candidate_barriers), len(windows_update_tests.CASES))
            for case in report['cases']:
                self.assertTrue(case['attempts'][1]['original_files_unchanged'])
                self.assertTrue(all(attempt['retry_succeeded'] for attempt in case['attempts']))

    def test_windows_mixed_port_is_exclusive_before_binding_both_protocols(self):
        reservations = [MagicMock(), MagicMock()]
        for reservation in reservations:
            reservation.__enter__.return_value = reservation
        reservations[1].getsockname.return_value = ('127.0.0.1', 54048)
        with patch.object(windows_update_tests, 'os', SimpleNamespace(name='nt')), \
                patch.object(socket, 'SO_EXCLUSIVEADDRUSE', 0x101, create=True), \
                patch.object(socket, 'socket', side_effect=reservations):
            with windows_update_tests.reserve_mixed_port() as port:
                self.assertEqual(port, 54048)
                for reservation, address in zip(
                        reservations, (('127.0.0.1', 54048), ('127.0.0.1', 0))):
                    option = call.setsockopt(socket.SOL_SOCKET, 0x101, 1)
                    self.assertLess(reservation.mock_calls.index(option),
                                    reservation.mock_calls.index(call.bind(address)))
        for reservation in reservations:
            reservation.__exit__.assert_called_once()

    def test_windows_independent_http_origin_is_exclusive_before_binding(self):
        server = windows_update_tests.IndependentHTTPServer.__new__(
            windows_update_tests.IndependentHTTPServer)
        server.socket = MagicMock()

        def bind():
            server.socket.setsockopt.assert_called_once_with(socket.SOL_SOCKET, 0x101, 1)

        with patch.object(windows_update_tests, 'os', SimpleNamespace(name='nt')), \
                patch.object(socket, 'SO_EXCLUSIVEADDRUSE', 0x101, create=True), \
                patch.object(windows_update_tests.ThreadingHTTPServer, 'server_bind',
                             side_effect=bind) as parent:
            server.server_bind()
        parent.assert_called_once()
        self.assertFalse(server.allow_reuse_address)
        self.assertFalse(server.allow_reuse_port)

    def test_windows_loopback_port_owners_reads_both_native_tables(self):
        import ctypes

        port = 42122
        loopback = socket.inet_aton('127.0.0.1')
        wildcard = socket.inet_aton('0.0.0.0')
        port_field = struct.pack('!H2s', port, b'\x99\x99')
        tcp_rows = (struct.pack('=I4s4sIII', 2, loopback, port_field, 0, 0, 123),
                    struct.pack('=I4s4sIII', 2, wildcard, port_field, 0, 0, 456))
        udp_rows = (struct.pack('=4s4sI', loopback, port_field, 123),
                    struct.pack('=4s4sI', loopback, port_field, 456),
                    struct.pack('=4s4sI', loopback, struct.pack('!HH', port + 1, 0), 789))

        def native_table(rows, table_class, grows=False):
            payload = struct.pack('=I', len(rows)) + b''.join(rows)

            def query(buffer, size, order, family, requested_class, reserved):
                self.assertEqual((order, family, requested_class, reserved),
                                 (False, socket.AF_INET, table_class, 0))
                size = ctypes.cast(size, ctypes.POINTER(ctypes.c_uint32))
                if buffer is None:
                    size[0] = 4 if grows else len(payload)
                    return 122
                if size[0] < len(payload):
                    size[0] = len(payload)
                    return 122
                ctypes.memmove(buffer, payload, len(payload))
                return 0

            return MagicMock(side_effect=query)

        tcp_table = native_table(tcp_rows, 3, grows=True)
        udp_table = native_table(udp_rows, 1)
        api = SimpleNamespace(GetExtendedTcpTable=tcp_table, GetExtendedUdpTable=udp_table)
        with patch.object(ctypes, 'WinDLL', return_value=api, create=True) as load:
            self.assertEqual(windows_update_tests.windows_loopback_port_owners(port),
                             {'TCP': {123}, 'UDP': {123, 456}})
        load.assert_called_once_with('iphlpapi')
        self.assertEqual(tcp_table.call_count, 3)
        self.assertEqual(udp_table.call_count, 2)

    @unittest.skipUnless(sys.platform == 'win32', 'Windows IP Helper tables')
    def test_windows_loopback_port_owners_reads_real_tcp_listener_and_udp_endpoint(self):
        with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as tcp, \
                socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as udp:
            for endpoint in (tcp, udp):
                endpoint.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
                endpoint.bind(('127.0.0.1', 0))
            tcp.listen()
            for protocol, endpoint in (('TCP', tcp), ('UDP', udp)):
                owners = windows_update_tests.windows_loopback_port_owners(endpoint.getsockname()[1])
                self.assertEqual(owners[protocol], {os.getpid()})

    def test_windows_independent_proxy_rejects_missing_or_foreign_listener(self):
        process = SimpleNamespace(pid=123, poll=lambda: None)
        for tcp, udp in (({456}, {123}), ({123}, set()), ({123}, {456}), ({123}, {123, 456})):
            with self.subTest(tcp=tcp, udp=udp), \
                    patch.object(windows_update_tests, 'windows_loopback_port_owners',
                                 return_value={'TCP': tcp, 'UDP': udp}) as owners, \
                    patch.object(windows_update_tests, 'HTTPConnection') as connect:
                with self.assertRaisesRegex(windows_update_tests.IndependentCoreNotReady,
                                            'PID 123 does not own both listeners') as raised:
                    windows_update_tests.probe_independent_core(process, 42122, None)
                self.assertIn(f'TCP owner PIDs={sorted(tcp)}', str(raised.exception))
                self.assertIn(f'UDP owner PIDs={sorted(udp)}', str(raised.exception))
                owners.assert_called_once_with(42122)
                connect.assert_not_called()

    def test_windows_independent_proxy_rejects_wrong_payload_status_and_origin(self):
        process = SimpleNamespace(pid=123, poll=lambda: None)
        server = SimpleNamespace(server_port=42121, fixture_id='expected-fixture',
                                 last_path='/small')
        for status, body, identity, passed in (
                (200, proxy_benchmark.BLOCK, 'expected-fixture', True),
                (200, proxy_benchmark.BLOCK, 'another-fixture', False),
                (502, b'upstream unavailable', 'expected-fixture', False),
                (200, b'wrong bytes', 'expected-fixture', False),
                (200, proxy_benchmark.BLOCK+b'extra', 'expected-fixture', False)):
            with self.subTest(status=status, length=len(body), identity=identity):
                response = MagicMock(status=status)
                response.read.return_value = body[:len(proxy_benchmark.BLOCK)+1]
                response.getheader.return_value = identity
                connection = MagicMock()
                connection.getresponse.return_value = response
                with patch.object(windows_update_tests, 'windows_loopback_port_owners',
                                  return_value={'TCP': {123}, 'UDP': {123}}), \
                        patch.object(windows_update_tests, 'HTTPConnection',
                                  return_value=connection):
                    if passed:
                        digest = windows_update_tests.probe_independent_core(
                            process, 42122, server)
                        self.assertEqual(digest, hashlib.sha256(body).hexdigest())
                    else:
                        with self.assertRaisesRegex(AssertionError, f'HTTP {status}') as raised:
                            windows_update_tests.probe_independent_core(process, 42122, server)
                        evidence = str(raised.exception)
                        self.assertIn('sha256=', evidence)
                        self.assertIn('proxy_port=42122', evidence)
                        self.assertIn('origin_port=42121', evidence)
                    connection.getresponse.assert_called_once()
                    connection.close.assert_called_once()
        with patch.object(windows_update_tests, 'HTTPConnection') as connect:
            with self.assertRaisesRegex(RuntimeError, 'exited'):
                windows_update_tests.probe_independent_core(
                    SimpleNamespace(poll=lambda: 1), 42122, server)
        connect.assert_not_called()

    def test_windows_independent_duplicate_ports_close_origin_before_starting_core(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            resources = directory/'payload/resources'
            resources.mkdir(parents=True)
            for name in ('mihomo.exe', 'GeoIP.dat', 'GeoSite.dat', 'Country.mmdb', 'ASN.mmdb'):
                (resources/name).write_bytes(b'fixture')
            server = MagicMock(server_port=54048)
            context = MagicMock()
            context.__enter__.return_value = server
            with patch.object(windows_update_tests, 'reserve_mixed_port',
                              return_value=contextlib.nullcontext(54048)), \
                    patch.object(windows_update_tests, 'IndependentHTTPServer',
                                 return_value=context), \
                    patch.object(windows_update_tests.subprocess, 'Popen') as launch:
                with self.assertRaisesRegex(AssertionError, 'distinct ports'):
                    with windows_update_tests.independent_core(directory/'payload', directory):
                        self.fail('Overlapping fixture ports were accepted')
            launch.assert_not_called()
            context.__exit__.assert_called_once()

    def test_windows_independent_only_unmarked_empty_502_without_origin_is_not_ready(self):
        process = SimpleNamespace(pid=123, poll=lambda: None)
        for status, body, identity, last_path, expected in (
                (502, b'', None, None, windows_update_tests.IndependentCoreNotReady),
                (502, b'', 'expected-fixture', None, AssertionError),
                (502, b'', 'another-fixture', None, AssertionError),
                (502, b'', '', None, AssertionError),
                (502, b'upstream error', None, None, AssertionError),
                (503, b'', None, None, AssertionError),
                (200, b'', None, None, AssertionError),
                (502, b'', None, '/small', AssertionError)):
            with self.subTest(status=status, body=body, identity=identity, last_path=last_path):
                server = SimpleNamespace(server_port=42121, fixture_id='expected-fixture',
                                         last_path=last_path)
                response = MagicMock(status=status)
                response.read.return_value = body
                response.getheader.return_value = identity
                connection = MagicMock()
                connection.getresponse.return_value = response
                with patch.object(windows_update_tests, 'windows_loopback_port_owners',
                                  return_value={'TCP': {123}, 'UDP': {123}}), \
                        patch.object(windows_update_tests, 'HTTPConnection', return_value=connection):
                    with self.assertRaises(expected):
                        windows_update_tests.probe_independent_core(process, 42122, server)
                connection.close.assert_called_once()

    def test_windows_independent_readiness_waits_for_verified_traffic_and_keeps_first_error(self):
        process = SimpleNamespace(poll=lambda: None)
        probe = MagicMock(side_effect=[
            windows_update_tests.IndependentCoreNotReady('HTTP 502 before routing'),
            ConnectionRefusedError('not listening'),
            'verified fixture digest',
        ])
        record = {}
        with patch.object(windows_update_tests.time, 'sleep') as sleep:
            windows_update_tests.wait_independent_core(process, probe, record)
        self.assertTrue(record['completed'])
        self.assertEqual(record['attempts'], 3)
        self.assertEqual(record['probe_sha256'], 'verified fixture digest')
        self.assertEqual(record['transient_errors'],
                         ['HTTP 502 before routing', 'not listening'])
        self.assertEqual(sleep.call_count, 2)

    def test_windows_independent_readiness_rejects_wrong_payload_timeout_and_process_exit(self):
        for outcome in ('wrong-payload', 'timeout', 'core-exit'):
            with self.subTest(outcome=outcome):
                process = SimpleNamespace(poll=lambda: 1 if outcome == 'core-exit' else None)
                failure = AssertionError('wrong payload') if outcome == 'wrong-payload' else \
                    windows_update_tests.IndependentCoreNotReady('HTTP 502 before routing')
                probe = MagicMock(side_effect=failure)
                record = {}
                with patch.object(windows_update_tests.time, 'sleep') as sleep, \
                        patch.object(windows_update_tests.time, 'monotonic',
                                     side_effect=[0, 0, 21]):
                    with self.assertRaises(type(failure)):
                        windows_update_tests.wait_independent_core(process, probe, record)
                self.assertFalse(record['completed'])
                self.assertEqual(probe.call_count, 2 if outcome == 'timeout' else 1)
                self.assertEqual(sleep.call_count, 1 if outcome == 'timeout' else 0)

    def test_windows_independent_fixture_releases_only_started_resources_on_each_exit(self):
        for outcome in ('config-fails', 'worker-fails', 'core-fails', 'success'):
            with self.subTest(outcome=outcome), tempfile.TemporaryDirectory() as temporary:
                directory = Path(temporary)
                resources = directory/'payload/resources'
                resources.mkdir(parents=True)
                for name in ('mihomo.exe', 'GeoIP.dat', 'GeoSite.dat', 'Country.mmdb', 'ASN.mmdb'):
                    (resources/name).write_bytes(b'fixture')
                events = []
                server = MagicMock(server_port=42121)
                server.shutdown.side_effect = lambda: events.append('shutdown')
                context = MagicMock()
                context.__enter__.return_value = server
                context.__exit__.side_effect = lambda *arguments: events.append('close')
                worker = MagicMock()
                worker.join.side_effect = lambda **arguments: events.append('join')
                if outcome == 'worker-fails':
                    worker.start.side_effect = RuntimeError('worker start failed')
                process = MagicMock()
                process.poll.return_value = None
                launch = MagicMock()
                launch.return_value.__enter__.return_value = process
                if outcome == 'core-fails':
                    launch.side_effect = RuntimeError('core launch failed')
                save_config = MagicMock()
                if outcome == 'config-fails':
                    save_config.side_effect = RuntimeError('config save failed')
                with patch.object(windows_update_tests, 'reserve_mixed_port',
                                  return_value=contextlib.nullcontext(42122)), \
                        patch.object(windows_update_tests, 'IndependentHTTPServer',
                                     return_value=context), \
                        patch.object(windows_update_tests, 'write_json', save_config), \
                        patch.object(windows_update_tests.threading, 'Thread',
                                     return_value=worker), \
                        patch.object(windows_update_tests.subprocess, 'Popen', launch), \
                        patch.object(windows_update_tests.subprocess, 'CREATE_NO_WINDOW',
                                     0x08000000, create=True), \
                        patch.object(windows_update_tests, 'probe_independent_core',
                                     return_value='fixture digest'):
                    if outcome == 'success':
                        with windows_update_tests.independent_core(
                                directory/'payload', directory) as (child, executable, config, probe):
                            self.assertIs(child, process)
                            self.assertTrue(executable.is_file())
                            self.assertEqual(probe(), 'fixture digest')
                        process.terminate.assert_called_once()
                        process.wait.assert_called_once_with(timeout=10)
                    else:
                        with self.assertRaisesRegex(RuntimeError, 'failed'):
                            with windows_update_tests.independent_core(
                                    directory/'payload', directory):
                                self.fail('Failed startup yielded a running core')
                self.assertEqual(
                    events, ['shutdown', 'join', 'close']
                    if outcome in ('core-fails', 'success') else ['close'])
                if outcome in ('config-fails', 'worker-fails'):
                    launch.assert_not_called()

    def test_windows_mixed_port_retries_conflicts_and_reserves_both_protocols(self):
        sockets = [MagicMock() for index in range(4)]
        for reservation in sockets:
            reservation.__enter__.return_value = reservation
        sockets[1].getsockname.return_value = ('127.0.0.1', 53047)
        sockets[0].bind.side_effect = PermissionError('TCP port excluded')
        sockets[3].getsockname.return_value = ('127.0.0.1', 54048)
        with patch.object(windows_update_tests.random, 'sample', return_value=[54048]), \
                patch.object(windows_update_tests.socket, 'socket', side_effect=sockets) as create:
            with windows_update_tests.reserve_mixed_port() as port:
                self.assertEqual(port, 54048)
                sockets[1].bind.assert_called_once_with(('127.0.0.1', 0))
                sockets[0].bind.assert_called_once_with(('127.0.0.1', 53047))
                sockets[3].bind.assert_called_once_with(('127.0.0.1', 54048))
                sockets[2].bind.assert_called_once_with(('127.0.0.1', 54048))
                for reservation in sockets[:2]:
                    reservation.__exit__.assert_called_once()
                for reservation in sockets[2:]:
                    reservation.__exit__.assert_not_called()
            self.assertEqual(create.call_args_list, [
                call(socket.AF_INET, socket.SOCK_STREAM),
                call(socket.AF_INET, socket.SOCK_DGRAM),
            ] * 2)
        for reservation in sockets:
            reservation.__exit__.assert_called_once()

    def test_windows_mixed_port_retries_more_than_thirty_two_udp_exclusions(self):
        reservations = [MagicMock() for index in range(68)]
        for reservation in reservations:
            reservation.__enter__.return_value = reservation
        reservations[1].getsockname.return_value = ('127.0.0.1', 53047)
        reservations[0].bind.side_effect = PermissionError('TCP port excluded')
        for udp in reservations[3:-1:2]:
            udp.bind.side_effect = PermissionError('UDP port excluded')
        reservations[-1].getsockname.return_value = ('127.0.0.1', 12032)
        with patch.object(windows_update_tests.random, 'sample',
                          return_value=list(range(12000, 12033))), \
                patch.object(windows_update_tests.socket, 'socket', side_effect=reservations):
            with windows_update_tests.reserve_mixed_port() as port:
                self.assertEqual(port, 12032)
                reservations[-2].bind.assert_called_once_with(('127.0.0.1', 12032))
                reservations[-1].bind.assert_called_once_with(('127.0.0.1', 12032))
        for reservation in reservations:
            reservation.__exit__.assert_called_once()

    def test_windows_mixed_port_reserves_and_releases_both_real_protocols(self):
        with windows_update_tests.reserve_mixed_port() as port:
            for kind in (socket.SOCK_STREAM, socket.SOCK_DGRAM):
                with self.subTest(kind=kind), socket.socket(socket.AF_INET, kind) as competing:
                    with self.assertRaises(OSError):
                        competing.bind(('127.0.0.1', port))
        with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as tcp, \
                socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as udp:
            tcp.bind(('127.0.0.1', port))
            udp.bind(('127.0.0.1', port))

    def test_windows_mixed_port_exhaustion_is_bounded_and_closes_sockets(self):
        tcp = MagicMock()
        udp = MagicMock()
        for reservation in (tcp, udp):
            reservation.__enter__.return_value = reservation
        failure = PermissionError('UDP port excluded')
        udp.bind.side_effect = failure
        with patch.object(windows_update_tests.random, 'sample', return_value=[12000, 12001]), \
                patch.object(windows_update_tests.socket, 'socket',
                             side_effect=[tcp, udp] * 3) as create:
            with self.assertRaisesRegex(OSError, 'No available TCP/UDP port') as raised:
                with windows_update_tests.reserve_mixed_port():
                    self.fail('Excluded port was accepted')
        self.assertIs(raised.exception.__cause__, failure)
        self.assertEqual(create.call_count, 6)
        self.assertEqual(tcp.__exit__.call_count, 3)
        self.assertEqual(udp.__exit__.call_count, 3)

    def test_windows_mixed_port_does_not_retry_errors_from_consumer(self):
        tcp = MagicMock()
        udp = MagicMock()
        for reservation in (tcp, udp):
            reservation.__enter__.return_value = reservation
        udp.getsockname.return_value = ('127.0.0.1', 54048)
        with patch.object(windows_update_tests.socket, 'socket',
                          side_effect=[tcp, udp]) as create:
            with self.assertRaisesRegex(OSError, 'HTTP fixture failed'):
                with windows_update_tests.reserve_mixed_port():
                    raise OSError('HTTP fixture failed')
        self.assertEqual(create.call_count, 2)
        tcp.__exit__.assert_called_once()
        udp.__exit__.assert_called_once()

    def test_windows_independent_core_start_failure_discards_previous_installer_error(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            failure = directory/'installer-failure.json'
            failure.write_text('{"exit_code":68}')
            record = {}
            with patch.object(windows_update_tests, 'independent_core',
                              side_effect=RuntimeError('core startup failed')):
                with self.assertRaisesRegex(RuntimeError, 'core startup failed'):
                    windows_update_tests.verify_independent_core(
                        directory/'setup.exe', directory/'installed', directory/'payload',
                        directory, MagicMock(), record)
            self.assertFalse(record['completed'])
            self.assertIsNone(record['failure'])
            self.assertFalse(failure.exists())

    def test_windows_independent_core_update_checks_traffic_and_preserves_external_files(self):
        for outcome in ('success', 'installer-fails', 'core-exits', 'core-modified',
                        'proxy-fails-after-update'):
            with self.subTest(outcome=outcome), tempfile.TemporaryDirectory() as temporary:
                directory = Path(temporary)
                payload = directory/'payload'
                installed = directory/'自定义安装目录 with spaces'
                external = directory/'separate-core'
                external.mkdir()
                executable = external/'mihomo.exe'
                config = external/'config.yaml'
                executable.write_bytes(b'independent core')
                config.write_text('rules: [MATCH,DIRECT]')
                package = directory/'setup.exe'
                for name in (
                    'clash-of-rust.exe', 'clash-desktop-ui.exe', 'cor.exe',
                    'clash-tun-launcher.exe', 'resources/mihomo.exe',
                    'resources/GeoIP.dat', 'resources/GeoSite.dat',
                ):
                    target = payload/name
                    target.parent.mkdir(parents=True, exist_ok=True)
                    target.write_bytes(b'verified candidate')
                shutil.copytree(payload, installed)
                process = SimpleNamespace(pid=123, poll=lambda: None)
                probes = []

                def probe():
                    probes.append(True)
                    if outcome == 'proxy-fails-after-update' and len(probes) == 2:
                        raise windows_update_tests.IndependentCoreNotReady('HTTP 502 after update')
                    return 'fixture payload digest'

                def execute(installer, arguments, expected_code):
                    self.assertEqual(installer, package)
                    self.assertEqual(arguments, ['/S', '/UPDATE', f'/D={installed}'])
                    self.assertEqual(expected_code, 0)
                    self.assertTrue(probes)
                    self.assertIsNone(process.poll())
                    self.assertNotEqual((installed/'clash-desktop-ui.exe').read_bytes(),
                                        (payload/'clash-desktop-ui.exe').read_bytes())
                    if outcome == 'installer-fails':
                        (directory/'installer-failure.json').write_text(
                            '{"stage":"preflight","exit_code":68}')
                        raise RuntimeError('expected exit 0, got 68')
                    shutil.copytree(payload, installed, dirs_exist_ok=True)
                    if outcome == 'core-exits':
                        process.poll = lambda: 0
                    elif outcome == 'core-modified':
                        config.write_text('unexpectedly modified')

                record = {}
                with patch.object(windows_update_tests, 'independent_core', return_value=
                                  contextlib.nullcontext((process, executable, config, probe))):
                    if outcome == 'installer-fails':
                        with self.assertRaisesRegex(RuntimeError, 'got 68'):
                            windows_update_tests.verify_independent_core(
                                package, installed, payload, directory, execute, record)
                        self.assertFalse(record['completed'])
                        self.assertEqual(record['failure']['exit_code'], 68)
                    elif outcome == 'proxy-fails-after-update':
                        with self.assertRaisesRegex(windows_update_tests.IndependentCoreNotReady,
                                                    'after update'):
                            windows_update_tests.verify_independent_core(
                                package, installed, payload, directory, execute, record)
                        self.assertFalse(record['completed'])
                        self.assertEqual(len(probes), 2)
                    elif outcome in ('core-exits', 'core-modified'):
                        with self.assertRaises(AssertionError):
                            windows_update_tests.verify_independent_core(
                                package, installed, payload, directory, execute, record)
                        self.assertFalse(record['completed'])
                        self.assertIn('error', record)
                    else:
                        windows_update_tests.verify_independent_core(
                            package, installed, payload, directory, execute, record)
                        self.assertTrue(record['completed'])
                        self.assertTrue(record['same_process_alive'])
                        self.assertTrue(record['payload_verified'])
                        self.assertEqual(len(probes), 2)
                self.assertEqual(executable.read_bytes(), b'independent core')
                if outcome != 'core-modified':
                    self.assertEqual(config.read_text(), 'rules: [MATCH,DIRECT]')

    def test_windows_installer_exit_keeps_bounded_failure_context(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            (directory/'installer-failure.json').write_text(
                '{"stage":"preflight","file":"resources/GeoIP.dat"}'+' '*5000)
            with patch.object(windows.subprocess, 'CREATE_NO_WINDOW', 0, create=True), \
                    patch.object(windows.subprocess, 'Popen') as process:
                process.return_value.__enter__.return_value.wait.return_value = 68
                with self.assertRaisesRegex(RuntimeError, 'resources/GeoIP.dat') as error:
                    windows._installer_exit(directory/'setup.exe', ['/S'], 0)
                self.assertLess(len(str(error.exception)), 4300)

    def test_windows_installer_keeps_nsis_directory_unquoted_and_last(self):
        directory = r'C:\自定义 路径\Clash of Rust'
        with patch.object(windows.subprocess, 'CREATE_NO_WINDOW', 0, create=True), \
                patch.object(windows.subprocess, 'Popen') as process:
            process.return_value.__enter__.return_value.wait.return_value = 0
            for prefix in ('/D=', '_?='):
                windows._installer_exit('setup.exe', ['/S', prefix+directory], 0)
                self.assertEqual(process.call_args.args[0], 'setup.exe /S '+prefix+directory)
            with self.assertRaisesRegex(ValueError, 'final argument'):
                windows._installer_exit('setup.exe', ['/D='+directory, '/S'], 0)
            with self.assertRaisesRegex(ValueError, 'Invalid'):
                windows._installer_exit('setup.exe', ['/D="'+directory+'"'], 0)

    def test_installed_update_driver_runs_outside_the_runner_checkout(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            driver = cli_update.stage_test_driver(directory)
            result = subprocess.run([sys.executable, '-B', driver, '--help'], cwd=directory,
                                    text=True, capture_output=True, check=True)
            self.assertIn('--phase', result.stdout)
            self.assertEqual(driver.stat().st_mode & 0o777, 0o644)

    def test_installed_update_environment_uses_only_the_test_account(self):
        home = Path('/home/disposable-account')
        with patch.dict(os.environ, {'HOME': '/root', 'XDG_CONFIG_HOME': '/root/.config',
                                     'CLASH_OF_RUST_DATA_DIR': '/root/private',
                                     'SUDO_UID': '0'}):
            environment = cli_update.phase_environment('disposable-account', '1002', home)
        result = subprocess.run(
            [sys.executable, '-B', '-c', 'import json, os; print(json.dumps(dict(os.environ)))'],
            env=environment, text=True, capture_output=True, check=True)
        observed = json.loads(result.stdout)
        self.assertEqual(observed['HOME'], str(home))
        self.assertEqual(observed['XDG_CONFIG_HOME'], str(home/'.config'))
        self.assertEqual(observed['XDG_DATA_HOME'], str(home/'.local/share'))
        self.assertEqual(observed['USER'], 'disposable-account')
        self.assertEqual(observed['XDG_RUNTIME_DIR'], '/run/user/1002')
        self.assertNotIn('CLASH_OF_RUST_DATA_DIR', observed)
        self.assertNotIn('SUDO_UID', observed)

    def test_terminal_update_result_requires_helper_exit_and_a_persisted_terminal_state(self):
        for code, state, accepted in ((0, 'succeeded', True), (0, 'failed', True),
                                      (0, 'preparing', False), (0, 'installing', False),
                                      (1, 'succeeded', False)):
            with self.subTest(code=code, state=state), \
                    patch.object(cli_update.subprocess, 'run',
                                 return_value=subprocess.CompletedProcess([], code, '', 'helper error')), \
                    patch.object(cli_update, 'cli', return_value={'state': state}):
                if accepted:
                    self.assertEqual(cli_update.run_helper(Path('/fixture/update'), Path('/fixture/data')),
                                     {'state': state})
                else:
                    with self.assertRaisesRegex(AssertionError, 'terminal result'):
                        cli_update.run_helper(Path('/fixture/update'), Path('/fixture/data'))

    def test_terminal_update_staging_preserves_optional_service_identity(self):
        for service in (None, {'unit_file': '/home/example/.config/systemd/user/clash-of-rust-cli.service',
                               'unit_sha256': 'a'*64, 'enabled': 'enabled', 'tun_authorization': True}):
            with self.subTest(service=service), tempfile.TemporaryDirectory() as temporary:
                directory = Path(temporary)
                data = directory/'data'
                data.mkdir()
                settings = {'update_prereleases': True, 'proxy_mode': 'tun'}
                (data/'settings.json').write_text(json.dumps(settings))
                package = directory/'candidate.deb'
                package.write_bytes(b'candidate package')
                executable = directory/'cor'
                executable.write_bytes(b'copied updater')
                staged = directory/'update'
                staged.mkdir()
                with patch.object(cli_update, 'CLI', executable), \
                        patch.object(cli_update.tempfile, 'mkdtemp', return_value=str(staged)), \
                        patch.object(cli_update, 'endpoint', return_value={'pid': 2468}), \
                        patch.object(cli_update, 'invoke',
                                     return_value=subprocess.CompletedProcess([], 0, '0.7.2\n', '')):
                    self.assertEqual(cli_update.stage(package, data, True, service), staged)
                plan = json.loads((staged/'plan.json').read_text())
                self.assertEqual(plan['terminal'].get('user_service'), service)
                self.assertEqual(plan['data_dir'], str(data))
                self.assertEqual(plan['parent'], 2468)
                self.assertEqual(plan['terminal']['settings_sha256'], hashlib.sha256(
                    json.dumps(settings, ensure_ascii=False, separators=(',', ':')).encode()).hexdigest())
                self.assertEqual((staged/'package.deb').read_bytes(), package.read_bytes())
                self.assertEqual(json.loads((data/'update-install.json').read_text())['state'], 'preparing')

    def test_arch_update_cleanup_handles_completed_handoff_without_masking_failures(self):
        for outcome in ('succeeded', 'update-failed', 'cleanup-denied'):
            with self.subTest(outcome=outcome), tempfile.TemporaryDirectory() as temporary:
                directory = Path(temporary)
                staged = directory/'staged'
                staged.mkdir()
                report = directory/'report'

                def cli(data, *arguments):
                    data.mkdir(parents=True, exist_ok=True)
                    settings = data/'settings.json'
                    if not settings.exists():
                        settings.write_text('{}')
                    return {'running': False}

                def helper(_, __):
                    if outcome != 'cleanup-denied':
                        shutil.rmtree(staged)
                    if outcome == 'update-failed':
                        raise AssertionError('original update failure')
                    return {'state': 'succeeded', 'error': False, 'message': 'done'}

                remove = shutil.rmtree

                def cleanup(path, *args, **kwargs):
                    if outcome == 'cleanup-denied' and Path(path) == staged:
                        raise PermissionError('cleanup denied')
                    return remove(path, *args, **kwargs)

                with patch.object(cli_update.os, 'geteuid', return_value=1000, create=True), \
                        patch.object(cli_update.os, 'kill'), \
                        patch.object(cli_update.subprocess, 'Popen') as process, \
                        patch.object(cli_update, 'endpoint',
                                     side_effect=[{'pid': 123}, {'pid': 456}, None]), \
                        patch.object(cli_update, 'cli', side_effect=cli), \
                        patch.object(cli_update, 'stage', return_value=staged), \
                        patch.object(cli_update, 'run_helper', side_effect=helper), \
                        patch.object(cli_update.shutil, 'rmtree', side_effect=cleanup):
                    process.return_value.poll.return_value = 0
                    if outcome == 'succeeded':
                        cli_update.exercise_arch(directory/'candidate.pkg.tar.zst', '0.7.3', report)
                        self.assertEqual(json.loads((report/'arch-update.json').read_text())['status'], 'passed')
                    elif outcome == 'update-failed':
                        with self.assertRaisesRegex(AssertionError, 'original update failure'):
                            cli_update.exercise_arch(directory/'candidate.pkg.tar.zst', '0.7.3', report)
                    else:
                        with self.assertRaisesRegex(PermissionError, 'cleanup denied'):
                            cli_update.exercise_arch(directory/'candidate.pkg.tar.zst', '0.7.3', report)

    def test_installed_terminal_update_is_not_run_in_a_development_environment(self):
        with patch.dict(os.environ, {'GITHUB_ACTIONS': 'false'}), \
                patch.object(sys, 'argv', ['test-cli-update.py', '--package', '/candidate.deb']), \
                patch.object(cli_update.subprocess, 'run') as commands:
            with self.assertRaisesRegex(RuntimeError, 'disposable Actions'):
                cli_update.main()
            commands.assert_not_called()

    def test_ci_policy_keeps_real_network_smoke_and_selects_changed_specialties(self):
        basic = 'basicSystemProxyAndTun'
        routing = 'applicationRoutingPersistsAndKeepsOtherAppsOnline'
        lifecycle = 'localProxyAndRealTunCarryTrafficAndDisconnectCleanly'
        tile = 'quickTileRestoresColdCoreWithoutOpeningTheActivity'
        diagnostic = 'measurementDiagnosticsDistinguishFailuresAndExport'
        seasonal = ('themePackageImportAndFailure', 'themePackageReopenExportAndRemove',
                    'seasonalPreviewStylesAndTabletInsets')
        core = ci_test_policy.DOWNLOADED_CORE_CASE
        source = (build.ROOT/'apps/android/app/src/androidTest/java/org/clashofrust/android/ProxyTunTest.java').read_text()
        for name in (basic, routing, lifecycle, tile, diagnostic, *seasonal, core):
            self.assertRegex(source, r'@Test\s+public\s+void\s+'+name+r'\s*\(')
        with patch.dict(os.environ, {'COR_CI_EXTENDED_TESTS': 'false',
                                     'COR_CI_ANDROID_ROUTING_TESTS': 'false',
                                     'COR_CI_ANDROID_DIAGNOSTICS_TESTS': 'false',
                                     'COR_CI_LINUX_USER_TESTS': 'false',
                                     'COR_CI_UPDATE_TESTS': 'false',
                                     'COR_CI_DESKTOP_UI_TESTS': 'false',
                                     'COR_CI_MOBILE_UI_TESTS': 'false'}):
            self.assertEqual(ci_test_policy.android_cases(), (basic,))
            self.assertFalse(ci_test_policy.linux_user_tests())
            self.assertFalse(ci_test_policy.desktop_ui_tests())
            self.assertFalse(ci_test_policy.mobile_ui_tests())
            self.assertFalse(ci_test_policy.update_tests())
            self.assertEqual(ci_test_policy.select([]), {
                'extended_tests': False, 'android_routing_tests': False, 'android_diagnostics_tests': False,
                'linux_user_tests': False,
                'desktop_ui_tests': False, 'mobile_ui_tests': False,
                'proxy_benchmark': False, 'update_tests': False})
            self.assertTrue(ci_test_policy.select([
                'apps/android/app/src/main/java/org/clashofrust/android/ApplicationRouting.java'
            ])['android_routing_tests'])
            self.assertTrue(ci_test_policy.select([
                'apps/android/native/src/application_routing_mode.rs'
            ])['android_routing_tests'])
            self.assertTrue(ci_test_policy.select([
                'crates/client-runtime/src/platform/host_network/linux.rs'
            ])['linux_user_tests'])
            for path in ('crates/client-runtime/src/platform/host_network/ipv6.rs',
                         'crates/client-core/src/connection/mod.rs',
                         'crates/client-core/src/controller/mod.rs',
                         'crates/client-core/src/dns.rs',
                         'crates/client-core/src/runtime/logging.rs',
                         'crates/client-runtime/src/platform/linux/startup.rs',
                         'crates/client-runtime/src/platform/network/mod.rs',
                         'crates/client-runtime/src/control/network.rs',
                         'crates/client-runtime/src/engine/recovery.rs',
                         'scripts/tun_ipv6_lifecycle.py',
                         'scripts/ci_test_policy.py',
                         'apps/desktop/tests/core_integration.rs',
                         'apps/desktop/tests/support/protected_dns.rs'):
                self.assertTrue(ci_test_policy.select([path])['linux_user_tests'], path)
            self.assertTrue(ci_test_policy.select([
                'crates/client-ui/ui/pages/proxies.slint'
            ])['desktop_ui_tests'])
            self.assertTrue(ci_test_policy.select([
                'vendor/winit/src/platform_impl/linux/x11/resize_sync.rs'
            ])['desktop_ui_tests'])
            for path in ('crates/client-core/src/config/mod.rs',
                         'crates/client-core/src/protection/mod.rs',
                         'crates/client-runtime/src/control/mod.rs',
                         'crates/client-core/src/detection/tools/transport.rs',
                         'crates/client-core/src/detection/tools/tests.rs',
                         'crates/client-core/src/detection/probe.rs',
                         'crates/client-core/src/runtime/logging.rs',
                         'crates/client-core/src/application_rules/groups.rs',
                         'Cargo.toml',
                         'Cargo.lock',
                         'apps/desktop/Cargo.toml',
                         'apps/desktop-ui/Cargo.toml',
                         'apps/desktop-ui/build.rs',
                         'crates/desktop-shell/Cargo.toml',
                         'crates/desktop-protocol/schema.rs',
                         'scripts/run-ci.py',
                         'scripts/macos_ci.py',
                         'scripts/ci_test_policy.py'):
                self.assertTrue(ci_test_policy.select([path])['desktop_ui_tests'], path)
            for path in ('crates/client-ui/ui/mobile/shared/pages.slint',
                         'apps/android/app/src/androidTest/java/org/clashofrust/android/ProxyTunTest.java',
                         'apps/android/native/src/android.rs',
                         'apps/android/native/tests/mobile_lists.rs',
                         'translations/android/rust/en.json',
                         'crates/mobile-ffi/src/lib.rs'):
                selected = ci_test_policy.select([path])
                self.assertTrue(selected['mobile_ui_tests'], path)
                self.assertFalse(selected['desktop_ui_tests'], path)
                self.assertFalse(selected['linux_user_tests'], path)
            for path in ('crates/client-ui/ui/pages/proxies.slint',
                         'crates/client-ui/ui/state.slint',
                         'crates/client-ui/ui/components/desktop-copy.slint',
                         'translations/desktop/rust/en.json',
                         'apps/desktop/src/application/ui_tests.rs'):
                selected = ci_test_policy.select([path])
                self.assertTrue(selected['desktop_ui_tests'], path)
                self.assertFalse(selected['mobile_ui_tests'], path)
            for path in ('crates/client-ui/ui/components/controls.slint',
                         'crates/client-ui/ui/icons/network.svg',
                         'crates/client-ui/ui/models.slint',
                         'crates/client-ui/ui/preview-network.slint',
                         'resources/fonts/SourceHanSansCN-Regular.otf',
                         'crates/client-core/src/connection/mod.rs',
                         'crates/client-core/src/controller/mod.rs',
                         'crates/client-core/src/dns.rs',
                         'crates/client-core/src/error_message.rs',
                         'crates/client-core/src/subscription/info.rs',
                         'crates/client-core/src/detection/ip/mod.rs'):
                selected = ci_test_policy.select([path])
                self.assertTrue(selected['desktop_ui_tests'], path)
                self.assertTrue(selected['mobile_ui_tests'], path)
            for path in ('translations/runtime/en.json',
                         'translations/shared/en.json',
                         'translations/languages.rs',
                         'translations/compile_catalog.rs'):
                selected = ci_test_policy.select([path])
                self.assertTrue(selected['linux_user_tests'], path)
                self.assertTrue(selected['desktop_ui_tests'], path)
                self.assertEqual(selected['mobile_ui_tests'],
                                 not path.startswith('translations/runtime/'), path)
            for path in ('crates/client-core/src/config/mod.rs',
                         'crates/client-core/src/protection/mod.rs',
                         'crates/mobile-ffi/src/lib.rs',
                         'crates/client-core/src/application_rules/groups.rs',
                         'apps/android/app/src/main/java/org/clashofrust/android/IncidentNotifications.java'):
                self.assertTrue(ci_test_policy.select([path])['android_routing_tests'], path)
            for path in ('crates/client-runtime/src/update/install/terminal.rs',
                         'crates/client-runtime/src/update/install/terminal/service.rs',
                         'apps/cli/src/service.rs', 'apps/cli/src/service/status.rs',
                         'apps/cli/src/commands/inspection.rs',
                         'apps/cli/src/commands/inspection/catalog.rs',
                         'apps/cli/src/commands/inspection/picker.rs',
                         'crates/client-runtime/src/platform/linux/cli_service.rs',
                         'apps/cli/src/commands/maintenance.rs', 'scripts/test-cli-update.py',
                         'apps/cli/src/tui/mod.rs', 'apps/cli/src/tui/model.rs',
                         'apps/cli/src/tui/form.rs',
                         'installer/clash-of-rust.nsi', 'scripts/windows_ci.py',
                         'translations/windows/nsis/en.nsh',
                         'scripts/windows_update_tests.py', 'scripts/build-installer.py',
                         'crates/client-runtime/src/platform/windows/mod.rs'):
                self.assertTrue(ci_test_policy.select([path])['update_tests'])
        with patch.dict(os.environ, {'COR_CI_EXTENDED_TESTS': 'false',
                                     'COR_CI_ANDROID_ROUTING_TESTS': 'true',
                                     'COR_CI_ANDROID_DIAGNOSTICS_TESTS': 'false'}):
            self.assertEqual(ci_test_policy.android_cases(), (basic, routing, core))
        with patch.dict(os.environ, {'COR_CI_EXTENDED_TESTS': 'false',
                                     'COR_CI_ANDROID_ROUTING_TESTS': 'false',
                                     'COR_CI_ANDROID_DIAGNOSTICS_TESTS': 'false',
                                     'COR_CI_MOBILE_UI_TESTS': 'true'}):
            self.assertEqual(ci_test_policy.android_cases(), (basic, *seasonal))
        with patch.dict(os.environ, {'COR_CI_EXTENDED_TESTS': 'false',
                                     'COR_CI_ANDROID_ROUTING_TESTS': 'false',
                                     'COR_CI_ANDROID_DIAGNOSTICS_TESTS': 'true'}):
            self.assertEqual(ci_test_policy.android_cases(), (basic, diagnostic))
            for path in ('crates/client-core/src/controller/measurement.rs',
                         'apps/android/app/src/main/java/org/clashofrust/android/NetworkOverview.java',
                         'apps/android/native/src/android.rs',
                         'apps/android/app/src/main/java/org/clashofrust/android/IncidentNotifications.java'):
                self.assertTrue(ci_test_policy.select([path])['android_diagnostics_tests'])
        with patch.dict(os.environ, {'COR_CI_EXTENDED_TESTS': 'true'}):
            self.assertEqual(ci_test_policy.android_cases(), (lifecycle, routing, tile, diagnostic, *seasonal, core))
            self.assertTrue(ci_test_policy.linux_user_tests())
            self.assertTrue(ci_test_policy.desktop_ui_tests())
            self.assertTrue(ci_test_policy.mobile_ui_tests())
            self.assertTrue(ci_test_policy.update_tests())

    def test_ci_mobile_ui_targets_exist_and_run_only_in_android_job(self):
        native = build.ROOT/'apps/android/native'
        manifest = tomllib.loads((native/'Cargo.toml').read_text())
        probes = ('mobile_lists', 'scroll_remount', 'claude_report_blocks')
        self.assertFalse(manifest['package']['autotests'])
        self.assertEqual({target['name']: target['required-features'] for target in manifest['test']},
                         {probe: ['mobile-ui-tests'] for probe in probes})
        for target in (*probes, 'language_ui', 'policy_language'):
            path = native/'tests'/(target+'.rs')
            self.assertRegex(path.read_text(), r'#\[test\]\s*fn\s+')
        library = (native/'src/lib.rs').read_text()
        self.assertIn('#[path = "../tests/language_ui.rs"]\nmod language_ui_tests;', library)
        language = (native/'tests/language_ui.rs').read_text()
        self.assertIn('mod policy_language;', language)
        self.assertNotIn('slint::include_modules!', language)
        desktop = (build.ROOT/'scripts/run-ci.py').read_text()
        for target in (*probes, 'language_ui', 'policy_language'):
            self.assertNotIn("'"+target+"'", desktop)

    def test_linux_network_selection_survives_sudo(self):
        specification = importlib.util.spec_from_file_location(
            'proxy_modes', build.ROOT/'scripts/test-proxy-modes.py')
        proxy_modes = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(proxy_modes)
        for selected, acceleration in ((False, 'tcg'), (True, 'kvm'), (True, 'tcg')):
            with self.subTest(selected=selected, acceleration=acceleration), \
                    patch.dict(os.environ, {'GITHUB_ACTIONS': 'true',
                                            'COR_LINUX_VM_ACCELERATION': acceleration,
                                            'COR_CI_EXTENDED_TESTS': 'false',
                                            'COR_CI_LINUX_USER_TESTS': str(selected).lower()}), \
                    patch.object(proxy_modes, 'host_system', return_value='linux'), \
                    patch.object(proxy_modes.Path, 'resolve', autospec=True,
                                 side_effect=lambda path, **kwargs: path), \
                    patch('downloaded_core.fixture', return_value=nullcontext(Path('/core/v1'))), \
                    patch.object(proxy_modes, 'run') as invoke:
                proxy_modes.check(Path('/test/core_integration'), Path('/opt/clash-of-rust'))
            command = invoke.call_args.args[0]
            self.assertEqual('--with-user-tests' in command, selected)
            self.assertEqual('--tcg' in command, acceleration == 'tcg')
            self.assertEqual('--downloaded-core' in command, acceleration != 'tcg')

    def test_proxy_benchmark_selection_survives_the_linux_build_container(self):
        for selected in ('false', 'true'):
            with self.subTest(selected=selected), \
                    patch.dict(os.environ, {'COR_CI_PROXY_BENCHMARK': selected}), \
                    patch.object(linux_ci, 'build_image', return_value='fixture-image'), \
                    patch.object(linux_ci, 'run') as invoke:
                linux_ci.container(['python3', 'scripts/run-ci.py'])
            command = invoke.call_args.args[0]
            position = command.index('COR_CI_PROXY_BENCHMARK')
            self.assertEqual(command[position - 1], '--env')
            self.assertEqual(command[-2:], ['python3', 'scripts/run-ci.py'])

    def test_proxy_benchmark_is_selected_for_transport_changes_and_survives_sudo(self):
        self.assertTrue(ci_test_policy.select([
            'apps/desktop/tests/support/proxy_benchmark.rs'])['proxy_benchmark'])
        self.assertTrue(ci_test_policy.select([
            'crates/client-core/src/subscription/routes.rs'])['proxy_benchmark'])
        self.assertTrue(ci_test_policy.select([
            'crates/client-core/src/controller/mod.rs'])['proxy_benchmark'])
        for path in ('service.rs', 'tun.rs', 'cf.rs', 'native_proxy.rs'):
            self.assertTrue(ci_test_policy.select([
                'crates/client-runtime/src/platform/macos/' + path])['proxy_benchmark'])
        self.assertFalse(ci_test_policy.select(['README.md'])['proxy_benchmark'])
        self.assertTrue(ci_test_policy.select([
            'apps/desktop/tests/support/proxy_benchmark.rs'])['linux_user_tests'])
        self.assertTrue(ci_test_policy.select([
            'scripts/proxy_benchmark.py'])['linux_user_tests'])
        specification = importlib.util.spec_from_file_location(
            'proxy_modes_benchmark', build.ROOT/'scripts/test-proxy-modes.py')
        module = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(module)
        with patch.dict(os.environ, {'GITHUB_ACTIONS': 'true',
                                    'COR_CI_PROXY_BENCHMARK': 'true',
                                    'COR_CI_LINUX_USER_TESTS': 'false',
                                    'COR_CI_EXTENDED_TESTS': 'false'}), \
                patch.object(module, 'host_system', return_value='linux'), \
                patch.object(module.Path, 'resolve', autospec=True,
                             side_effect=lambda path, **kwargs: path), \
                patch('downloaded_core.fixture', return_value=nullcontext(Path('/core/v1'))), \
                patch.object(module, 'run') as invoke:
            module.check(Path('/test/core_integration'), Path('/opt/clash-of-rust'))
        self.assertIn('--proxy-benchmark', invoke.call_args.args[0])

    def test_proxy_benchmark_fixture_serves_identical_verified_http_and_https_payloads(self):
        import ssl
        import urllib.request
        with patch.object(proxy_benchmark, 'BODY_SIZE', len(proxy_benchmark.BLOCK)), \
                patch.object(proxy_benchmark, 'save_report') as save:
            with proxy_benchmark.fixture() as environment:
                manifest = json.loads(Path(environment['CLASH_PROXY_BENCHMARK_FIXTURE']).read_text())
                context = ssl.create_default_context(cafile=manifest['certificate'])
                context.verify_flags |= ssl.VERIFY_X509_STRICT
                opener = urllib.request.build_opener(
                    urllib.request.ProxyHandler({}), urllib.request.HTTPSHandler(context=context))
                for url in manifest['urls']:
                    with opener.open(url, timeout=5) as response:
                        body = response.read()
                        self.assertEqual(len(body), manifest['size'])
                        self.assertEqual(hashlib.sha256(body).hexdigest(), manifest['sha256'])
                        self.assertEqual(response.headers['Content-Length'], str(len(body)))
                import http.client
                url = urllib.parse.urlsplit(manifest['urls'][0])
                connection = http.client.HTTPConnection(url.hostname, url.port, timeout=5)
                try:
                    descriptor = None
                    for _ in range(3):
                        connection.request('GET', '/small')
                        response = connection.getresponse()
                        self.assertEqual(response.read(), proxy_benchmark.BLOCK)
                        self.assertFalse(response.will_close)
                        current = connection.sock.getsockname()
                        if descriptor is not None:
                            self.assertEqual(current, descriptor)
                        descriptor = current
                finally:
                    connection.close()
                request = urllib.request.Request(manifest['latency_url'], method='HEAD')
                with opener.open(request, timeout=5) as response:
                    self.assertEqual(response.status, 204)
                    self.assertEqual(response.read(), b'')
                    waited = float(response.headers['X-Cor-Fixture-Wait-Ms'])
                    self.assertGreaterEqual(waited, proxy_benchmark.LATENCY_SECONDS * 1000)
                Path(manifest['report']).write_text('{"complete": true}')
            save.assert_called_once()
            self.assertFalse(Path(manifest['certificate']).exists())

    def test_proxy_benchmark_rejects_missing_or_partial_reports_without_masking_test_failure(self):
        for report in (None, {'complete': False}):
            with self.subTest(report=report), \
                    patch.object(proxy_benchmark, 'save_report') as save:
                with self.assertRaisesRegex(RuntimeError, 'did not'):
                    with proxy_benchmark.fixture() as environment:
                        manifest = json.loads(Path(environment['CLASH_PROXY_BENCHMARK_FIXTURE']).read_text())
                        if report is not None:
                            Path(manifest['report']).write_text(json.dumps(report))
                self.assertEqual(save.call_count, int(report is not None))
        with patch.object(proxy_benchmark, 'save_report'):
            with self.assertRaisesRegex(ValueError, 'original failure'):
                with proxy_benchmark.fixture():
                    raise ValueError('original failure')

    def test_proxy_benchmark_preserves_partial_measurements_and_labels_their_scope(self):
        report = {
            'system': 'windows', 'arch': 'x64', 'host': {'logical_cpus': 4},
            'complete': False, 'error': 'TLS handshake timed out',
            'samples': [], 'summaries': [{
                'protocol': 'https', 'route': 'native-http', 'sink': 'memory',
                'median_mib_per_second': 12.5, 'median_first_byte_ms': 4.25,
            }],
            'latency_summaries': [{
                'route': 'controller-loopback-socks', 'median_elapsed_ms': 51.5,
                'median_reported_delay_ms': 25,
            }, {
                'route': 'direct', 'median_elapsed_ms': 25.5,
                'median_reported_delay_ms': None, 'median_server_wait_ms': 25.1,
            }],
        }
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root/'report.json'
            source.write_text(json.dumps(report))
            with patch.object(proxy_benchmark, 'ROOT', root), \
                    patch.dict(os.environ, {'GITHUB_STEP_SUMMARY': str(root/'summary.md')}), \
                    patch('builtins.print'):
                proxy_benchmark.save_report(source)
            preserved = json.loads((root/'target/proxy-benchmark-report/loopback.json').read_text())
            self.assertFalse(preserved['complete'])
            self.assertEqual(preserved['error'], report['error'])
            text = (root/'summary.md').read_text()
            self.assertIn('| https | native-http | memory | 12.50 | 4.25 |', text)
            self.assertIn('| controller-loopback-socks | 51.50 | 25.00 |', text)
            self.assertIn('| direct | 25.50 | — |', text)
            self.assertIn('| direct | 25.50 | — | 25.10 |', text)
            self.assertIn('no public DNS, remote node or GitHub CDN', text)

    def test_previews_reject_a_viewer_without_color_font_support(self):
        for version, supported in [('slint-viewer 1.18.1', False),
                                   ('slint-viewer 1.19.0', True)]:
            with self.subTest(version=version), patch.object(
                    preview_slint.subprocess, 'run',
                    return_value=subprocess.CompletedProcess([], 0, version)):
                if supported:
                    self.assertEqual(preview_slint.rendering_viewer('viewer')['version'], version)
                else:
                    with self.assertRaisesRegex(RuntimeError, 'Accurate emoji previews'):
                        preview_slint.rendering_viewer('viewer')

    def test_previews_keep_the_production_layout_edition(self):
        for arguments in [['--check', 'preview.slint'],
                          ['--screenshot', 'preview.png', 'preview.slint']]:
            with self.subTest(arguments=arguments), patch.object(
                    preview_slint.subprocess, 'run',
                    return_value=subprocess.CompletedProcess([], 0, '', '')) as run:
                preview_slint.run_viewer('viewer', arguments, {})
                self.assertEqual(run.call_args.args[0],
                                 ['viewer', '--edition', '1.19', *arguments])

    def test_previews_use_bundled_font_fallback_instead_of_the_hosts_preferences(self):
        with tempfile.TemporaryDirectory() as temporary, patch.dict(
                os.environ, {'SLINT_FONT_PATH': '/unrelated/font',
                             'SLINT_DEFAULT_FONT': '/unrelated/primary'}):
            environment = preview_slint.preview_environment(Path(temporary))
            self.assertEqual(environment['SLINT_FONT_PATH'],
                             str(build.ROOT/'resources/fonts/NotoColorEmoji-Regular.ttf'))
            self.assertEqual(environment['SLINT_DEFAULT_FONT'],
                             str(build.ROOT/'resources/fonts/SourceHanSansCN-Regular.otf'))

    def test_desktop_scope_uses_the_selected_checkout_members(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root/'Cargo.toml').write_text('[workspace]\nmembers=["apps/desktop"]\n')
            self.assertEqual(build.desktop_cargo_scope(root), ['--workspace'])
            native = root/'apps/android/native'
            native.mkdir(parents=True)
            (native/'Cargo.toml').write_text('[package]\nname="legacy-android-host"\n')
            (root/'Cargo.toml').write_text('[workspace]\nmembers=["apps/desktop","apps/android/native"]\n')
            self.assertEqual(build.desktop_cargo_scope(root), ['--workspace', '--exclude', 'legacy-android-host'])
            future = root/'apps/new-mobile'
            future.mkdir(parents=True)
            (future/'Cargo.toml').write_text('[package]\nname="new-mobile"\n')
            (root/'Cargo.toml').write_text(
                '[workspace]\nmembers=["apps/desktop","apps/android/native","apps/new-mobile"]\n')
            self.assertEqual(build.desktop_cargo_scope(root),
                             ['--workspace', '--exclude', 'legacy-android-host', '--exclude', 'new-mobile'])

    def test_desktop_pipeline_excludes_mobile_without_dropping_shared_sources(self):
        specification = importlib.util.spec_from_file_location('native_ci', build.ROOT/'scripts/run-ci.py')
        native_ci = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(native_ci)
        commands = []

        def capture(command, **kwargs):
            commands.append(command)
        def capture_test(command, **kwargs):
            commands.append(command)
            raise RuntimeError('source checks completed')

        with patch.dict(os.environ, {'COR_CI_EXTENDED_TESTS': 'false'}), \
                patch.object(sys, 'argv', ['run-ci.py', '--system', 'linux', '--arch', 'x64']), \
                patch.object(native_ci, 'host_system', return_value='linux'), \
                patch.object(native_ci, 'host_arch', return_value='x64'), \
                patch.object(local_cache, 'workspace_sources'), \
                patch.object(local_cache, 'compiler_cache_checkpoint'), \
                patch.object(native_ci, 'run', side_effect=capture), \
                patch.object(native_ci, 'cargo_messages', side_effect=capture_test):
            with self.assertRaisesRegex(RuntimeError, 'source checks completed'):
                native_ci.main()
        for command in commands[1:3]:
            excluded = [command[index + 1] for index, value in enumerate(command) if value == '--exclude']
            self.assertEqual(set(excluded), {'clash-mobile-runtime', 'clash-android'})
            self.assertIn('--workspace', command)
        self.assertEqual([command[1] for command in commands], ['fmt', 'clippy', 'build', 'test'])
        self.assertEqual(commands[-1][2:6], ['-p', 'clash-of-rust', '--test', 'core_integration'])
        self.assertIn('--no-run', commands[-1])

    def test_platform_workspace_dependencies_do_not_cross_hosts(self):
        root = build.ROOT
        workspace = tomllib.loads((root/'Cargo.toml').read_text())['workspace']
        manifests = {}
        for member in workspace['members']:
            manifest = tomllib.loads((root/member/'Cargo.toml').read_text())
            manifests[manifest['package']['name']] = manifest
        desktop = {'clash-of-rust', 'clash-desktop-ui', 'clash-desktop-shell',
                   'clash-desktop-protocol', 'clash-client-ui', 'clash-client-runtime', 'clash-cli'}
        mobile = {'clash-android', 'clash-mobile-runtime'}

        def reachable(roots, packages=manifests, inherited=workspace.get('dependencies', {})):
            pending = list(roots)
            seen = set()
            while pending:
                package = pending.pop()
                if package in seen:
                    continue
                seen.add(package)
                manifest = packages[package]
                sections = [manifest, *manifest.get('target', {}).values()]
                for section in sections:
                    for kind in ('dependencies', 'dev-dependencies', 'build-dependencies'):
                        for alias, specification in section.get(kind, {}).items():
                            if isinstance(specification, dict) and specification.get('workspace'):
                                specification = inherited.get(alias, specification)
                            name = specification.get('package', alias) if isinstance(specification, dict) else alias
                            if name in packages:
                                pending.append(name)
            return seen

        self.assertFalse(reachable(desktop) & mobile)
        self.assertFalse(reachable(mobile) & desktop)
        self.assertIn('clash-android', reachable(
            {'fixture-desktop'},
            {'fixture-desktop': {'dev-dependencies': {'renamed': {'workspace': True}}},
             'clash-android': {}},
            {'renamed': {'package': 'clash-android', 'path': 'apps/android/native'}}))

    def test_slint_platform_import_graphs_do_not_cross_hosts(self):
        root = build.ROOT
        ui = (root/'crates/client-ui/ui').resolve()
        imports = re.compile(
            r'\b(?:(?:import|export)\s*\{[^}]*\}\s*from\s*|import\s*)"([^"]+\.slint)"', re.S)

        def visit(roots, forbidden):
            pending = list(roots)
            seen = set()
            while pending:
                source = pending.pop().resolve()
                if source in seen:
                    continue
                seen.add(source)
                self.assertFalse(forbidden(source), str(source))
                for imported in imports.findall(source.read_text()):
                    if imported == 'std-widgets.slint':
                        continue
                    target = (source.parent/imported).resolve()
                    self.assertTrue(target.is_file(), (source, imported))
                    pending.append(target)
            return seen

        desktop_roots = [
            ui/'app.slint', ui/'preview.slint',
            *(ui/'pages').rglob('*.slint'), *(ui/'dialogs').rglob('*.slint'),
            *(ui/'components').glob('desktop-*.slint'),
            *(root/'crates/client-ui/tests').glob('*.rs'),
        ]
        mobile_roots = [
            *(ui/'mobile').rglob('*.slint'),
            *(root/'apps/android/native/tests').glob('*.rs'),
        ]
        def desktop_only(path):
            return (path in (ui/'app.slint', ui/'state.slint', ui/'preview.slint')
                    or path.is_relative_to(ui/'pages') or path.is_relative_to(ui/'dialogs')
                    or path.parent == ui/'components' and path.name.startswith('desktop-'))

        desktop = visit(desktop_roots, lambda path: path.is_relative_to(ui/'mobile'))
        mobile = visit(mobile_roots, desktop_only)
        shared = desktop & mobile
        for source in shared:
            self.assertFalse(desktop_only(source), str(source))
            self.assertFalse(source.is_relative_to(ui/'mobile'), str(source))
        self.assertIn(ui/'components/controls.slint', desktop & mobile)
        self.assertIn(ui/'models.slint', desktop & mobile)

    def test_panels_set_their_own_shadow_and_clip_properties(self):
        # Panel draws its shadow from a hidden ring. The built-in properties
        # would apply to its transparent root and clip or drop that shadow.
        ui = build.ROOT/'crates/client-ui/ui'
        sources = {path: path.read_text() for path in ui.rglob('*.slint')}
        panels = {'Panel'}
        while True:
            derived = {name for text in sources.values()
                       for name, base in re.findall(r'component\s+([\w-]+)\s+inherits\s+([\w-]+)', text)
                       if base in panels} - panels
            if not derived:
                break
            panels |= derived
        names = '|'.join(sorted(panels, key=len, reverse=True))
        element = re.compile(rf'(?<![\w-])(?:{names})\s*\{{')
        builtin = re.compile(r'(?:^|[;{\s])((?:clip|drop-shadow-[\w-]+)\s*:)')
        found = []
        for path, text in sources.items():
            for match in element.finditer(text):
                depth, own = 1, []
                for character in text[match.end():]:
                    depth += (character == '{') - (character == '}')
                    if depth == 0:
                        break
                    if depth == 1 and character not in '{}':
                        own.append(character)
                found += [f'{path.relative_to(ui)}: {name}'
                          for name in builtin.findall(''.join(own))]
        self.assertGreater(len(panels), 10)
        self.assertEqual(found, [])

    def test_macos_proxy_investigation_runs_the_actual_child_readiness_regressions(self):
        specification = importlib.util.spec_from_file_location('native_macos_ci', build.ROOT/'scripts/run-ci.py')
        native_ci = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(native_ci)
        commands = []
        with patch.dict(os.environ, {'COR_CI_EXTENDED_TESTS': 'false',
                                     'COR_CI_PROXY_BENCHMARK': 'true',
                                     'COR_CI_UPDATE_TESTS': 'false'}), \
                patch.object(sys, 'argv', ['run-ci.py', '--system', 'macos', '--arch', 'x64']), \
                patch.object(native_ci, 'host_system', return_value='macos'), \
                patch.object(native_ci, 'host_arch', return_value='x64'), \
                patch.object(local_cache, 'workspace_sources'), \
                patch.object(local_cache, 'compiler_cache_checkpoint'), \
                patch.object(native_ci, 'run', side_effect=lambda command, **kwargs: commands.append(command)), \
                patch.object(native_ci, 'cargo_messages', side_effect=RuntimeError('source checks completed')):
            with self.assertRaisesRegex(RuntimeError, 'source checks completed'):
                native_ci.main()
        self.assertTrue(any('platform::macos::service::tests::' in command
                            and '--no-run' not in command for command in commands))

    def test_macos_ci_runs_preferences_lock_regression_on_both_architectures(self):
        specification = importlib.util.spec_from_file_location('native_macos_lock_ci', build.ROOT/'scripts/run-ci.py')
        native_ci = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(native_ci)
        regression = 'platform::macos::native_proxy::tests::preferences_lock_retries_only_busy_within_budget'
        for arch in ('x64', 'arm64'):
            commands = []
            with self.subTest(arch=arch), \
                    patch.dict(os.environ, {'COR_CI_EXTENDED_TESTS': 'false',
                                             'COR_CI_PROXY_BENCHMARK': 'false',
                                             'COR_CI_DESKTOP_UI_TESTS': 'false',
                                             'COR_CI_UPDATE_TESTS': 'false'}), \
                    patch.object(sys, 'argv', ['run-ci.py', '--system', 'macos', '--arch', arch]), \
                    patch.object(native_ci, 'host_system', return_value='macos'), \
                    patch.object(native_ci, 'host_arch', return_value=arch), \
                    patch.object(local_cache, 'workspace_sources'), \
                    patch.object(local_cache, 'compiler_cache_checkpoint'), \
                    patch.object(native_ci, 'run', side_effect=lambda command, **kwargs: commands.append(command)), \
                    patch.object(native_ci, 'cargo_messages', side_effect=RuntimeError('source checks completed')):
                with self.assertRaisesRegex(RuntimeError, 'source checks completed'):
                    native_ci.main()
            self.assertTrue(any(regression in command and '--exact' in command for command in commands))

    def test_update_changes_run_shared_schedule_config_cli_and_gui_regressions(self):
        specification = importlib.util.spec_from_file_location('native_update_ci', build.ROOT/'scripts/run-ci.py')
        native_ci = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(native_ci)
        commands = []
        with patch.dict(os.environ, {'COR_CI_EXTENDED_TESTS': 'false',
                                     'COR_CI_DESKTOP_UI_TESTS': 'false',
                                     'COR_CI_UPDATE_TESTS': 'true'}), \
                patch.object(sys, 'argv', ['run-ci.py', '--system', 'linux', '--arch', 'x64']), \
                patch.object(native_ci, 'host_system', return_value='linux'), \
                patch.object(native_ci, 'host_arch', return_value='x64'), \
                patch.object(local_cache, 'workspace_sources'), \
                patch.object(local_cache, 'compiler_cache_checkpoint'), \
                patch.object(native_ci, 'run', side_effect=lambda command, **kwargs: commands.append(command)), \
                patch.object(native_ci, 'cargo_messages', side_effect=RuntimeError('source checks completed')):
            with self.assertRaisesRegex(RuntimeError, 'source checks completed'):
                native_ci.main()
        checks = [command for command in commands if len(command) > 1 and command[1] == 'test']
        self.assertTrue(any(command[command.index('-p')+1] == 'clash-cli'
                            and '--test' in command and 'console' in command
                            and '--no-run' not in command for command in checks))
        for package, case in (('clash-client-core', 'update'),
                              ('clash-client-core', 'download::tests::'),
                              ('clash-client-core', 'geodata::tests::'),
                              ('clash-client-runtime', 'update_check_interval'),
                              ('clash-cli', 'update_'),
                              ('clash-of-rust', 'update_')):
            self.assertTrue(any(command[command.index('-p')+1] == package and case in command
                                for command in checks), (package, case, checks))
        for path in ('crates/client-core/src/config/mod.rs',
                     'crates/client-core/src/download.rs',
                     'crates/client-core/src/geodata/mod.rs',
                     'crates/client-core/src/update/schedule.rs',
                     'apps/cli/tests/console.rs'):
            self.assertTrue(ci_test_policy.select([path])['update_tests'])

    def test_desktop_ui_changes_run_targeted_checks_in_linux_container(self):
        specification = importlib.util.spec_from_file_location('native_ui_ci', build.ROOT/'scripts/run-ci.py')
        native_ci = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(native_ci)
        commands = []
        with patch.dict(os.environ, {'COR_CI_EXTENDED_TESTS': 'false',
                                     'COR_CI_DESKTOP_UI_TESTS': 'true'}), \
                patch.object(sys, 'argv', ['run-ci.py', '--system', 'linux', '--arch', 'x64']), \
                patch.object(native_ci, 'host_system', return_value='linux'), \
                patch.object(native_ci, 'host_arch', return_value='x64'), \
                patch.object(local_cache, 'workspace_sources'), \
                patch.object(local_cache, 'compiler_cache_checkpoint'), \
                patch.object(native_ci, 'run', side_effect=lambda command, **kwargs: commands.append(command)), \
                patch.object(native_ci, 'cargo_messages', side_effect=RuntimeError('source checks completed')):
            with self.assertRaisesRegex(RuntimeError, 'source checks completed'):
                native_ci.main()
        clippy = next(command for command in commands if command[1] == 'clippy')
        self.assertIn('--all-targets', clippy)
        ui_checks = [command for command in commands if len(command) > 1 and command[1] == 'test']
        self.assertTrue(any('control::transport::tests::' in command for command in ui_checks))
        self.assertTrue(any('application::ui_tests::resizing_a_node_grid_preserves_odd_tail_nodes_and_their_own_actions'
                            in command for command in ui_checks))
        self.assertTrue(any('application::ui_tests::shortcut_dialog_edits_the_draft_and_keeps_disabled_choices_after_document_release'
                            in command for command in ui_checks))
        self.assertTrue(any('application::ui_tests::appearance_remains_interactive_while_geo_owns_the_engine_and_late_reply_cannot_undo_it'
                            in command for command in ui_checks))
        self.assertTrue(any(command[command.index('-p')+1] == 'clash-client-runtime'
                            and 'control::tests::' in command for command in ui_checks))
        self.assertTrue(any(command[command.index('-p')+1] == 'clash-client-runtime'
                            and 'control::dispatch::tests::' in command for command in ui_checks))
        self.assertTrue(any(command[command.index('-p')+1] == 'clash-cli'
                            and 'tui::tests::' in command and '--no-run' not in command
                            for command in ui_checks))
        self.assertTrue(any(command[command.index('-p')+1] == 'clash-cli'
                            and 'args::tests::' in command and '--no-run' not in command
                            for command in ui_checks))
        self.assertTrue(any(command[command.index('-p')+1] == 'clash-cli'
                            and 'output::tests::localized_errors_translate_known_protection_message_and_preserve_external_values' in command
                            for command in ui_checks))
        for target in ('mobile_lists', 'scroll_remount', 'claude_report_blocks', 'language_ui', 'policy_language'):
            self.assertFalse(any(target in command for command in ui_checks))
        focused = [command for command in ui_checks if command[command.index('-p')+1] == 'clash-of-rust']
        for case in (
                'application::ui_tests::completed_report_survives_navigation_but_cancelled_work_cannot_reappear',
                'application::ui_tests::home_connection_opens_the_selected_preview_in_the_full_list',
                'application::ui_tests::copy_subscription_rule_prefills_a_new_rule_and_preserves_the_original',
                'application::async_state_tests::all_node_progress_and_named_groups_use_distinct_batches',
                'application::async_state_tests::rapid_appearance_style_changes_keep_the_latest_choice_while_busy',
                'application::ui_tests::network_report_follows_language_changes_from_another_client',
                'application::ui_tests::network_tools_remain_reachable_after_scrolling_other_pages',
                'application::ui_tests::remounted_subscription_list_clamps_a_stale_scroll_position',
                'application::ui_tests::remounted_long_pages_preserve_valid_scroll_positions',
                'application::ui_tests::window_controls_remain_available_during_subscription_and_proxy_updates',
                'application::ui_tests::ip_report_shows_each_target_exit_and_its_measurement_state',
                'application::ui_tests::ip_category_status_and_region_popups_drive_report_filters',
                'application::ui_tests::desktop_language_menu_dispatches_stable_tags_in_both_catalogs',
                'application::ui_tests::subscription_usage_changes_language_without_altering_metadata',
                'application::ui_tests::english_sample_actions_fit_and_dispatch_in_a_scaled_dialog',
                'application::ui_tests::english_desktop_validation_and_errors_follow_language',
                'application::ui_tests::english_shared_errors_are_projected_without_changing_drafts_or_evidence',
                'application::ui_tests::unreachable_recheck_notice_tracks_language_without_changing_the_recorded_result',
                'application::ui_tests::unreachable_notice_and_recheck_failure_follow_language',
                'application::ui_tests::client_log_rows_follow_language_and_search_without_changing_source_logs',
                'application::ui_tests::open_client_log_detail_tracks_language_and_keeps_its_original_record',
                'application::ui_tests::log_row_actions_reject_a_different_record_after_language_refresh',
                'application::ui_tests::copy_feedback_waits_for_matching_native_ack_and_resets_without_resizing',
                'application::ui_tests::geo_failure_follows_the_current_language_and_keeps_external_details',
                'application::ui_tests::profile_edit_closes_on_success_independently_of_presentation_language',
                'application::ui_tests::english_desktop_dialogs_show_edit_validation_and_protection_effects',
                'application::interaction::tests::english_delete_confirmation_keeps_the_active_subscription_and_network_consequences',
                'application::interaction::tests::english_diagnostics_feedback_preserves_paths_and_failure_details',
                'application::ui_tests::claude_report_rows_keep_titles_and_labeled_explanations',
                'application::ui_tests::english_claude_report_keeps_original_keys_and_evidence',
                'application::ui_tests::claude_route_section_keeps_each_domain_and_failure',
                'application::ui_tests::claude_guard_block_keeps_status_and_interceptions_together',
                'application::ui_tests::claude_summary_keeps_quality_disagreements_visible_with_many_risks',
                'application::ui_tests::recursive_dns_flags_follow_the_country_without_changing_risk_or_other_signals',
                'application::ui_tests::startup_install_failure_reaches_the_visible_recoverable_notice_and_close_action',
                'application::async_state_tests::initialization_presents_update_failure_after_clearing_the_placeholder_error',
                'application::async_state_tests::successful_update_initialization_keeps_the_tray_warning_actionable',
                'application::ui_tests::protection_locks_rule_controls_and_proxy_mode_without_a_warning_or_draft_change',
                'application::ui_tests::protection_rejects_confirmations_that_would_save_or_delete',
                'application::ui_tests::a_stopped_protected_core_exposes_a_retry_without_disabling_protection',
                'application::ui_tests::a_locked_rules_page_still_accepts_the_global_exit_confirmation',
                'application::ui_tests::entering_proxies_pins_and_expands_the_actual_group_without_reopening_a_manual_collapse',
                'application::ui_tests::delayed_active_group_respects_manual_navigation_and_direct_mode',
                'application::ui_tests::proxy_groups_default_to_all_and_keep_independent_node_pagination',
                'application::ui_tests::group_pagination_button_dispatches_while_protected_and_tracks_saved_state',
                'application::ui_tests::all_proxy_groups_are_scrollable_without_mounting_every_group',
                'application::ui_tests::subscription_pagination_preserves_access_to_the_last_profile_in_both_views',
                'application::dev2_tests::old_settings_receive_default_sort_and_new_preferences_round_trip',
                'application::dev2_tests::retesting_a_target_exit_does_not_show_its_previous_measurement',
                'application::commands::synchronization_tests::protection_allows_observation_and_disable_but_rejects_mutations'):
            self.assertTrue(any(case in command for command in focused), case)
        for command in focused:
            if command[command.index('-p')+1] != 'clash-of-rust' or '--exact' not in command:
                continue
            case = command[command.index('--')-1]
            module, name = case.removeprefix('application::').rsplit('::', 1)
            path = build.ROOT/'apps/desktop/src/application'/(module.split('::')[0]+'.rs')
            if not path.is_file():
                path = build.ROOT/'apps/desktop/src/application/mod.rs'
            self.assertEqual(len(re.findall(r'\bfn\s+' + re.escape(name) + r'\s*\(', path.read_text())), 1, case)
        self.assertTrue(any('application::network_watch::tests::' in command for command in focused))
        prefixes = ('application::network_watch::tests::', 'application::notice::tests::',
                    'application::claude::tests::', 'application::memory_tests::',
                    'application::window_state::tests::')
        for prefix in prefixes:
            self.assertTrue(any(prefix in command for command in focused), prefix)
        self.assertTrue(all(('--exact' in command) == (not any(prefix in command for prefix in prefixes))
                            for command in focused))
        for package, target in (('clash-client-ui', 'ui_models'),
                                ('clash-client-ui', 'emoji'),
                                ('clash-client-ui', 'desktop_lists'),
                                ('clash-desktop-protocol', 'schema'),
                                ('clash-desktop-protocol', '--lib'),
                                ('clash-client-core', 'theme-packs'),
                                ('clash-desktop-ui', '--lib'),
                                ('clash-client-core', '--lib')):
            self.assertTrue(any(command[command.index('-p')+1] == package and target in command
                                for command in ui_checks), (package, target))
        with patch.dict(os.environ, {'COR_CI_DESKTOP_UI_TESTS': 'true'}), \
                patch.object(linux_ci, 'build_image', return_value='test-image'), \
                patch.object(linux_ci, 'run') as run:
            linux_ci.container(['true'])
        arguments = run.call_args.args[0]
        index = arguments.index('COR_CI_DESKTOP_UI_TESTS')
        self.assertEqual(arguments[index - 1], '--env')

    def test_macos_ui_changes_execute_platform_warning_preservation(self):
        specification = importlib.util.spec_from_file_location('native_tray_ci', build.ROOT/'scripts/run-ci.py')
        native_ci = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(native_ci)
        case = 'application::async_state_tests::core_initialization_preserves_a_tray_failure_as_a_recoverable_warning'
        for arch in ('arm64', 'x64'):
            for enabled in ('true', 'false'):
                commands = []
                with self.subTest(arch=arch, enabled=enabled), \
                        patch.dict(os.environ, {'COR_CI_EXTENDED_TESTS': 'false',
                            'COR_CI_DESKTOP_UI_TESTS': enabled, 'COR_CI_UPDATE_TESTS': 'false',
                            'COR_CI_PROXY_BENCHMARK': 'false'}), \
                        patch.object(sys, 'argv', ['run-ci.py', '--system', 'macos', '--arch', arch]), \
                        patch.object(native_ci, 'host_system', return_value='macos'), \
                        patch.object(native_ci, 'host_arch', return_value=arch), \
                        patch.object(local_cache, 'workspace_sources'), \
                        patch.object(local_cache, 'compiler_cache_checkpoint'), \
                        patch.object(native_ci, 'run', side_effect=lambda command, **kwargs: commands.append(command)), \
                        patch.object(native_ci, 'cargo_messages', side_effect=RuntimeError('source checks completed')):
                    with self.assertRaisesRegex(RuntimeError, 'source checks completed'):
                        native_ci.main()
                checks = [command for command in commands if case in command]
                self.assertEqual(len(checks), int(enabled == 'true'))
                for command in checks:
                    self.assertIn('--exact', command)
                    self.assertNotIn('--no-run', command)

    def test_linux_tun_changes_run_agent_and_restart_checks_without_full_suite(self):
        specification = importlib.util.spec_from_file_location('native_tun_ci', build.ROOT/'scripts/run-ci.py')
        native_ci = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(native_ci)
        commands = []
        with patch.dict(os.environ, {'COR_CI_EXTENDED_TESTS': 'false',
                                     'COR_CI_LINUX_USER_TESTS': 'true',
                                     'COR_CI_DESKTOP_UI_TESTS': 'false',
                                     'COR_CI_UPDATE_TESTS': 'false'}), \
                patch.object(sys, 'argv', ['run-ci.py', '--system', 'linux', '--arch', 'x64']), \
                patch.object(native_ci, 'host_system', return_value='linux'), \
                patch.object(native_ci, 'host_arch', return_value='x64'), \
                patch.object(local_cache, 'workspace_sources'), \
                patch.object(local_cache, 'compiler_cache_checkpoint'), \
                patch.object(native_ci, 'run', side_effect=lambda command, **kwargs: commands.append(command)), \
                patch.object(native_ci, 'cargo_messages', side_effect=RuntimeError('source checks completed')):
            with self.assertRaisesRegex(RuntimeError, 'source checks completed'):
                native_ci.main()
        checks = [command for command in commands if len(command) > 1 and command[1] == 'test']
        self.assertEqual(len(checks), 7)
        for package, case in (('clash-client-runtime', 'platform::linux_tun::'),
                              ('clash-client-runtime', 'platform::linux_startup::'),
                              ('clash-client-runtime', 'platform::cli_service::'),
                              ('clash-client-runtime', 'platform::host_network::'),
                              ('clash-client-runtime', 'engine::startup_tests::'),
                              ('clash-client-runtime', 'control::tests::')):
            self.assertTrue(any(command[command.index('-p')+1] == package and case in command
                                for command in checks), (package, case))
        cli = next(command for command in checks if command[command.index('-p')+1] == 'clash-cli')
        self.assertEqual(cli[cli.index('--locked')+1:], ['--', '--test-threads=1'])
        self.assertTrue(ci_test_policy.select([
            'crates/client-runtime/src/platform/linux/tun/terminal_agent.rs'
        ])['linux_user_tests'])

    def test_android_build_uses_a_separate_local_cargo_directory(self):
        local_target = build.ROOT/'target/mobile'
        with patch.dict(os.environ, {'ANDROID_NDK_ROOT': '/tmp/ndk'}, clear=True), \
                patch.object(local_cache, 'workspace_sources') as receipts, \
                patch.object(local_cache, 'compiler_cache_checkpoint'), \
                patch.object(android_build, 'cargo_build') as cargo, \
                patch.object(android_build, 'run') as invoke, \
                patch.object(android_build, 'android_versions',
                             return_value={'platform': '36', 'build_tools': '36.0.0'}), \
                patch.object(android_build.Path, 'mkdir'), \
                patch.object(android_build.shutil, 'copy2', side_effect=RuntimeError('native artifact')) as copy:
            with self.assertRaisesRegex(RuntimeError, 'native artifact'):
                android_build.build('arm64')
        receipts.assert_not_called()
        self.assertTrue(cargo.call_args_list)
        for call in cargo.call_args_list:
            self.assertEqual(call.kwargs['env']['CARGO_TARGET_DIR'], str(local_target))
        self.assertEqual(invoke.call_args.kwargs['env']['CARGO_TARGET_DIR'], str(local_target))
        self.assertEqual(copy.call_args.args[0],
                         local_target/'aarch64-linux-android/release/libclash_mobile.so')
        with patch.dict(os.environ, {'CARGO_TARGET_DIR': 'target'}, clear=True):
            with self.assertRaisesRegex(ValueError, 'separate from desktop'):
                android_build.cargo_target_directory()
        with patch.dict(os.environ, {'CARGO_TARGET_DIR': 'target/other-mobile'}, clear=True):
            self.assertEqual(android_build.cargo_target_directory(), build.ROOT/'target/other-mobile')
        with patch.dict(os.environ, {'GITHUB_ACTIONS': 'true'}, clear=True):
            self.assertEqual(android_build.cargo_target_directory(), build.ROOT/'target')

    def test_android_build_runs_mobile_unit_tests_before_preparing_target_tools(self):
        for arch in ('arm64', 'armv7'):
            with self.subTest(arch=arch), \
                    patch.dict(os.environ, {'COR_CI_EXTENDED_TESTS': 'true'}), \
                    patch.object(local_cache, 'workspace_sources'), \
                    patch.object(android_build, 'cargo_build') as clippy, \
                    patch.object(android_build, 'run', side_effect=RuntimeError('mobile tests executed')) as tests:
                with self.assertRaisesRegex(RuntimeError, 'mobile tests executed'):
                    android_build.build(arch)
                for command in (clippy.call_args.args[0], tests.call_args.args[0]):
                    packages = [command[index + 1] for index, value in enumerate(command) if value == '-p']
                    self.assertEqual(packages, ['clash-mobile-runtime', 'clash-android'])
                    self.assertNotIn('--workspace', command)
                    self.assertIn('--locked', command)
                    self.assertIn('--lib', command)
                    self.assertNotIn('--all-targets', command)
                    self.assertNotIn('--features', command)

    def test_android_mobile_ui_regressions_run_once_in_x64_job(self):
        commands = []

        def capture(command, **kwargs):
            commands.append(command)
            if 'mobile_lists' in command:
                raise RuntimeError('mobile UI tests selected')

        with patch.dict(os.environ, {'COR_CI_EXTENDED_TESTS': 'false',
                                     'COR_CI_ANDROID_ROUTING_TESTS': 'false',
                                     'COR_CI_MOBILE_UI_TESTS': 'true'}), \
                patch.object(local_cache, 'workspace_sources'), \
                patch.object(android_build, 'cargo_build') as clippy, \
                patch.object(android_build, 'run', side_effect=capture):
            with self.assertRaisesRegex(RuntimeError, 'mobile UI tests selected'):
                android_build.build('x64')
        self.assertIn('--all-targets', clippy.call_args.args[0])
        self.assertIn('clash-android/mobile-ui-tests', clippy.call_args.args[0])
        self.assertEqual(len(commands), 1)
        command = commands[0]
        self.assertIn('--lib', command)
        self.assertEqual(command[command.index('-p')+1], 'clash-android')
        self.assertIn('clash-android/mobile-ui-tests', command)
        for target in ('mobile_lists', 'scroll_remount', 'claude_report_blocks'):
            self.assertIn(target, command)
        self.assertNotIn('language_ui', command)
        self.assertNotIn('--no-run', command)

    def test_linux_ci_prepares_resources_on_host_before_entering_container(self):
        with patch.object(sys, 'argv', ['linux_ci.py', 'ci']), \
                patch.object(linux_ci, 'require_actions'), \
                patch.object(linux_ci, 'host_arch', return_value='x64'), \
                patch.object(linux_ci, 'run') as run, \
                patch.object(linux_ci, 'container') as container:
            calls = []
            run.side_effect = lambda command: calls.append(('host', command))
            container.side_effect = lambda command: calls.append(('container', command))
            linux_ci.main()
        self.assertEqual([call[0] for call in calls], ['host', 'container'])
        self.assertEqual(calls[0][1][1:], [
            build.ROOT/'scripts/prepare-resources.py', '--system', 'linux', '--arch', 'x64'])
        self.assertEqual(calls[1][1], [
            'python3', 'scripts/run-ci.py', '--system', 'linux', '--arch', 'x64'])

    def test_isolated_tls_fixture_passes_strict_certificate_validation(self):
        if os.name != 'posix' or not shutil.which('openssl'):
            self.skipTest('POSIX and OpenSSL are required for the isolated certificate fixture')
        specification = importlib.util.spec_from_file_location('linux_tun_fixture', build.ROOT/'scripts/test-linux-tun.py')
        fixture = importlib.util.module_from_spec(specification)
        specification.loader.exec_module(fixture)
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            root = fixture.create_uplink_certificates(directory, ('127.0.0.1', '::1'))
            for hostname in ('127.0.0.1', '::1', 'resolver.fixture.test'):
                identity = '-verify_hostname' if hostname.endswith('.test') else '-verify_ip'
                result = subprocess.run(['openssl', 'verify', '-x509_strict', '-CAfile', str(root),
                                         '-purpose', 'sslserver', identity, hostname, str(directory/'server.crt')],
                                        capture_output=True, text=True)
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_composite_actions_only_use_supported_step_properties(self):
        supported = {'name', 'id', 'if', 'run', 'env', 'shell', 'working-directory',
                     'uses', 'with', 'continue-on-error'}
        for path in (build.ROOT/'.github/actions').glob('*/action.yml'):
            content = path.read_text()
            if not re.search(r'^  using: composite$', content, re.MULTILINE):
                continue
            steps = content.split('\n  steps:\n', 1)[1]
            for entry in re.finditer(r'^(?:    - |      )([a-z][a-z0-9-]*):', steps, re.MULTILINE):
                with self.subTest(action=path.parent.name, property=entry[1]):
                    self.assertIn(entry[1], supported)

    def test_artifact_uploads_use_retry_wrapper_with_wait_and_outputs(self):
        action = (build.ROOT/'.github/actions/upload-artifact-retry/action.yml').read_text()
        self.assertIn("default: '60'", action)
        self.assertEqual(action.count('uses: actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9'), 3)
        self.assertEqual(action.count('sleep "$RETRY_DELAY"'), 2)
        self.assertEqual(action.count('overwrite: true'), 2)
        for output in ('artifact-id', 'artifact-url', 'artifact-digest'):
            self.assertIn(f'  {output}:\n', action)
        for workflow in sorted((build.ROOT/'.github/workflows').glob('*.yml')):
            text = workflow.read_text()
            with self.subTest(workflow=workflow.name):
                self.assertNotIn('uses: actions/upload-artifact@', text)

    def test_windows_crash_readiness_allows_native_suite_startup_budget(self):
        ready = MagicMock()
        ready.is_file.side_effect = [False, False, True]
        kernel = MagicMock()
        kernel.WaitForSingleObject.return_value = 258
        with patch.object(windows.time, 'monotonic', side_effect=[0, 46, 120]), \
             patch.object(windows.time, 'sleep') as pause:
            windows.wait_unelevated_ready(kernel, 12, ready)
        self.assertEqual(pause.call_count, 2)
        self.assertEqual(kernel.WaitForSingleObject.call_count, 2)

    def test_windows_crash_readiness_fails_when_owner_exits_or_cannot_be_inspected(self):
        ready = MagicMock()
        ready.is_file.return_value = False
        for state, message in ((0, 'exited before'), (0xFFFFFFFF, 'wait status')):
            kernel = MagicMock()
            kernel.WaitForSingleObject.return_value = state
            with self.subTest(state=state), patch.object(windows.time, 'sleep') as pause:
                with self.assertRaisesRegex(RuntimeError, message):
                    windows.wait_unelevated_ready(kernel, 12, ready)
                pause.assert_not_called()

    def test_windows_crash_readiness_retains_bounded_timeout(self):
        ready = MagicMock()
        ready.is_file.return_value = False
        kernel = MagicMock()
        kernel.WaitForSingleObject.return_value = 258
        with patch.object(windows.time, 'monotonic', side_effect=[0, 240]), \
             patch.object(windows.time, 'sleep') as pause:
            with self.assertRaisesRegex(TimeoutError, 'did not become ready'):
                windows.wait_unelevated_ready(kernel, 12, ready)
            pause.assert_not_called()

    def test_macos_window_waits_for_native_mapping_and_records_rejected_candidates(self):
        pending = {'windows': [], 'candidates': [{'checks': {'onscreen': False}}]}
        mapped = {'windows': [{'kCGWindowOwnerPID': 42}], 'candidates': []}
        process = MagicMock()
        process.poll.return_value = None
        inspect = MagicMock(side_effect=[(pending, {42: 'clash-desktop-ui'}),
                                         (mapped, {42: 'clash-desktop-ui'})])
        with tempfile.TemporaryDirectory() as temporary, \
             patch.object(macos, 'REPORT', Path(temporary)), \
             patch.object(macos.time, 'sleep') as pause:
            result = macos.wait_for_window(inspect, process, 'installed')
            self.assertEqual(result, (mapped, {42: 'clash-desktop-ui'}))
            self.assertEqual(json.loads((Path(temporary)/'installed-window-observations.json').read_text()),
                             [pending, mapped])
        pause.assert_called_once_with(.5)

    def test_macos_window_wait_reports_candidates_at_bounded_deadline(self):
        pending = {'windows': [], 'candidates': [{'checks': {'minimum_width': False}}]}
        process = MagicMock()
        process.poll.return_value = None
        with tempfile.TemporaryDirectory() as temporary, \
             patch.object(macos, 'REPORT', Path(temporary)), \
             patch.object(macos.time, 'monotonic', side_effect=[0, 30]), \
             patch.object(macos.time, 'sleep') as pause:
            with self.assertRaisesRegex(RuntimeError, r'30 seconds.*minimum_width'):
                macos.wait_for_window(lambda label: (pending, {}), process, 'installed')
        pause.assert_not_called()

    def test_macos_window_wait_rejects_an_exited_owner(self):
        process = MagicMock()
        process.poll.return_value = -11
        process.returncode = -11
        inspect = MagicMock()
        with self.assertRaisesRegex(RuntimeError, r'GUI exited.*-11'):
            macos.wait_for_window(inspect, process, 'installed')
        inspect.assert_not_called()

    def test_macos_cleanup_keeps_primary_failure_and_still_rejects_cleanup_only_failure(self):
        for primary in (RuntimeError('window missing'), None):
            process = MagicMock()
            process.terminate.side_effect = RuntimeError('cleanup failed')
            with self.subTest(primary=primary), tempfile.TemporaryDirectory() as temporary, \
                 patch.object(macos, 'REPORT', Path(temporary)):
                if primary is None:
                    with self.assertRaisesRegex(RuntimeError, 'cleanup failed'):
                        macos.cleanup_gui(process, None, 'installed')
                else:
                    macos.cleanup_gui(process, None, 'installed', primary)
                report = json.loads((Path(temporary)/'installed-cleanup-error.json').read_text())
                self.assertEqual(report, {'error': 'cleanup failed',
                                         'primary_error': str(primary) if primary else None})

    def test_macos_installed_gui_checks_follow_ui_scope_without_requiring_extended_tests(self):
        from macos_package import APP_NAME, BUNDLE_ID, UI_APP, UI_BUNDLE_ID
        for extended, ui, expected in [(False, False, False), (False, True, True),
                                       (True, False, True)]:
            with self.subTest(extended=extended, ui=ui), \
                 tempfile.TemporaryDirectory() as temporary, \
                 patch.object(ci_test_policy, 'extended_tests', return_value=extended), \
                 patch.object(ci_test_policy, 'desktop_ui_tests', return_value=ui), \
                 patch.object(macos, 'mounted') as mounted, \
                 patch.object(macos, 'validate_binary_arch'), \
                 patch.object(macos, 'validate_resources'), \
                 patch.object(macos, 'run'), \
                 patch.object(macos, 'logged'), \
                 patch.object(macos, 'gui_smoke') as gui, \
                 patch.object(macos, 'suite', side_effect=lambda name, operation: operation()):
                root = Path(temporary)
                command = root/'Install and Open.command'
                shutil.copyfile(build.ROOT/'installer/install-and-open.command', command)
                command.chmod(0o755)
                app = root/APP_NAME
                for path, metadata in [
                    (app/'Contents/Info.plist', {
                        'CFBundleIdentifier': BUNDLE_ID, 'ClashOfRustVersion': '0.7.2',
                        'LSMinimumSystemVersion': '14.0'}),
                    (app/UI_APP/'Contents/Info.plist', {
                        'CFBundleIdentifier': UI_BUNDLE_ID, 'LSUIElement': True}),
                ]:
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_bytes(macos.plistlib.dumps(metadata))
                mounted.return_value.__enter__.return_value = root
                macos.installed_package_tests(root/'app.dmg', {
                    'version': '0.7.2', 'arch': 'arm64',
                    'tests': {'core_integration': 'core_integration'},
                }, root/'build')
                gui.assert_called_once()
                self.assertEqual(gui.call_args.args[-1], expected)

    def test_linux_guest_package_preparation_skips_documentation_indexes(self):
        with patch.dict(os.environ, {'COR_LINUX_GUEST': 'true'}), \
             patch.object(release_package, 'run') as execute:
            release_package.prepare_guest_package_environment()
        calls = [call.args[0] for call in execute.call_args_list]
        self.assertEqual(calls, [
            ['sudo', 'debconf-set-selections'],
            ['sudo', 'tee', '/etc/dpkg/dpkg.cfg.d/99-cor-ci-no-docs'],
            ['sudo', 'rm', '-f', '/var/lib/man-db/auto-update'],
        ])
        self.assertIn('man-db man-db/auto-update boolean false\n',
                      execute.call_args_list[0].kwargs['input'])
        self.assertIn('path-exclude=/usr/share/man/*',
                      execute.call_args_list[1].kwargs['input'])

    def test_linux_guest_package_preparation_is_guest_only(self):
        with patch.dict(os.environ, {}, clear=True), \
             patch.object(release_package, 'run') as execute:
            release_package.prepare_guest_package_environment()
        execute.assert_not_called()

    def test_linux_package_install_delegates_timeout_to_root(self):
        with patch.object(linux_apt, 'run') as execute:
            release_package.run_privileged_with_timeout(['apt-get', 'install'], 900)
        execute.assert_called_once_with([
            'sudo', 'env', 'DEBIAN_FRONTEND=noninteractive', 'timeout',
            '--signal=TERM', '--kill-after=30s', '900s', 'apt-get', 'install',
        ])

    def test_linux_baseline_package_install_refreshes_indexes_first(self):
        package = release_package.ROOT/'dist/example.deb'
        failure = subprocess.CalledProcessError(100, ['apt-get', 'update'])
        with patch.dict(os.environ, {'COR_LINUX_BASELINE': '20.04'}, clear=True), \
             patch.object(release_package, 'run'), \
             patch.object(release_package, 'update_indexes', side_effect=failure) as refresh, \
             patch.object(release_package, 'install_packages') as install:
            with self.assertRaises(subprocess.CalledProcessError):
                release_package.linux_package_tests(package, None)
            refresh.assert_called_once_with()
            install.assert_not_called()

    def test_focal_x64_candidate_uses_signed_mirror_after_official_index_failure(self):
        package = release_package.ROOT/'dist/example.deb'
        failure = subprocess.CalledProcessError(100, ['apt-get', 'update'])
        requests = []

        def update(*args, **kwargs):
            if not kwargs.get('options'):
                self.assertEqual(args, (90,))
                self.assertEqual(kwargs['retry_delays'], ())
                raise failure
            options = kwargs['options']
            source = next(item.split('=', 1)[1] for item in options
                          if item.startswith('Dir::Etc::sourcelist='))
            requests.extend(Path(source).read_text().splitlines())

        with patch.dict(os.environ, {'COR_LINUX_BASELINE': '20.04', 'GITHUB_ACTIONS': 'true'}, clear=True), \
             patch.object(release_package, 'run'), \
             patch.object(release_package, 'host_arch', return_value='x64'), \
             patch.object(release_package, 'update_indexes', side_effect=update) as refresh, \
             patch.object(release_package, 'install_packages') as install:
            release_package.install_linux_deb(package)
        self.assertEqual(len(requests), 4)
        self.assertTrue(all('signed-by=/usr/share/keyrings/ubuntu-archive-keyring.gpg' in row
                            and 'https://ubuntu.osuosl.org/ubuntu/' in row for row in requests))
        install.assert_called_once_with(['./dist/example.deb'], **refresh.call_args.kwargs)

    def test_linux_build_image_identity_tracks_pinned_inputs(self):
        value = {'image': 'ubuntu@sha256:' + 'c'*64, 'architectures': {
            'x64': {'python': {'sha256': 'a'*64}}, 'arm64': {'python': {'sha256': 'b'*64}}}}
        identity = linux_ci.image_identity(value, 'x64')
        self.assertNotEqual(identity, linux_ci.image_identity(value, 'arm64'))
        value['image'] = 'ubuntu@sha256:' + 'd'*64
        self.assertNotEqual(identity, linux_ci.image_identity(value, 'x64'))

    def test_linux_build_bootstraps_https_with_runner_trust_and_removes_it_from_context(self):
        value = {'image': 'ubuntu@sha256:' + 'c'*64, 'architectures': {
            'x64': {'python': {'sha256': 'a'*64}}}}
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            archive = root/'python.tar.gz'
            archive.write_bytes(b'portable Python')
            certificates = root/'ca.crt'
            certificates.write_bytes(b'runner trust bundle')
            contexts = []

            def build_image(command, **kwargs):
                context = Path(command[-1])
                contexts.append(context)
                self.assertEqual((context/'bootstrap-ca.crt').read_bytes(), certificates.read_bytes())
                self.assertEqual((context/'python.tar.gz').read_bytes(), archive.read_bytes())
                self.assertEqual((context/'Dockerfile').read_bytes(),
                                 (build.ROOT/'resources/linux/ubuntu20.Dockerfile').read_bytes())

            with patch.object(linux_ci, 'require_actions'), \
                    patch.object(linux_ci, 'inputs', return_value=value), \
                    patch.object(linux_ci, 'host_arch', return_value='x64'), \
                    patch.object(linux_ci, 'download', return_value=archive), \
                    patch.object(linux_ci, 'tools_directory', return_value=root), \
                    patch.object(linux_ci.subprocess, 'run') as inspect, \
                    patch.object(linux_ci, 'system_ca_bundle') as trust, \
                    patch.object(linux_ci, 'run', side_effect=build_image) as execute:
                inspect.return_value.returncode = 0
                linux_ci.build_image()
                trust.assert_not_called()
                execute.assert_not_called()
                inspect.return_value.returncode = 1
                trust.side_effect = RuntimeError('Ubuntu build requires the runner system CA bundle')
                with self.assertRaisesRegex(RuntimeError, 'system CA bundle'):
                    linux_ci.build_image()
                execute.assert_not_called()
                trust.side_effect = None
                trust.return_value = certificates
                linux_ci.build_image()
                execute.assert_called_once()
            self.assertEqual(len(contexts), 1)
            self.assertFalse(contexts[0].exists())

    def test_linux_build_uses_runner_ca_when_standalone_python_has_no_default(self):
        with patch.object(linux_ci.ssl, 'get_default_verify_paths') as trust, \
                patch.object(Path, 'is_file', autospec=True) as exists:
            trust.return_value.cafile = None
            exists.side_effect = lambda path: str(path) == '/etc/ssl/certs/ca-certificates.crt'
            self.assertEqual(linux_ci.system_ca_bundle(), Path('/etc/ssl/certs/ca-certificates.crt'))
            trust.return_value.cafile = '/custom/runner-ca.crt'
            exists.side_effect = lambda path: str(path) == '/custom/runner-ca.crt'
            self.assertEqual(linux_ci.system_ca_bundle(), Path('/custom/runner-ca.crt'))
            exists.return_value = False
            exists.side_effect = None
            with self.assertRaisesRegex(RuntimeError, 'system CA bundle'):
                linux_ci.system_ca_bundle()

    def test_linux_download_revalidates_cached_bytes_and_uses_frozen_digest(self):
        data = b'verified upstream archive'
        for algorithm in ('sha256', 'sha512'):
            record = {'url': 'https://example.invalid/archive',
                      algorithm: hashlib.new(algorithm, data).hexdigest()}
            with self.subTest(algorithm=algorithm), tempfile.TemporaryDirectory() as temporary:
                path = Path(temporary)/'archive'
                path.write_bytes(data)
                with patch.object(build, 'opener') as http:
                    self.assertEqual(linux_ci.download(record, path), path)
                    http.assert_not_called()
                path.write_bytes(b'x'*len(data))
                with patch.object(build, 'opener') as http:
                    http.return_value.open.return_value = io.BytesIO(data)
                    linux_ci.download(record, path)
                self.assertEqual(path.read_bytes(), data)
                path.unlink()
                with patch.object(build, 'opener') as http, \
                        patch.object(build.time, 'sleep'):
                    http.return_value.open.side_effect = lambda *args, **kwargs: io.BytesIO(b'bad')
                    with self.assertRaisesRegex(ValueError, algorithm.upper() + ' mismatch'):
                        linux_ci.download(record, path)
                self.assertFalse(path.exists())
                self.assertFalse(path.with_suffix('.partial').exists())

    def test_vm_image_uses_a_mirror_of_the_same_pinned_image_after_404(self):
        from linux_compatibility_targets import leap_target

        data = b'known image bytes'
        digest = hashlib.sha256(data).hexdigest()
        target = leap_target('16.1', '3.20', 'x64', digest)
        mirror, = target.image_mirrors
        image = {'url': target.image_url, 'sha256': digest}

        def get(request, **options):
            if request.full_url == target.image_url:
                raise urllib.error.HTTPError(request.full_url, 404, 'gone', {}, None)
            self.assertEqual(request.full_url, mirror)
            return io.BytesIO(data)

        with tempfile.TemporaryDirectory() as temporary, \
                patch.object(build, 'opener') as http, patch.object(build.time, 'sleep'):
            path = Path(temporary)/'image.qcow2'
            http.return_value.open.side_effect = get
            self.assertEqual(linux_ci.download_vm_image(image, target.image_mirrors, path), (path, mirror))
            self.assertEqual(path.read_bytes(), data)
            path.unlink()
            http.return_value.open.side_effect = lambda *args, **kwargs: io.BytesIO(b'changed')
            with self.assertRaisesRegex(ValueError, 'SHA256 mismatch'):
                linux_ci.download_vm_image(image, target.image_mirrors, path)
            self.assertEqual(http.return_value.open.call_args.args[0].full_url, target.image_url)
            self.assertFalse(path.exists())

    def test_iso_mirror_sampling_orders_successes_and_preserves_fallbacks(self):
        urls = ('https://first.invalid/image.iso', 'https://fast.invalid/image.iso',
                'https://unavailable.invalid/image.iso')
        speeds = {urls[0]: 1.0, urls[1]: 3.0, urls[2]: None}
        with tempfile.TemporaryDirectory() as temporary, \
                patch.object(linux_ci, 'probe_image_mirror', side_effect=speeds.get) as probe:
            path = Path(temporary)/'image.iso'
            self.assertEqual(linux_ci.order_image_mirrors(urls + urls[:1], path),
                             (urls[1], urls[0], urls[2]))
            self.assertEqual(probe.call_count, 3)
            probe.reset_mock()
            path.write_bytes(b'cached')
            self.assertEqual(linux_ci.order_image_mirrors(urls, path), urls)
            self.assertEqual(linux_ci.order_image_mirrors(urls, path.with_suffix('.qcow2')), urls)
            probe.assert_not_called()

    def test_iso_probe_rejects_incomplete_invalid_and_failed_samples(self):
        for output, returncode, expected in (
                ('206 1048576 0.5', 0, 2097152.0),
                ('200 1048576 0.5', 0, None),
                ('206 100 0.5', 0, None),
                ('206 1048576 nan', 0, None),
                ('bad response', 0, None),
                ('206 1048576 0.5', 1, None)):
            result = subprocess.CompletedProcess([], returncode, stdout=output, stderr='')
            with self.subTest(output=output, returncode=returncode), \
                    patch.object(linux_ci.shutil, 'which', return_value='/usr/bin/curl'), \
                    patch.object(linux_ci.subprocess, 'run', return_value=result):
                self.assertEqual(linux_ci.probe_image_mirror('https://example.invalid/image.iso'), expected)

    def test_bounded_iso_checks_bytes_and_removes_partial_downloads(self):
        data = b'known image bytes'
        record = {'url': 'https://example.invalid/image.iso', 'sha256': hashlib.sha256(data).hexdigest()}
        for scenario in ('valid', 'changed', 'slow'):
            with self.subTest(scenario=scenario), tempfile.TemporaryDirectory() as temporary, \
                    patch.object(linux_ci.shutil, 'which', return_value='/usr/bin/curl'):
                path = Path(temporary)/'image.iso'

                def curl(arguments, **_kwargs):
                    self.assertIn('--speed-limit', arguments)
                    self.assertIn('--speed-time', arguments)
                    Path(arguments[arguments.index('--output') + 1]).write_bytes(
                        data if scenario != 'changed' else b'changed')
                    return subprocess.CompletedProcess(arguments, 28 if scenario == 'slow' else 0)

                with patch.object(linux_ci.subprocess, 'run', side_effect=curl):
                    if scenario == 'valid':
                        self.assertEqual(linux_ci.download_bounded_iso(record, path), path)
                        self.assertEqual(path.read_bytes(), data)
                    else:
                        exception = urllib.error.URLError if scenario == 'slow' else ValueError
                        with self.assertRaises(exception):
                            linux_ci.download_bounded_iso(record, path)
                        self.assertFalse(path.exists())
                    self.assertFalse(path.with_name(path.name + '.partial').exists())

    def test_iso_network_failure_falls_back_but_checksum_failure_stops(self):
        image = {'url': 'https://first.invalid/image.iso', 'sha256': 'a'*64}
        mirror = 'https://second.invalid/image.iso'
        path = Path('/tmp/cor-absent-fixture-image.iso')
        for error, fallback in ((urllib.error.URLError('slow'), True),
                                (ValueError('SHA256 mismatch'), False)):
            with self.subTest(error=error), \
                    patch.object(linux_ci, 'order_image_mirrors', return_value=(image['url'], mirror)), \
                    patch.object(linux_ci, 'download_bounded_iso', side_effect=error), \
                    patch.object(linux_ci, 'download', return_value=path) as last:
                if fallback:
                    self.assertEqual(linux_ci.download_vm_image(image, (mirror,), path), (path, mirror))
                    last.assert_called_once_with(dict(image, url=mirror), path)
                else:
                    with self.assertRaisesRegex(ValueError, 'SHA256 mismatch'):
                        linux_ci.download_vm_image(image, (mirror,), path)
                    last.assert_not_called()

    def test_linux_gui_supports_gnome_336_and_newer_compositors(self):
        import linux_gui

        old = linux_gui.gnome_command('--wayland --nested', 3)
        self.assertIn('--nested', old)
        self.assertNotIn('--wayland-display=cor-wayland', old)
        self.assertNotIn('--unsafe-mode', old)
        modern = linux_gui.gnome_command('--wayland --wayland-display --headless', 46)
        self.assertIn('--wayland-display=cor-wayland', modern)
        self.assertIn('--virtual-monitor=1280x900', modern)
        self.assertIn('--unsafe-mode', modern)

    def test_dbus_probe_errors_remain_in_the_report_and_still_raise(self):
        import linux_gui
        failure = subprocess.CalledProcessError(1, ['gdbus'], stderr='service is starting')
        with tempfile.TemporaryDirectory() as temporary, \
                patch.dict(os.environ, {'COR_GUI_REPORT': temporary}), \
                patch.object(linux_gui, 'output', side_effect=failure):
            with self.assertRaises(subprocess.CalledProcessError):
                linux_gui.dbus('org.gnome.Shell', '/org/gnome/Shell', 'org.gnome.Shell.Eval', 'true')
            self.assertIn('service is starting', (Path(temporary)/'dbus-probes.log').read_text())

    def test_guest_python_loads_the_real_package_entry_from_the_checkout_root(self):
        calls = []
        linux_ci.guest_python(
            lambda command, **kwargs: calls.append((command, kwargs)), '',
            "import runpy; "
            "module=runpy.run_path('scripts/test-release-package.py'); "
            "assert callable(module['prepare_compatibility_environment']); "
            "assert 'git' in module['compatibility_dependencies']()",
            timeout=2100)
        command, options = calls.pop()
        self.assertEqual(options, {'timeout': 2100})
        arguments = shlex.split(command)
        self.assertEqual(arguments[0], '/opt/cor-test-python/bin/python3')
        result = subprocess.run(
            [sys.executable, '-I', *arguments[1:]], cwd=build.ROOT,
            capture_output=True, text=True, timeout=15)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_debian_upgrade_downloads_the_previous_deb_for_the_candidate_architecture(self):
        cases = (
            ('amd64', 'fac1162628914400446299d3bb22621cbc10a2c3b3aded03eec310458737c223'),
            ('arm64', '0bda8e2cf88cdedf2b047688b91d87616f6283e77a421a4398dddfde62e04b7d'),
        )
        for arch, digest in cases:
            with self.subTest(arch=arch), tempfile.TemporaryDirectory() as temporary, \
                    patch.object(release_package, 'ROOT', Path(temporary)), \
                    patch.object(release_package.os, 'geteuid', return_value=1000), \
                    patch.dict(os.environ, {'GITHUB_ACTIONS': 'true', 'COR_LINUX_GUEST': 'true'}), \
                    patch.object(release_package.platform, 'freedesktop_os_release', return_value={'ID': 'debian'}), \
                    patch.object(release_package.subprocess, 'check_output', return_value=arch+'\n') as field, \
                    patch.object(release_package, 'download', side_effect=RuntimeError('download fixture')) as download:
                package = Path(temporary)/'candidate.deb'
                with self.assertRaisesRegex(RuntimeError, 'download fixture'):
                    release_package.deb_upgrade_and_uninstall(package)
                field.assert_called_once_with(['dpkg-deb', '--field', package, 'Architecture'], text=True)
                url, destination = download.call_args.args
                name = f'Clash-of-Rust-0.7.2-linux-{arch}.deb'
                self.assertTrue(url.endswith('/releases/download/v0.7.2/'+name))
                self.assertEqual(destination.name, name)
                self.assertEqual(download.call_args.kwargs['digest'], digest)

    def test_staged_upgrade_deb_requires_a_local_guest_and_the_expected_bytes(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            source = directory/'transferred.deb'
            source.write_bytes(b'published fixture')
            digest = hashlib.sha256(source.read_bytes()).hexdigest()
            with patch.object(release_package, 'is_local_guest', return_value=False):
                with self.assertRaisesRegex(RuntimeError, 'disposable local VM'):
                    release_package.stage_previous_deb(directory, 'arm64', source)
            with patch.object(release_package, 'is_local_guest', return_value=True):
                with self.assertRaisesRegex(ValueError, 'differs from the published DEB'):
                    release_package.stage_previous_deb(directory, 'arm64', source)
                with patch.dict(release_package.PREVIOUS_DEB_SHA256, {'arm64': digest}):
                    package, verified = release_package.stage_previous_deb(directory, 'arm64', source)
                    self.assertEqual(package.read_bytes(), source.read_bytes())
                    self.assertEqual(verified, digest)

    def test_ubuntu_package_lifecycle_requires_an_ordinary_disposable_guest(self):
        for actions, guest, uid, allowed in (
                ('true', 'true', 1000, True), ('true', 'false', 1000, False),
                ('false', 'true', 1000, False), ('true', 'true', 0, False)):
            with self.subTest(actions=actions, guest=guest, uid=uid), \
                    patch.dict(os.environ, {'GITHUB_ACTIONS': actions, 'COR_LINUX_GUEST': guest}), \
                    patch('linux_guest_environment.is_local_guest', return_value=False), \
                    patch.object(release_package.os, 'geteuid', return_value=uid), \
                    patch.object(release_package.platform, 'freedesktop_os_release',
                                 return_value={'ID': 'ubuntu'}), \
                    patch.object(release_package.subprocess, 'check_output',
                                 side_effect=RuntimeError('read package architecture')) as query:
                message = 'read package architecture' if allowed else 'requires an ordinary user'
                with self.assertRaisesRegex(RuntimeError, message):
                    release_package.deb_upgrade_and_uninstall(Path('/unused/candidate.deb'))
                self.assertEqual(query.called, allowed)

    def test_guest_debs_use_official_sources_and_verify_bytes_before_transferring(self):
        payload = b'verified-signed-deb'
        record = {'url': 'http://ports.ubuntu.com/ubuntu-ports/pool/main/a/a.deb',
                  'sha256': hashlib.sha256(payload).hexdigest(), 'size': len(payload)}
        for scenario in ('valid', 'changed-bytes', 'bad-source', 'bad-name', 'unavailable'):
            value = dict(record, url='https://untrusted.invalid/a.deb') if scenario == 'bad-source' else record
            name = '../a.deb' if scenario == 'bad-name' else 'a.deb'
            received = []

            def download(url, destination, digest):
                self.assertTrue(url.startswith('https://ports.ubuntu.com/'))
                self.assertEqual(digest, record['sha256'])
                if scenario == 'unavailable':
                    raise OSError('Official Ubuntu download failed')
                destination.write_bytes(payload if scenario != 'changed-bytes' else b'changed')

            def remote(command, **kwargs):
                if stream := kwargs.get('stdin'):
                    with tarfile.open(fileobj=io.BytesIO(stream.read())) as archive:
                        received.append(archive.extractfile('a.deb').read())

            with self.subTest(scenario=scenario), tempfile.TemporaryDirectory() as temporary, \
                    patch.object(linux_ci.subprocess, 'check_output',
                                 return_value=json.dumps({name: value}).encode()), \
                    patch.object(linux_ci, 'download_original', side_effect=download):
                if scenario == 'valid':
                    linux_ci.guest_deb_downloads(['ssh'], remote, 'environment ', Path(temporary)/'debs')
                    self.assertEqual(received, [payload])
                else:
                    expected = OSError if scenario == 'unavailable' else ValueError
                    with self.assertRaises(expected):
                        linux_ci.guest_deb_downloads(['ssh'], remote, 'environment ', Path(temporary)/'debs')
                    self.assertFalse(received)

    def test_vm_prefetches_package_dependencies_without_preinstalling_them(self):
        package_font = 'fonts-wqy-microhei'
        self.assertIn(package_font, release_package.compatibility_download_dependencies())
        self.assertNotIn(package_font, release_package.compatibility_dependencies())

    def test_basic_hosted_network_checks_do_not_install_an_unused_desktop_session(self):
        for extended, guest, family, version in (
                ('false', '', 'ubuntu', '22.04'),
                ('true', '', 'ubuntu', '22.04'),
                ('false', 'true', 'ubuntu', '20.04'),
                ('false', '', 'ubuntu', '26.04'),
                ('false', 'true', 'debian', '13'),
                ('true', 'true', 'debian', '12'),
                ('true', 'true', 'debian', '13')):
            with self.subTest(extended=extended, guest=guest, family=family, version=version), \
                    patch.dict(os.environ, {'COR_CI_EXTENDED_TESTS': extended, 'COR_LINUX_GUEST': guest}), \
                    patch.object(release_package.platform, 'freedesktop_os_release',
                                 return_value={'ID': family, 'VERSION_ID': version}):
                packages = release_package.compatibility_dependencies()
                self.assertTrue({'git', 'dbus-x11', 'iproute2', 'util-linux', 'libcap2-bin'}
                                .issubset(packages))
                if extended == 'true' or version == '20.04':
                    expected = list(ubuntu_vm_environment.TEST_PACKAGES)
                    if family == 'debian':
                        expected[expected.index('policykit-1-gnome')] = 'mate-polkit'
                    self.assertEqual(packages, expected)
                else:
                    self.assertTrue({'gnome-shell', 'openbox', 'xwayland', 'policykit-1-gnome'}
                                    .isdisjoint(packages))
                    self.assertIn('gsettings-desktop-schemas',
                                  release_package.compatibility_download_dependencies())

    def test_linux_gui_retries_a_mixed_port_in_use_on_udp(self):
        import errno
        import linux_gui

        first_tcp, first_udp, next_tcp, next_udp = [MagicMock() for _ in range(4)]
        for reserved in (first_tcp, first_udp, next_tcp, next_udp):
            reserved.__enter__.return_value = reserved
        first_tcp.getsockname.return_value = ('127.0.0.1', 49152)
        first_udp.bind.side_effect = OSError(errno.EADDRINUSE, 'already in use')
        next_tcp.getsockname.return_value = ('127.0.0.1', 49153)
        with patch.object(linux_gui.socket, 'socket', side_effect=[first_tcp, first_udp, next_tcp, next_udp]):
            self.assertEqual(linux_gui.available_mixed_port(), 49153)
        first_udp.bind.assert_called_once_with(('127.0.0.1', 49152))
        next_udp.bind.assert_called_once_with(('127.0.0.1', 49153))
        for reserved in (first_tcp, first_udp, next_tcp, next_udp):
            reserved.__exit__.assert_called_once()

    @unittest.skipUnless(hasattr(socket, 'AF_UNIX'), 'Unix sockets are unavailable')
    def test_linux_gui_finds_only_wayland_sockets(self):
        import linux_gui

        with tempfile.TemporaryDirectory() as temporary:
            runtime = Path(temporary)
            (runtime/'wayland-0.lock').write_text('')
            with socket.socket(socket.AF_UNIX) as default, socket.socket(socket.AF_UNIX) as named:
                default.bind(str(runtime/'wayland-0'))
                named.bind(str(runtime/'cor-wayland'))
                self.assertEqual(linux_gui.wayland_sockets(runtime), {'wayland-0', 'cor-wayland'})

    def test_linux_gui_waits_for_configured_window_size(self):
        import linux_gui

        small = [{'pid': 12, 'width': 0, 'height': 0}]
        usable = [{'pid': 12, 'width': 950, 'height': 700}]
        probe = MagicMock(side_effect=[[], small, usable])
        with patch.object(linux_gui.time, 'sleep'):
            self.assertEqual(linux_gui.wait_for_usable_window('wayland', probe), usable)
        self.assertEqual(probe.call_count, 3)

    def test_linux_gui_rejects_a_permanently_small_window_with_diagnostics(self):
        import linux_gui

        small = [{'pid': 12, 'width': 640, 'height': 300}]
        with (patch.object(linux_gui.time, 'sleep'),
              patch.object(linux_gui.time, 'monotonic', side_effect=[0, 0, 1])):
            with self.assertRaisesRegex(RuntimeError, r'wayland.*800x450.*640.*300'):
                linux_gui.wait_for_usable_window('wayland', lambda: small, timeout=1)

    def test_linux_gui_matches_native_wayland_windows_on_old_and_new_gnome(self):
        import linux_gui

        legacy = {'pid': -1, 'sequence': 1, 'wayland': True}
        legacy_zero = {'pid': 0, 'sequence': 5, 'wayland': True}
        modern = {'pid': 42, 'sequence': 2, 'wayland': True}
        foreign = {'pid': 99, 'sequence': 3, 'wayland': True}
        xwayland = {'pid': -1, 'sequence': 4, 'wayland': False}
        self.assertEqual(linux_gui.select_wayland_windows([legacy], [42]), [legacy])
        self.assertEqual(linux_gui.select_wayland_windows([legacy_zero], [42]), [legacy_zero])
        self.assertEqual(linux_gui.select_wayland_windows([modern, foreign], [42]), [modern])
        self.assertEqual(linux_gui.select_wayland_windows([foreign], [42]), [])
        self.assertEqual(linux_gui.select_wayland_windows([xwayland], [42]), [])
        self.assertEqual(linux_gui.select_wayland_windows([legacy], []), [])
        self.assertEqual(linux_gui.select_wayland_windows([legacy], [42, 43]), [])
        self.assertEqual(linux_gui.select_wayland_windows([legacy, xwayland], [42]), [])

    def test_linux_gui_retries_only_missing_authorization_agent(self):
        import linux_gui

        request = MagicMock()
        locate = MagicMock(return_value='42')
        request.poll.return_value = 1
        self.assertEqual(
            linux_gui.authorization_dialog(request, io.StringIO(
                'Error executing command as another user: No authentication agent found.\n'), locate),
            ('retry', None))
        with self.assertRaisesRegex(RuntimeError, 'denied'):
            linux_gui.authorization_dialog(request, io.StringIO('authorization denied'), locate)
        request.poll.return_value = None
        self.assertEqual(linux_gui.authorization_dialog(request, io.StringIO(), locate), ('dialog', '42'))
        locate.side_effect = RuntimeError('agent exited')
        with self.assertRaisesRegex(RuntimeError, 'agent exited'):
            linux_gui.authorization_dialog(request, io.StringIO(), locate)

    def test_linux_gui_waits_for_each_mate_password_prompt(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            password = directory/'password'
            password.write_text('fixture')
            agent = MagicMock()
            agent.__enter__.return_value.poll.return_value = None
            with patch.dict(os.environ, {'COR_GUI_REPORT': str(directory),
                                        'COR_GUI_AUTH_PASSWORD_FILE': str(password)}), \
                    patch.object(platform, 'freedesktop_os_release', return_value={'ID': 'debian'}), \
                    patch.object(linux_gui, 'process', return_value=agent) as launches, \
                    patch.object(linux_gui, 'gtk_authorization_window', return_value='42'), \
                    patch.object(linux_gui, 'verify_authorization') as verify:
                def authorize(log, secret, locate, *, restart_agent):
                    self.assertEqual(launches.call_count, 1)
                    self.assertIsNone(locate())
                    agent_log = launches.call_args.args[1]
                    agent_log.write(b"PolkitAgentSession: initiating authentication, cookie test-only\n")
                    agent_log.flush()
                    self.assertIsNone(locate())
                    agent_log.write(b"PolkitAgentSession: read `PAM_PROMPT_ECHO_OFF Password:' from helper\n")
                    agent_log.flush()
                    self.assertEqual(locate(), '42')
                    restart_agent()
                    self.assertEqual(agent.__exit__.call_count, 1)
                    self.assertEqual(launches.call_count, 2)
                    self.assertEqual(launches.call_args_list[0], launches.call_args_list[1])
                    self.assertEqual(launches.call_args.kwargs['env']['POLKIT_DEBUG'], '1')
                    self.assertIsNone(locate())
                    return {'accept_granted_helper': True}

                verify.side_effect = authorize
                self.assertEqual(linux_gui.authentication(), {'accept_granted_helper': True})
            self.assertEqual(agent.__exit__.call_count, 2)
            self.assertNotIn('test-only', (directory/'authentication.log').read_text())

    def test_fedora_gui_uses_the_distribution_xfce_polkit_agent(self):
        import linux_native_guest

        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            password = directory/'password'
            agent = MagicMock()
            agent.__enter__.return_value.poll.return_value = None
            with patch.dict(os.environ, {'COR_GUI_REPORT': str(directory),
                                        'COR_GUI_AUTH_PASSWORD_FILE': str(password),
                                        'COR_CI_EXTENDED_TESTS': 'true'}), \
                    patch.object(platform, 'freedesktop_os_release', return_value={'ID': 'fedora'}), \
                    patch.object(linux_native_guest, 'distribution', return_value='fedora'), \
                    patch.object(linux_native_guest, 'install_dependencies') as install, \
                    patch.object(linux_native_guest, 'privileged') as privileged, \
                    patch.object(linux_native_guest, 'install_appindicator'), \
                    patch.object(Path, 'is_file', return_value=False), \
                    patch.object(linux_gui, 'process', return_value=agent) as launches, \
                    patch.object(linux_gui, 'verify_authorization') as verify, \
                    patch.object(linux_gui, 'gtk_authorization_window', return_value='42'):
                def authorize(log, secret, locate, *, restart_agent):
                    self.assertEqual(secret, password)
                    self.assertIsNone(locate())
                    agent_log = launches.call_args.args[1]
                    agent_log.write(b'Request: Password:\nVisibility: 0\n')
                    agent_log.flush()
                    self.assertEqual(locate(), '42')
                    restart_agent()
                    self.assertEqual(launches.call_count, 2)
                    self.assertIsNone(locate())
                    self.assertEqual(launches.call_args.kwargs['env']['G_MESSAGES_DEBUG'], 'all')
                    return {'accept_granted_helper': True}

                verify.side_effect = authorize
                linux_native_guest.prepare()
                self.assertEqual(linux_gui.authentication(), {'accept_granted_helper': True})
            self.assertIn('xfce-polkit', install.call_args.args[0])
            privileged.assert_called_once_with('upgrade', 'liblastlog2', 'pam', 'selinux-policy-targeted')
            self.assertNotIn('mate-polkit', install.call_args.args[0])
            self.assertEqual(launches.call_args.args[0], ['/usr/libexec/xfce-polkit'])
            public_log = (directory/'authentication.log').read_text()
            self.assertIn('/usr/libexec/xfce-polkit', public_log)
            self.assertNotIn('Request: Password:', public_log)

    def test_fedora_arm64_desktop_dependency_install_has_a_separate_deadline(self):
        import linux_native_guest

        for distro, machine, flags, timeout in (
                ('fedora', 'aarch64', (), 1200),
                ('fedora', 'x86_64', (), 900),
                ('opensuse-leap', 'aarch64', ('--no-recommends',), 900)):
            with self.subTest(distro=distro, machine=machine), \
                    patch.object(linux_native_guest, 'distribution', return_value=distro), \
                    patch.object(platform, 'machine', return_value=machine), \
                    patch.object(linux_native_guest, 'privileged') as install:
                linux_native_guest.install_dependencies(('gdm', 'gnome-shell'))
                install.assert_called_once_with('install', *flags, 'gdm', 'gnome-shell', timeout=timeout)

    def test_linux_gui_requires_a_registered_tray_host_before_launch(self):
        with patch.object(linux_gui, 'dbus', side_effect=[
                subprocess.CalledProcessError(1, ['gdbus']), '(<false>,)', '(<true>,)']) as query:
            self.assertFalse(linux_gui.notifier_host_ready())
            self.assertFalse(linux_gui.notifier_host_ready())
            self.assertTrue(linux_gui.notifier_host_ready())
        self.assertEqual(query.call_args.args[-1], 'IsStatusNotifierHostRegistered')

    def test_linux_gui_waits_for_openbox_and_gnome_before_their_checks(self):
        with tempfile.TemporaryDirectory() as temporary:
            report = Path(temporary)
            environment = dict.fromkeys(('HOME', 'XDG_CONFIG_HOME', 'XDG_DATA_HOME',
                                         'XDG_CACHE_HOME'), '/tmp/test home')
            environment.update(COR_GUI_REPORT=temporary, XDG_CURRENT_DESKTOP='GNOME',
                               DBUS_SESSION_BUS_ADDRESS='unix:path=/tmp/test-bus', XDG_RUNTIME_DIR=temporary)
            display, manager, shell = (MagicMock(poll=MagicMock(return_value=None)) for _ in range(3))
            with patch.dict(os.environ, environment), \
                    patch.object(linux_gui.os, 'geteuid', return_value=1001), \
                    patch.object(linux_gui, 'require_logind_session'), \
                    patch.object(linux_gui, 'process', side_effect=[nullcontext(display),
                                 nullcontext(manager), nullcontext(shell)]) as launch, \
                    patch.object(linux_gui, 'dbus') as dbus, \
                    patch.object(linux_gui.subprocess, 'run', side_effect=[
                                 SimpleNamespace(returncode=0), SimpleNamespace(returncode=1),
                                 SimpleNamespace(returncode=0)]) as probe, \
                    patch.object(linux_gui.time, 'sleep'), \
                    patch.object(linux_gui, 'authentication') as authorize, \
                    patch.object(linux_gui, 'appindicator_extension', return_value='fixture'), \
                    patch.object(linux_gui, 'run'), \
                    patch.object(linux_gui, 'output', side_effect=[
                                 "['fixture']", 'GNOME Shell 48.7', '--headless --wayland-display']), \
                    patch.object(linux_gui, 'evaluate', side_effect=[False, True]) as evaluate, \
                    patch.object(linux_gui, 'wayland_sockets',
                                 side_effect=[set(), set(), {'cor-wayland'}, {'cor-wayland'}]) as sockets, \
                    patch.object(linux_gui, 'notifier_host_ready', side_effect=[False, True]) as notifier, \
                    patch.object(linux_gui, 'gui') as gui:
                def verify_authorization():
                    self.assertEqual([entry.args[0] for entry in probe.call_args_list],
                                     [['xdpyinfo'], ['wmctrl', '-m'], ['wmctrl', '-m']])
                    return {'graphical_agent': True}

                def verify_gui(backend, destination, **kwargs):
                    self.assertEqual(evaluate.call_count, 2)
                    self.assertEqual(sockets.call_count, 4)
                    self.assertEqual(notifier.call_count, 2)
                    self.assertEqual(os.environ['WAYLAND_DISPLAY'], 'cor-wayland')
                    return {'tray': True}

                authorize.side_effect = verify_authorization
                gui.side_effect = verify_gui
                linux_gui.session()
            self.assertIn('-noreset', launch.call_args_list[0].args[0])
            self.assertEqual(dbus.call_args.args[:3],
                             ('org.freedesktop.DBus', '/org/freedesktop/DBus',
                              'org.freedesktop.DBus.UpdateActivationEnvironment'))
            self.assertEqual(ast.literal_eval(dbus.call_args.args[3])['DISPLAY'], ':91')
            self.assertEqual(json.loads((report/'gui.json').read_text())['checks'],
                             {'login_session': True, 'authorization': {'graphical_agent': True},
                              'gnome_startup_complete': True, 'tray_host_ready': True,
                              'x11': {'tray': True}, 'wayland': {'tray': True}})

    def test_linux_gui_waits_for_the_owner_to_adopt_its_registered_tray(self):
        with tempfile.TemporaryDirectory() as temporary:
            data = Path(temporary)
            startup = data/'desktop-startup.json'
            expected = ('test-service', '/StatusNotifierItem')
            with patch.object(linux_gui, 'owner_tray', return_value=expected) as notifier:
                self.assertIsNone(linux_gui.ready_tray(data, 42))
                for pid, state in ((17, 'created'), (42, 'initializing')):
                    startup.write_text(json.dumps({
                        'schema': 1, 'kind': 'desktop_startup', 'pid': pid, 'status': {'tray_state': state},
                    }))
                    self.assertIsNone(linux_gui.ready_tray(data, 42))
                notifier.assert_not_called()
                startup.write_text(json.dumps({
                    'schema': 1, 'kind': 'desktop_startup', 'pid': 42, 'status': {'tray_state': 'created'},
                }))
                self.assertEqual(linux_gui.ready_tray(data, 42), expected)
                notifier.assert_called_once_with(42)

    def test_linux_gui_finds_authorized_core_without_reading_exe_link(self):
        import linux_gui

        with tempfile.TemporaryDirectory() as temporary:
            proc = Path(temporary)
            for pid, name, uid, parent in (
                    (101, 'mihomo', 1001, 42),
                    (102, 'mihomo', 1001, 99),
                    (103, 'mihomo', 1002, 42),
                    (104, 'unrelated', 1001, 42)):
                directory = proc/str(pid)
                directory.mkdir()
                (directory/'status').write_text(
                    f'Name:\t{name}\nPPid:\t{parent}\nUid:\t{uid}\t{uid}\t{uid}\t{uid}\n')
            (proc/'105').mkdir()
            (proc/'105'/'status').write_text('Name:\tmihomo\n')

            # The two matching processes have no readable exe link or useful
            # directory ownership; both must be counted for duplicate checks.
            self.assertEqual(linux_gui.core_processes(proc, 1001), {101: 42, 102: 99})

    def test_linux_gui_session_is_staged_outside_a_private_workspace(self):
        import linux_gui

        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            directory.chmod(0o755)
            staged = linux_gui.stage_session(directory)
            self.assertEqual(staged.stat().st_mode & 0o777, 0o644)
            self.assertEqual(staged.parent.stat().st_mode & 0o777, 0o755)
            resolved_root = subprocess.check_output(
                [sys.executable, '-B', '-c', 'import build_support; print(build_support.ROOT)'],
                cwd=staged.parent, text=True).strip()
            self.assertEqual(Path(resolved_root), directory)

            report = directory/'report'
            report.mkdir()
            (report/'gui.json').write_text('{"status":"failed"}')
            (report/'desktop.log').write_text('diagnostic')
            (report/'local.yaml').write_text('private fixture')
            (report/'x11.log').symlink_to(report/'local.yaml')
            (report/'profile-x11').mkdir()
            (report/'profile-x11/desktop-startup.json').write_text('startup trace')
            (report/'profile-wayland').symlink_to(report/'profile-x11')
            with patch.object(linux_gui, 'REPORT', directory/'saved'):
                linux_gui.preserve_report(report)
            saved = directory/'saved/desktop'
            self.assertEqual((saved/'gui.json').read_text(), '{"status":"failed"}')
            self.assertEqual((saved/'desktop.log').read_text(), 'diagnostic')
            self.assertFalse((saved/'local.yaml').exists())
            self.assertFalse((saved/'x11.log').exists())
            self.assertEqual((saved/'x11-startup.json').read_text(), 'startup trace')
            self.assertFalse((saved/'wayland-startup.json').exists())

    def test_gui_polkit_rule_limits_legacy_updates_to_the_disposable_account(self):
        user = 'corgui' + '1' * 24
        rule, contents = linux_gui.gui_polkit_rule(
            user, {'format': 'deb'}, {'ID': 'ubuntu', 'VERSION_ID': '20.04'})
        self.assertEqual(rule, Path('/etc/polkit-1/localauthority/50-local.d')/f'10-{user}.pkla')
        self.assertEqual(contents, (
            f'[Compatibility fixture]\nIdentity=unix-user:{user}\n'
            'Action=org.freedesktop.policykit.exec\n'
            'ResultAny=auth_self\nResultInactive=auth_self\nResultActive=auth_self\n'))
        jammy_rule, jammy_contents = linux_gui.gui_polkit_rule(
            user, {'format': 'deb'}, {'ID': 'ubuntu', 'VERSION_ID': '22.04'})
        self.assertEqual((jammy_rule, jammy_contents), (rule, contents))
        for release in ({'ID': 'ubuntu', 'VERSION_ID': '24.04'}, {'ID': 'debian', 'VERSION_ID': '12'}):
            rule, contents = linux_gui.gui_polkit_rule(user, {'format': 'deb'}, release)
            self.assertEqual(rule, Path('/etc/polkit-1/rules.d')/f'10-{user}.rules')
            self.assertIn('action.lookup("program") === "/usr/bin/dpkg"', contents)
            self.assertIn(f'subject.user === "{user}"', contents)
        with self.assertRaises(ValueError):
            linux_gui.gui_polkit_rule('other', {'format': 'deb'}, {'ID': 'ubuntu', 'VERSION_ID': '20.04'})
        with self.assertRaises(ValueError):
            linux_gui.gui_polkit_rule(user, {'format': 'pkg'}, {'ID': 'ubuntu', 'VERSION_ID': '20.04'})

    def test_gui_account_creation_retries_timeouts_after_removing_partial_account(self):
        import linux_gui

        user, home = 'cor-gui-fixture', Path('/tmp/fixture/home')
        timeout = subprocess.CalledProcessError(124, ['useradd'])
        with patch.dict(os.environ, {'RUNNER_ENVIRONMENT': 'github-hosted'}), \
                patch.object(linux_gui, 'fixture_sudo', side_effect=[timeout, None]) as sudo, \
                patch.object(linux_gui, 'gui_account', return_value=SimpleNamespace(pw_uid=2345)), \
                patch.object(linux_gui, 'delete_gui_user') as delete, \
                patch.object(linux_gui.time, 'sleep'):
            linux_gui.create_gui_user(user, home, ['--groups', 'sudo'])
        self.assertEqual(sudo.call_args_list, [
            call('useradd', '--create-home', '--no-log-init', '--groups', 'sudo',
                 '--home-dir', home, '--shell', '/bin/bash', user, timeout=90),
        ] * 2)
        delete.assert_called_once_with(user, home, 2345)

    def test_native_gui_failure_removes_the_polkit_fixture_and_preserves_the_report(self):
        import linux_gui
        import linux_native_guest

        with tempfile.TemporaryDirectory() as temporary:
            saved = Path(temporary)
            failure = subprocess.CalledProcessError(1, ['systemd-run'])
            user = 'corgui'+'1'*24
            rule = Path('/etc/polkit-1/rules.d')/f'10-{user}.rules'

            def execute(command, **kwargs):
                if command[:3] == ['sudo', 'install', '-d']:
                    Path(command[-1]).mkdir()
                elif command[:2] == ['sudo', 'systemd-run']:
                    self.assertNotIn('--pipe', command)
                    self.assertIn('--wait', command)
                    self.assertIn('--property=PAMName=login', command)
                    self.assertIn('--property=StandardOutput=journal', command)
                    (kwargs['cwd']/'report/gui.json').write_text('{"status":"failed"}')
                    raise failure
                elif command[:2] == ['sudo', 'journalctl']:
                    if '-g' in command:
                        self.assertIn('avc:.*(polkit|chkpwd|shadow|faillock)', command)
                        kwargs['stdout'].write('audit diagnostics\n')
                    else:
                        self.assertIn('cor-desktop-'+'1'*24+'.service', command)
                        kwargs['stdout'].write('session start diagnostics\n')
                elif command[:2] == ['rpm', '-q']:
                    self.assertIn('liblastlog2', command)
                    kwargs['stdout'].write('package version diagnostics\n')
                return subprocess.CompletedProcess(command, 0)

            with patch.object(linux_ci, 'require_actions'), \
                    patch.object(linux_native_guest, 'distribution', return_value='fedora'), \
                    patch.object(platform, 'freedesktop_os_release', return_value={'ID': 'fedora'}), \
                    patch.object(linux_gui, 'REPORT', saved), \
                    patch.object(linux_gui.secrets, 'token_hex', return_value='1'*24), \
                    patch.object(linux_gui, 'gui_account', return_value=SimpleNamespace(pw_uid=1234)), \
                    patch.object(linux_gui, 'stop_fixture_unit'), \
                    patch.object(subprocess, 'run', side_effect=execute) as commands:
                with self.assertRaises(subprocess.CalledProcessError) as captured:
                    linux_gui.installed_tests()

            self.assertIs(captured.exception, failure)
            prefix = ['sudo', '-n', '/usr/bin/timeout', '--kill-after=5s']
            commands.assert_any_call([*prefix, '15s', 'rm', '-f', str(rule)], check=True,
                                     cwd=linux_gui.ROOT, timeout=30, start_new_session=True,
                                     stdin=subprocess.DEVNULL)
            commands.assert_any_call([*prefix, '30s', 'userdel', '--remove', user], check=True,
                                     cwd=linux_gui.ROOT, timeout=45, start_new_session=True,
                                     stdin=subprocess.DEVNULL, capture_output=True)
            self.assertEqual(json.loads((saved/'desktop/gui.json').read_text()), {'status': 'failed'})
            self.assertEqual((saved/'desktop-session-journal.log').read_text(),
                             'session start diagnostics\npackage version diagnostics\naudit diagnostics\n')

    def test_linux_gui_session_keeps_pam_identity_but_not_runner_credentials(self):
        import linux_gui

        environment = {'XDG_SESSION_ID': 'c12', 'XDG_RUNTIME_DIR': '/run/user/1234',
                       'HOME': '/home/runner', 'XDG_CONFIG_HOME': '/home/runner/.config',
                       'COR_GUI_REPORT': '/tmp/disposable/report',
                       'COR_GUI_AUTH_PASSWORD_FILE': '/tmp/disposable/password',
                       'COR_LINUX_VM_ACCELERATION': 'tcg',
                       'GITHUB_ACTIONS': 'true', 'GITHUB_TOKEN': 'secret',
                       'AWS_SECRET_ACCESS_KEY': 'secret'}
        with patch.dict(os.environ, environment, clear=True), patch.object(os, 'execve') as launch:
            linux_gui.launch_session()
        executable, command, retained = launch.call_args.args
        self.assertEqual(executable, '/usr/bin/dbus-run-session')
        self.assertIn('--session', command)
        self.assertEqual(retained['XDG_SESSION_ID'], 'c12')
        self.assertEqual(retained['XDG_RUNTIME_DIR'], '/run/user/1234')
        self.assertEqual(retained['HOME'], str(Path('/tmp/disposable/home')))
        self.assertEqual(retained['XDG_CONFIG_HOME'], str(Path('/tmp/disposable/home/.config')))
        self.assertEqual(retained['COR_GUI_AUTH_PASSWORD_FILE'], '/tmp/disposable/password')
        self.assertEqual(retained['COR_LINUX_VM_ACCELERATION'], 'tcg')
        self.assertNotIn('GITHUB_TOKEN', retained)
        self.assertNotIn('AWS_SECRET_ACCESS_KEY', retained)

    def test_memory_mapping_categories_do_not_keep_addresses_or_paths(self):
        text = """1000-2000 rw-p 0 00:00 0
Rss: 8 kB
Pss: 6 kB
Private_Clean: 1 kB
Private_Dirty: 3 kB
2000-3000 rw-p 0 00:00 0 [heap]
Rss: 4 kB
Pss: 4 kB
Private_Dirty: 4 kB
3000-4000 r-xp 0 08:01 1 /private/path/program
Rss: 12 kB
Pss: 9 kB
Private_Clean: 2 kB
"""
        maps = memory_benchmark.memory_maps(text)
        self.assertEqual(maps['anonymous'], {'rss_bytes':8192, 'pss_bytes':6144, 'private_bytes':4096})
        self.assertEqual(maps['heap']['private_bytes'], 4096)
        self.assertEqual(maps['file-backed']['rss_bytes'], 12288)
        self.assertNotIn('/private/path', json.dumps(maps))
        classified = memory_benchmark.memory_maps(text, '/private/path/program')
        self.assertEqual(classified['executable']['rss_bytes'],12288)
        self.assertNotIn('/private/path',json.dumps(classified))

    def test_mapping_peaks_preserve_missing_samples_and_use_simultaneous_private_totals(self):
        snapshots = [
            {'roles': {'gui': {'heap': {'private_bytes': 100},
                               'anonymous': {'private_bytes': 10}}}, 'unavailable_processes': 0},
            {'roles': {}, 'unavailable_processes': 2},
            {'roles': {'gui': {'heap': {'private_bytes': 20},
                               'anonymous': {'private_bytes': 70}}}, 'unavailable_processes': 0},
        ]
        self.assertEqual(memory_benchmark.mapping_peaks(snapshots)['gui']['heap']['private_bytes'], 100)
        self.assertEqual(memory_benchmark.mapping_peaks(snapshots)['gui']['anonymous']['private_bytes'], 70)
        self.assertEqual(memory_benchmark.mapping_private_peaks(snapshots), {'gui': 110})
        self.assertEqual(memory_benchmark.mapping_private_peaks([snapshots[1]]), {})

    def test_mapping_snapshot_matches_epoch_identity_and_rejects_reused_processes(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root/'stat').write_text('btime 1700000000\n')
            process = root/'42'
            process.mkdir()
            fields = ['S'] + ['0']*18 + ['12345']
            stat = '42 (name with ) parentheses) '+' '.join(fields)
            (process/'stat').write_text(stat)
            (process/'smaps').write_text('1000-2000 rw-p 0 00:00 0\nRss: 8 kB\nPrivate_Dirty: 4 kB\n')
            (process/'exe').symlink_to('/private/example/program')
            observed = {'pid': 42, 'role': 'gui', 'start_time': 1700000123}
            with patch.object(memory_benchmark.os, 'sysconf', return_value=100):
                result = memory_benchmark.mapping_snapshot([observed], root)
                self.assertEqual(result['roles']['gui']['anonymous']['private_bytes'], 4096)
                self.assertEqual(result['unavailable_processes'], 0)
                self.assertEqual(result['unavailable_reasons'], {})
                self.assertNotIn('/private', json.dumps(result))
                mismatch = dict(observed, start_time=12345)
                result = memory_benchmark.mapping_snapshot([mismatch], root)
                self.assertEqual(result['roles'], {})
                self.assertEqual(result['unavailable_reasons'], {'process_identity_changed': 1})
                original_read = Path.read_text
                def replaced(path, *args, **kwargs):
                    content = original_read(path, *args, **kwargs)
                    if path == process/'smaps':
                        (process/'stat').write_text(stat.replace('12345', '12346'))
                    return content
                with patch.object(Path, 'read_text', replaced):
                    result = memory_benchmark.mapping_snapshot([observed], root)
                self.assertEqual(result['roles'], {})
                self.assertEqual(result['unavailable_reasons'], {'process_identity_changed': 1})

    def test_mapping_snapshot_records_missing_denied_and_invalid_observations(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            observed = {'pid': 42, 'role': 'gui', 'start_time': 1700000123}
            result = memory_benchmark.mapping_snapshot([observed], root)
            self.assertEqual(result['unavailable_reasons'], {'clock_unavailable': 1})
            (root/'stat').write_text('btime 1700000000\n')
            with patch.object(memory_benchmark.os, 'sysconf', return_value=100):
                result = memory_benchmark.mapping_snapshot([observed], root)
                self.assertEqual(result['unavailable_reasons'], {'process_gone': 1})
                process = root/'42'
                process.mkdir()
                (process/'stat').write_text('invalid')
                result = memory_benchmark.mapping_snapshot([observed], root)
                self.assertEqual(result['unavailable_reasons'], {'invalid_proc_data': 1})
                original_read = Path.read_text
                def denied(path, *args, **kwargs):
                    if path == process/'stat':
                        raise PermissionError('/private/proc/path')
                    return original_read(path, *args, **kwargs)
                with patch.object(Path, 'read_text', denied):
                    result = memory_benchmark.mapping_snapshot([observed], root)
                self.assertEqual(result['roles'], {})
                self.assertEqual(result['unavailable_processes'], 1)
                self.assertEqual(result['unavailable_reasons'], {'permission_denied': 1})
                self.assertNotIn('/private', json.dumps(result))

    def test_renderer_bundle_is_an_agent_before_launch_and_signed_inside_out(self):
        import macos_package as mac
        import plistlib
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            payload = root/'payload'
            (payload/'resources').mkdir(parents=True)
            (payload/'resources/core.json').write_text('{}')
            for name in ('clash-of-rust','clash-desktop-ui','clash-tun-launcher','cor','LICENSE','resources/mihomo'):
                (payload/name).write_bytes(name.encode())
            commands=[]
            def tool(command, **kwargs):
                commands.append([str(v) for v in command])
                if command[0] == '/usr/bin/iconutil':
                    Path(command[-1]).write_bytes(b'icon')
            with patch.object(mac,'validate_binary_arch'),patch.object(mac,'run',side_effect=tool),patch.dict(os.environ,{'MACOS_SIGNING_IDENTITY':'-'}):
                app = mac.build_app(payload,root/mac.APP_NAME,'0.6.3-dev.1','arm64')
            helper=app/mac.UI_APP
            info=plistlib.loads((helper/'Contents/Info.plist').read_bytes())
            owner=plistlib.loads((app/'Contents/Info.plist').read_bytes())
            self.assertIs(info['LSUIElement'],True)
            self.assertNotIn('LSUIElement',owner)
            self.assertNotEqual(info['CFBundleIdentifier'],owner['CFBundleIdentifier'])
            self.assertEqual((helper/'Contents/MacOS'/info['CFBundleExecutable']).read_bytes(),b'clash-desktop-ui')
            self.assertFalse((app/'Contents/MacOS/clash-desktop-ui').exists())
            signed=[command[-1] for command in commands if command[:2]==['/usr/bin/codesign','--force']]
            self.assertLess(signed.index(str(helper/'Contents/MacOS/clash-desktop-ui')),signed.index(str(helper)))
            self.assertLess(signed.index(str(helper)),signed.index(str(app)))

    def test_memory_profiles_waits_for_selected_tab_and_loaded_fixture(self):
        ready = memory_benchmark.PROFILE_READY
        row = '› [当前] Memory workload · 本地'
        self.assertRegex('[3 订阅]  4 连接\na 新增订阅 · e 编辑订阅\n/ 搜索：\n' + row, ready)
        self.assertRegex('[7 订阅]  8 快捷规则\n订阅 · Enter 选择并确认切换\n' + row, ready)
        self.assertNotRegex('[1 首页]  3 订阅\n' + row, ready)
        self.assertNotRegex('[3 订阅]\na 新增订阅\n后台未连接；未读取订阅', ready)
        self.assertNotRegex('[3 订阅]\n[当前] Other\nMemory workload', ready)

    def test_memory_scene_rejects_an_early_exit_missing_core_or_gui_in_headless_sample(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary)/'headless.jsonl'

            def sample(roles, elapsed=9750):
                path.write_text(json.dumps({'elapsed_ms': elapsed,
                    'processes': [{'role': role} for role in roles]})+'\n')

            for roles in [('daemon',), ('gui', 'core'), ('daemon', 'gui', 'core')]:
                sample(roles)
                with self.assertRaisesRegex(ValueError, 'identity'):
                    memory_benchmark.read_scene(path, seconds=10, role='daemon')
            sample(('daemon', 'core'), elapsed=100)
            with self.assertRaisesRegex(ValueError, 'exited'):
                memory_benchmark.read_scene(path, seconds=10, role='daemon')
            path.write_text('{"type":"metadata"}\n')
            with self.assertRaisesRegex(ValueError, 'No process'):
                memory_benchmark.read_scene(path, seconds=10, role='daemon')
            sample(('daemon', 'core'))
            self.assertEqual(len(memory_benchmark.read_scene(path, seconds=10, role='daemon')), 1)

    def test_memory_subscription_fixture_rejects_blank_or_single_band(self):
        width = 950
        pixels = bytearray(width * 700 * 3)
        start = (194 * width + 195) * 3
        pixels[start:start+3] = bytes((30, 30, 29))
        self.assertFalse(memory_benchmark.subscription_rows_visible(width, pixels))
        for vertical in (310, 410):
            start = (vertical * width + 330) * 3
            pixels[start:start+96] = bytes([180]) * 96
            self.assertEqual(memory_benchmark.subscription_rows_visible(width, pixels), vertical == 410)

    def test_memory_subscription_fixture_checks_visible_cards_after_resetting_scroll(self):
        width, height = 950, 700
        pixels = bytearray(width * height * 3)
        start = (194 * width + 195) * 3
        pixels[start:start+3] = bytes((30, 30, 29))
        start = (310 * width + 330) * 3
        pixels[start:start+96] = bytes([180]) * 96
        clicks = []
        commands = []

        def run(command, **kwargs):
            commands.append(command)
            if command[-1] == '4':
                start = (410 * width + 330) * 3
                pixels[start:start+96] = bytes([180]) * 96

        def wait(check, description):
            self.assertTrue(check(), description)

        with (patch.object(memory_benchmark, 'window_pixels', return_value=(width, height, pixels)),
              patch.object(memory_benchmark.subprocess, 'run', side_effect=run),
              patch.object(memory_benchmark, 'wait_until', side_effect=wait)):
            memory_benchmark.pagination_navigation('7', {}, lambda *point: clicks.append(point),
                                                   proxies=False, reset_scroll=True)
        self.assertEqual(clicks, [(70, 194)])
        self.assertEqual(commands[-1], ['xdotool', 'click', '--repeat', '480', '--delay', '1', '4'])

    def test_memory_shard_accepts_pinned_action_single_artifact_layout(self):
        shards = memory_benchmark.memory_shards
        capabilities = dict(slint=False, cli=False, overrides=False)
        prepared = dict(system='Linux', machine='x86_64', cpus=4, image='ubuntu22', image_version='one')
        measured = dict(prepared, image_version='two')
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            inputs = root/'inputs'
            payload = inputs/'payload'
            payload.mkdir(parents=True)
            binary = payload/'binary'
            binary.write_bytes(b'fixture')
            binary.chmod(0o755)
            with patch.object(shards, 'runner', return_value=prepared):
                digest = shards.freeze(inputs, {'gui_sample_seconds': 1}, capabilities)
            manifest = shards.manifest_for(inputs, digest)
            binary.chmod(0o644)
            with patch.object(shards, 'runner', return_value=measured):
                shards.check_payload(inputs, manifest)
            self.assertTrue(binary.stat().st_mode & 0o111)
            with patch.object(shards, 'runner', return_value=dict(measured, cpus=2)):
                with self.assertRaisesRegex(ValueError, 'CPU count'):
                    shards.check_payload(inputs, manifest)
            binary.write_bytes(b'changed')
            with self.assertRaisesRegex(ValueError, 'digest differs'):
                shards.check_payload(inputs, manifest)

            scenes = root/'single'
            scenes.mkdir()
            scene_names = manifest['shards']['plain-gui']
            build.write_json(scenes/'receipt.json', {'shard': 'plain-gui', 'scenes': scene_names,
                                                    'digest': digest, 'runner': measured})
            owner = {'pid': 33, 'role': 'gui', 'start_time': 1}
            kernel = {'pid': 34, 'role': 'core', 'start_time': 2}
            rows = [{'elapsed_ms': elapsed, 'processes': [owner, kernel]} for elapsed in (1, 750)]
            for name in scene_names:
                (scenes/(name+'.jsonl')).write_text('\n'.join(map(json.dumps, rows)))
                mapping = {'elapsed_ms': 750, 'roles': {'gui': {}, 'core': {}}, 'unavailable_processes': 0}
                (scenes/(name+'-mapping-samples.jsonl')).write_text(json.dumps(mapping))
                build.write_json(scenes/(name+'-mapping-peaks.json'), {'samples': 1, 'unavailable_samples': 0})
                build.write_json(scenes/(name+'-mappings.json'), [owner, kernel])
            output = root/'report'
            metadata = shards.combine(manifest, digest, scenes, output, memory_benchmark.read_scene)
            self.assertEqual(metadata['shards']['plain-gui']['runner']['image_version'], 'two')
            self.assertTrue((output/'home.jsonl').is_file())
            (scenes/'home.jsonl').unlink()
            with self.assertRaisesRegex(ValueError, 'Incomplete or duplicate'):
                shards.combine(manifest, digest, scenes, root/'incomplete', memory_benchmark.read_scene)

    def test_memory_closed_samples_preserve_owner_core_and_exclude_frontend(self):
        lifecycle = sys.modules['memory_lifecycle']
        daemon = {'pid': 43, 'role': 'daemon', 'start_time': 1}
        core = {'pid': 44, 'role': 'core', 'start_time': 2}
        tui = {'pid': 45, 'role': 'tui', 'start_time': 3}
        metrics = dict.fromkeys(lifecycle.METRICS, 1024)
        baseline = {'processes': [daemon, core], 'daemon': metrics, 'core': metrics,
                    'total': dict.fromkeys(lifecycle.METRICS, 2048)}
        rows = [dict(baseline, elapsed_ms=value) for value in (3, 10_100, 29_800, 60_150)]
        owner = lifecycle.owner_pair(rows, 'daemon', closed=True)
        self.assertEqual(owner, [(43, 1), (44, 2)])
        with self.assertRaisesRegex(ValueError, 'Frontend survived'):
            lifecycle.owner_pair([dict(baseline, processes=[daemon, core, tui])], 'daemon', owner, True)
        with self.assertRaisesRegex(ValueError, 'changed'):
            lifecycle.owner_pair([dict(baseline, processes=[daemon, dict(core, start_time=9)])],
                                 'daemon', owner, True)
        pure_cli = [dict(row, elapsed_ms=value, daemon=dict.fromkeys(lifecycle.METRICS, memory))
                    for row, value, memory in zip(rows, (2, 10_250, 30_040, 59_970), (512, 256, 512, 1024))]
        checkpoints = lifecycle.checkpoints(rows, 'daemon', pure_cli)
        self.assertEqual(checkpoints['60']['elapsed_ms'], 60_150)
        self.assertEqual(checkpoints['60']['cli_elapsed_ms'], 59_970)
        self.assertEqual(checkpoints['60']['gap_to_cli']['client']['pss_bytes']['bytes'], 0)
        self.assertEqual(checkpoints['10']['gap_to_cli']['client']['pss_bytes']['bytes'], 768)
        with self.assertRaisesRegex(ValueError, '60 seconds'):
            lifecycle.checkpoints(rows, 'daemon', pure_cli[:-1])

    def test_memory_plan_keeps_gui_and_cli_baselines_on_their_measurement_runners(self):
        shards = memory_benchmark.memory_shards
        plan = shards.plan(dict(slint=True, cli=True, overrides=True, tui=True,
                                settings=True, catalog=True, desktop_background=True,
                                hardware_acceleration=True))
        for variant in ('plain', 'rules'):
            prefix = ('rules-' if variant == 'rules' else '') + 'background-'
            self.assertIn(('rules-' if variant == 'rules' else '') + 'home', plan[variant+'-visible'])
            self.assertIn(prefix+'gui-headless', plan[variant+'-gui'])
            self.assertIn(prefix+'tray-idle', plan[variant+'-gui'])
            self.assertIn(prefix+'headless', plan[variant+'-cli'])
            self.assertIn(prefix+'tui-after-cycles-closed', plan[variant+'-cli'])
            for baseline in ('gui-headless', 'tray-idle', 'headless'):
                self.assertEqual(shards.scene_seconds(prefix+baseline, 10), 61)
        for mode in ('software', 'hardware'):
            shard = f'hardware-acceleration-{mode}'
            self.assertIn(shard, plan)
            for phase in shards.HARDWARE_ACCELERATION_PHASES:
                scene = f'hardware-acceleration-{mode}-{phase}'
                self.assertIn(scene, plan[shard])
                expected_seconds = 61 if phase.endswith(('tray-idle', 'hidden')) else 10
                self.assertEqual(shards.scene_seconds(scene, 10), expected_seconds)
        self.assertEqual(
            memory_benchmark.parse_drm_fdinfo('drm-memory-vram:\t16384 KiB\ndrm-resident-gtt:\t4 MiB\n'),
            {'drm-memory-vram': 16384 * 1024, 'drm-resident-gtt': 4 * 1048576},
        )

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        override = patch.dict(os.environ, {
            'BUILD_INPUTS_DIR': directory.name,
            'RUNNER_TEMP': directory.name,
            **{name: str(Path(directory.name) / name.lower()) for name in (
                'GITHUB_ENV', 'GITHUB_OUTPUT', 'GITHUB_STATE', 'GITHUB_STEP_SUMMARY')},
        })
        override.start()
        self.addCleanup(override.stop)

    def test_local_rust_cache_invalidates_dependencies_compiler_and_build_flags(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root/'Cargo.lock').write_text('slint = 1.18.1')
            (root/'Cargo.toml').write_text('[workspace]')
            (root/'crates/ui').mkdir(parents=True)
            ui = root/'crates/ui/view.slint'
            ui.write_text('old UI')
            key, prefix = local_cache.rust_keys(root, b'compiler one', {})
            ui.write_text('new UI')
            changed, compatible = local_cache.rust_keys(root, b'compiler one', {})
            self.assertNotEqual(key, changed)
            self.assertEqual(prefix, compatible)
            icon = root/'crates/ui/icon.svg'
            icon.write_text('<svg>old</svg>')
            before, generation = local_cache.rust_keys(root, b'compiler one', {})
            icon.write_text('<svg>new</svg>')
            after, compatible = local_cache.rust_keys(root, b'compiler one', {})
            self.assertNotEqual(before, after)
            self.assertEqual(generation, compatible)
            (root/'.github/workflows').mkdir(parents=True)
            workflow = root/'.github/workflows/ci.yml'
            workflow.write_text('ndk: 28')
            before = local_cache.rust_keys(root, b'compiler one', {})[0]
            workflow.write_text('ndk: 29')
            self.assertNotEqual(before, local_cache.rust_keys(root, b'compiler one', {})[0])
            vendor = root/'vendor/backend'
            (vendor/'java').mkdir(parents=True)
            (vendor/'Cargo.toml').write_text('[package]\nname="backend"\nversion="1.0.0"\n')
            java = vendor/'java/Helper.java'
            java.write_text('old helper')
            before, generation = local_cache.rust_keys(root, b'compiler one', {})
            java.write_text('new helper')
            after, compatible = local_cache.rust_keys(root, b'compiler one', {})
            self.assertNotEqual(before, after)
            self.assertEqual(generation, compatible)
            (vendor/'Cargo.toml').write_text('[package]\nname="backend"\nversion="1.0.0"\n[features]\nnew=[]\n')
            self.assertNotEqual(generation, local_cache.rust_keys(root, b'compiler one', {})[1])
            (root/'Cargo.lock').write_text('slint = 1.19.0')
            new_prefix = local_cache.rust_keys(root, b'compiler one', {})[1]
            self.assertNotEqual(prefix, new_prefix)
            # The compiler-compatible fallback may retain unrelated libraries;
            # Cargo still resolves/builds against the new lockfile.
            self.assertTrue(prefix.startswith(local_cache.rust_environment_key(b'compiler one', {})))
            self.assertTrue(new_prefix.startswith(local_cache.rust_environment_key(b'compiler one', {})))
            self.assertNotEqual(new_prefix, local_cache.rust_keys(root, b'compiler two', {})[1])
            self.assertNotEqual(new_prefix, local_cache.rust_keys(root, b'compiler one', {'RUSTFLAGS':'-C target-cpu=native'})[1])

    def test_local_cache_archives_preserve_data_and_reject_escaping_links(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root/'source'; source.mkdir()
            (source/'module').write_bytes(b'valid cached dependency')
            archive = root/'cache.tar.gz'
            local_cache.pack([source], archive)
            restored = root/'restored'
            local_cache.unpack(archive, [restored])
            self.assertEqual((restored/'module').read_bytes(), b'valid cached dependency')
            escape = 'escape-' + root.name
            for name, kind in [('0/../../'+escape, tarfile.REGTYPE), ('0/link', tarfile.SYMTYPE)]:
                with tarfile.open(archive, 'w:gz') as output:
                    info=tarfile.TarInfo(name); info.type=kind; info.linkname='../../'+escape
                    output.addfile(info)
                with self.assertRaises(ValueError): local_cache.unpack(archive, [restored])
            self.assertFalse((root.parent/escape).exists())

    def test_rust_cache_version_bump_preserves_dependencies_but_feature_changes_do_not(self):
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary)
            def version(value, feature='old'):
                (root/'Cargo.toml').write_text('[workspace.package]\nversion="'+value+'"\n'
                    '[workspace.dependencies]\nslint={version="1",features=["'+feature+'"]}\n')
                (root/'Cargo.lock').write_text('[[package]]\nname="clash"\nversion="'+value+'"\n'
                    '[[package]]\nname="slint"\nversion="1.0.0"\nsource="registry+test"\n')
            version('0.6.0')
            first=local_cache.rust_keys(root,b'compiler',{})[1]
            version('0.6.1')
            self.assertEqual(first,local_cache.rust_keys(root,b'compiler',{})[1])
            version('0.6.1','new')
            self.assertNotEqual(first,local_cache.rust_keys(root,b'compiler',{})[1])

    def test_local_vendor_artifacts_survive_cache_cleanup_without_saving_other_workspace_objects(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            target, cache = root/'target', root/'external'
            packages = {'vendor/renderer': 'renderer-patch', 'crates/core': 'clash-core'}
            objects = {
                'release/deps/librenderer_patch-first.rlib': b'compiled library',
                'release/deps/renderer_patch-first.d': b'dependency paths',
                'release/.fingerprint/renderer-patch-first/lib-renderer_patch.json': b'fingerprint',
                'aarch64-linux-android/release/build/renderer-patch/second/output': b'generated bindings',
                'release/build/renderer-patch/third/out/librenderer_patch.rlib': b'new Cargo library',
                'release/build/renderer-patch/third/fingerprint/lib-renderer_patch.json': b'new fingerprint',
                'release/build/renderer-patch/third/run/stdout': b'new build script',
            }
            for relative, data in {**objects, 'release/deps/libclash_core-first.rlib': b'application'}.items():
                path = target/relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(data)
            local_cache.workspace_vendor_objects(root, cache, packages, save=True)
            shutil.rmtree(target)
            local_cache.workspace_vendor_objects(root, cache, packages)
            for relative, data in objects.items():
                self.assertEqual((target/relative).read_bytes(), data)
            self.assertFalse((target/'release/deps/libclash_core-first.rlib').exists())

    def test_incomplete_or_escaping_vendor_receipts_restore_no_partial_compiler_objects(self):
        for corruption in ('changed', 'missing', 'escape'):
            with self.subTest(corruption=corruption), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                target, cache = root/'target', root/'external'
                packages = {'vendor/renderer': 'renderer-patch'}
                for name in ('first', 'second'):
                    path = target/f'release/deps/librenderer_patch-{name}.rlib'
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_bytes(name.encode())
                local_cache.workspace_vendor_objects(root, cache, packages, save=True)
                shutil.rmtree(target)
                path = cache/'vendor-objects/release/deps/librenderer_patch-second.rlib'
                if corruption == 'changed':
                    path.write_bytes(b'wrong')
                elif corruption == 'missing':
                    path.unlink()
                else:
                    receipt = cache/'vendor-objects.json'
                    value = json.loads(receipt.read_text())
                    value['files']['../../outside'] = {'size': 1, 'sha256': 'a'*64}
                    receipt.write_text(json.dumps(value))
                local_cache.workspace_vendor_objects(root, cache, packages)
                self.assertFalse(target.exists())
                self.assertFalse((root.parent/'outside').exists())

    def test_workspace_restore_identity_changes_for_environment_not_business_source(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root/'Cargo.toml').write_text('[workspace]\nmembers=[]\n')
            source = root/'crates/client/src/lib.rs'
            source.parent.mkdir(parents=True)
            source.write_text('first')
            arguments = (root, 'native-main-v4-macos-x64', root/'receipt')
            environment = {'CARGO_HOME': str(root/'cargo')}
            first = local_cache.workspace_restore_identity(
                *arguments, compiler=b'compiler one', environment=environment)
            source.write_text('second')
            second = local_cache.workspace_restore_identity(
                *arguments, compiler=b'compiler one', environment=environment)
            self.assertEqual(first, second)
            self.assertEqual(first['paths'], [str(root/'cargo/registry'), str(root/'cargo/git'),
                                               str(root/'target'), str(root/'receipt')])
            for compiler, settings in (
                (b'compiler two', environment),
                (b'compiler one', {**environment, 'RUSTFLAGS': '-C target-cpu=native'}),
                *[(b'compiler one', {**environment, name: 'different'})
                  for name in ('CARGO_ENCODED_RUSTFLAGS', 'CARGO_BUILD_TARGET', 'CC',
                               'CXX', 'CFLAGS', 'CXXFLAGS', 'CMAKE_TOOLCHAIN_FILE')],
            ):
                different = local_cache.workspace_restore_identity(
                    *arguments, compiler=compiler, environment=settings)
                self.assertNotEqual(first['prefix'], different['prefix'])
            (root/'Cargo.toml').write_text('[workspace]\nmembers=[]\n[profile.release]\nlto="thin"\n')
            different = local_cache.workspace_restore_identity(
                *arguments, compiler=b'compiler one', environment=environment)
            self.assertNotEqual(first['prefix'], different['prefix'])
            versions = root/'.github/build-versions.json'
            versions.parent.mkdir()
            versions.write_text('{"tools":{"python_macos":"different"}}')
            changed_tool = local_cache.workspace_restore_identity(
                *arguments, compiler=b'compiler one', environment=environment)
            self.assertNotEqual(different['prefix'], changed_tool['prefix'])
            for family in ('native-main-v4-linux-x64', 'native-main-v4-windows-arm64',
                           'android-main-v4-arm64'):
                different = local_cache.workspace_restore_identity(
                    root, family, root/'receipt', compiler=b'compiler one',
                    environment=environment)
                self.assertNotEqual(first['prefix'], different['prefix'])
            with self.assertRaises(ValueError):
                local_cache.workspace_restore_identity(
                    root, 'native-main-v4-linux-x64\nunsafe', root/'receipt')
            for obsolete in ('native-main-v3-linux-x64', 'android-main-v3-x64'):
                with self.subTest(obsolete=obsolete), self.assertRaises(ValueError):
                    local_cache.workspace_restore_identity(
                        root, obsolete, root/'receipt')

    def test_windows_cache_preserves_the_receipt_directory_spelling_used_to_save(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root/'Cargo.toml').write_text('[workspace]\nmembers=[]\n')
            directory = r'D:\a\_temp/workspace-sources'
            identity = local_cache.workspace_restore_identity(
                root, 'native-main-v4-windows-x64', directory, compiler=b'rustc', environment={})
            self.assertEqual(identity['paths'][-1], directory)

    def test_compiler_fallback_reuses_objects_across_dependency_and_feature_changes(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            manifest = root/'Cargo.toml'
            manifest.write_text('[workspace]\nmembers=[]\n')
            lockfile = root/'Cargo.lock'
            lockfile.write_text('version=4\n')
            arguments = (root, 'native-main-v4-macos-x64', root/'receipt')
            initial = local_cache.workspace_restore_identity(*arguments, compiler=b'rustc', environment={})
            exact = local_cache.rust_keys(root, b'rustc', {})[0]
            for manifest_text, lock_text in (
                    ('[workspace]\nmembers=[]\n[workspace.dependencies]\ntokio="1"\n', 'version=4\n'),
                    ('[workspace]\nmembers=[]\n[workspace.dependencies]\ntokio={version="1",features=["process"]}\n',
                     'version=4\n[[package]]\nname="tokio"\nversion="1.0"\nsource="registry+test"\n')):
                manifest.write_text(manifest_text)
                lockfile.write_text(lock_text)
                current = local_cache.workspace_restore_identity(*arguments, compiler=b'rustc', environment={})
                self.assertEqual(initial['prefix'], current['prefix'])
                self.assertNotEqual(initial['legacy_prefix'], current['legacy_prefix'])
                self.assertNotEqual(exact, local_cache.rust_keys(root, b'rustc', {})[0])
            cargo = root/'.cargo'
            cargo.mkdir()
            (cargo/'config.toml').write_text('[build]\nrustflags=["-C","target-cpu=native"]\n')
            current = local_cache.workspace_restore_identity(*arguments, compiler=b'rustc', environment={})
            self.assertNotEqual(initial['prefix'], current['prefix'])

    def test_compiler_compatibility_scopes_tools_and_preserves_legacy_lookup(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root/'Cargo.toml').write_text('[workspace]\nmembers=[]\n')
            versions = root/'.github/build-versions.json'
            versions.parent.mkdir()
            baseline = {'tools': {'rust': '1', 'python': '3', 'python_macos': '3',
                                   'gradle': '1'},
                        'upstream': {'android': {'ndk': '1', 'system_image': 'one'},
                                     'linux': {'image': 'ubuntu@sha256:first'}}}
            versions.write_text(json.dumps(baseline))
            def identity(family):
                return local_cache.workspace_restore_identity(
                    root, family, root/'receipt', compiler=b'rustc', environment={})
            macos = identity('native-main-v4-macos-x64')
            android = identity('android-main-v4-arm64')
            linux = identity('native-main-v4-linux-x64')
            legacy = local_cache.rust_keys(root, b'rustc', {})[1].rstrip('-')
            expected = local_cache.rust_environment_key(b'rustc', {}) + hashlib.sha256(
                (legacy+hashlib.sha256(versions.read_bytes()).hexdigest()).encode()).hexdigest()
            self.assertEqual(macos['legacy_prefix'], 'native-main-v4-macos-x64--'+expected)
            baseline['tools']['gradle'] = '2'
            baseline['upstream']['android']['system_image'] = 'two'
            versions.write_text(json.dumps(baseline))
            for family, original in (('native-main-v4-macos-x64', macos), ('android-main-v4-arm64', android)):
                self.assertEqual(original['prefix'], identity(family)['prefix'])
            baseline['upstream']['android']['ndk'] = '2'
            versions.write_text(json.dumps(baseline))
            self.assertEqual(macos['prefix'], identity('native-main-v4-macos-x64')['prefix'])
            self.assertNotEqual(android['prefix'], identity('android-main-v4-arm64')['prefix'])
            baseline['upstream']['linux']['image'] = 'ubuntu@sha256:second'
            versions.write_text(json.dumps(baseline))
            self.assertNotEqual(linux['prefix'], identity('native-main-v4-linux-x64')['prefix'])
            baseline['tools']['python_macos'] = '4'
            versions.write_text(json.dumps(baseline))
            self.assertNotEqual(macos['prefix'], identity('native-main-v4-macos-x64')['prefix'])

    def test_only_current_successful_compiler_checkpoint_allows_failure_save(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            environment = {'GITHUB_ACTIONS': 'true', 'GITHUB_REF': 'refs/heads/main',
                           'GITHUB_RUN_ID': '123', 'GITHUB_RUN_ATTEMPT': '2',
                           'GITHUB_ENV': str(root/'environment')}
            with patch.dict(os.environ, environment, clear=True), \
                    patch.object(local_cache.subprocess, 'check_output', return_value='a'*40+'\n'):
                self.assertFalse(local_cache.allow_completed_compiler_cache(root))
                local_cache.compiler_cache_checkpoint(root)
                checkpoint = root/'target/compiler-cache-ready.json'
                original = checkpoint.read_text()
                for field in ('schema', 'run_id', 'attempt', 'commit'):
                    record = json.loads(original)
                    record[field] = 'stale'
                    checkpoint.write_text(json.dumps(record))
                    self.assertFalse(local_cache.allow_completed_compiler_cache(root), field)
                for invalid in ('[]', '{bad json', 'x'*4097):
                    checkpoint.write_text(invalid)
                    self.assertFalse(local_cache.allow_completed_compiler_cache(root))
                checkpoint.write_text(original)
                with patch.dict(os.environ, {'GITHUB_REF': 'refs/pull/1/merge'}):
                    self.assertFalse(local_cache.allow_completed_compiler_cache(root))
                self.assertFalse((root/'environment').exists())
                self.assertTrue(local_cache.allow_completed_compiler_cache(root))
                self.assertEqual((root/'environment').read_text(), 'CACHE_ON_FAILURE=true\n')

    def test_compiler_fallback_generations_share_the_existing_retention_family(self):
        suffix = '-workspace-'+'a'*64+'-local-deps-v1-check-Darwin-x64-'+'b'*16+'-'+'c'*16
        legacy = 'native-main-v2-macos-x64--'+suffix
        current = 'native-main-v4-macos-x64--v1-'+'d'*64+'-'+'e'*64+suffix
        self.assertEqual(storage.lineage(legacy), storage.lineage(current))
        newer = current.replace('d'*64, 'f'*64).replace('a'*64, '0'*64)
        self.assertEqual(storage.lineage(current), storage.lineage(newer))
        self.assertEqual(storage.lineage(current), storage.lineage(current.replace('local-deps-v1', 'local-deps-v2')))
        self.assertNotEqual(storage.lineage(current), storage.lineage(current.replace('macos-x64', 'macos-arm64')))

    def test_changed_vendor_source_invalidates_restored_fingerprints_before_cargo_runs(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            vendor = root/'vendor/renderer'
            vendor.mkdir(parents=True)
            (vendor/'Cargo.toml').write_text('[package]\nname="renderer-patch"\nversion="1.0.0"\n')
            code = vendor/'lib.rs'
            code.write_text('old source')
            fingerprint = root/'target/release/.fingerprint/renderer-patch-first/lib-renderer_patch.json'
            fingerprint.parent.mkdir(parents=True)
            fingerprint.write_text('old fingerprint')
            tracked = b'vendor/renderer/Cargo.toml\0vendor/renderer/lib.rs\0'
            with patch.object(local_cache.subprocess, 'check_output', return_value=tracked), \
                    patch.dict(os.environ, {'WORKSPACE_SOURCE_CACHE': str(root/'external/source.json')}):
                local_cache.workspace_sources(root, save=True)
                shutil.rmtree(root/'target')
                code.write_text('changed source')
                local_cache.workspace_sources(root)
            self.assertFalse(fingerprint.exists())

    def test_new_cargo_fingerprints_are_invalidated_when_shared_build_inputs_change(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            code, watched = root/'crates/ui/lib.rs', root/'crates/layout/shared.slint'
            code.parent.mkdir(parents=True)
            watched.parent.mkdir(parents=True)
            (code.parent/'Cargo.toml').write_text('[package]\nname="client-ui"\nversion="1.0.0"\n')
            code.write_text('source')
            watched.write_text('old layout')
            unit = root/'target/release/build/client-ui/first'
            output = unit/'run/stdout'
            marker = unit/'fingerprint/lib-client_ui.json'
            output.parent.mkdir(parents=True)
            marker.parent.mkdir(parents=True)
            output.write_text('cargo:rerun-if-changed='+str(watched)+'\n')
            marker.write_text('cached fingerprint')
            objects = unit/'out/libclient_ui.rlib'
            objects.parent.mkdir(parents=True)
            objects.write_bytes(b'compiled object')
            tracked = b'crates/ui/Cargo.toml\0crates/ui/lib.rs\0crates/layout/shared.slint\0'
            with patch.object(local_cache.subprocess, 'check_output', return_value=tracked):
                local_cache.workspace_sources(root, save=True)
                watched.write_text('changed layout')
                local_cache.workspace_sources(root)
            self.assertFalse(marker.exists())
            self.assertTrue(objects.exists())

    def test_malformed_workspace_receipt_preserves_sources_and_existing_compiler_objects(self):
        for value in ([], None, 'invalid', 1):
            with self.subTest(value=value), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                source = root/'crates/core/lib.rs'
                source.parent.mkdir(parents=True)
                source.write_bytes(b'current source')
                stamp = source.stat().st_mtime_ns
                artifact = root/'target/release/deps/libcore-current.rlib'
                artifact.parent.mkdir(parents=True)
                artifact.write_bytes(b'existing compiler object')
                receipt = root/'external/source.json'
                receipt.parent.mkdir()
                receipt.write_text(json.dumps(value))
                with patch.object(local_cache.subprocess, 'check_output', return_value=b'crates/core/lib.rs\0'), \
                        patch.dict(os.environ, {'WORKSPACE_SOURCE_CACHE': str(receipt)}):
                    local_cache.workspace_sources(root)
                self.assertEqual(source.read_bytes(), b'current source')
                self.assertEqual(source.stat().st_mtime_ns, stamp)
                self.assertEqual(artifact.read_bytes(), b'existing compiler object')

    def test_workspace_cache_verifies_contents_before_restoring_times_and_invalidates_changed_crates(self):
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary)
            for name in ('ui','core'):
                folder=root/'crates'/name;folder.mkdir(parents=True)
                (folder/'Cargo.toml').write_text('[package]\nname="clash-'+name+'"\nversion="1.0.0"\n')
                (folder/'lib.rs').write_bytes(b'original source')
            java=root/'apps/android/app/MainActivity.java';java.parent.mkdir(parents=True)
            java.write_bytes(b'original Java host')
            vendor=root/'vendor/slint-android';vendor.mkdir(parents=True)
            (vendor/'Cargo.toml').write_text('[package]\nname="slint-android"\nversion="1.0.0"\n')
            backend=vendor/'lib.rs';backend.write_bytes(b'original backend')
            paths=sorted(p.relative_to(root).as_posix() for p in root.rglob('*') if p.is_file())
            tracked='\0'.join(paths).encode()
            ui=root/'crates/ui/lib.rs';core=root/'crates/core/lib.rs'
            previous=core.stat().st_mtime_ns
            with patch.object(local_cache.subprocess,'check_output',return_value=tracked), \
                    patch.dict(os.environ,{'WORKSPACE_SOURCE_CACHE':str(root/'external/source.json')}):
                local_cache.workspace_sources(root,save=True)
                for name in ('ui','core'):
                    target=root/'target/release/.fingerprint'/('clash-'+name+'-hash')
                    target.mkdir(parents=True);(target/'lib-info').write_bytes(b'fingerprint')
                backend_fingerprint=root/'target/release/.fingerprint/slint-android-hash'
                backend_fingerprint.mkdir(parents=True)
                v2=root/'target/release/.fingerprint/clash-ui/another-hash'
                v2.mkdir(parents=True);(v2/'lib-info').write_bytes(b'fingerprint')
                # Checkout made unchanged sources newer. Conversely, changed
                # contents can belong to an older branch timestamp.
                os.utime(core,ns=(previous+1_000_000,previous+1_000_000))
                ui.write_bytes(b'changed source');os.utime(ui,ns=(1,1))
                java.write_bytes(b'changed Android host; unrelated to desktop Rust libraries')
                backend.write_bytes(b'changed backend');os.utime(backend,ns=(1,1))
                local_cache.workspace_sources(root)
            self.assertEqual(core.stat().st_mtime_ns,previous)
            self.assertEqual(ui.read_bytes(),b'changed source')
            self.assertFalse((root/'target/release/.fingerprint/clash-ui-hash').exists())
            self.assertFalse(v2.exists())
            self.assertFalse(backend_fingerprint.exists())
            self.assertTrue((root/'target/release/.fingerprint/clash-core-hash/lib-info').exists())

    def test_workspace_cache_invalidates_shared_slint_consumers_outside_the_ui_crate(self):
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary);ui=root/'crates/ui';mobile=root/'apps/android/native'
            ui.mkdir(parents=True);mobile.mkdir(parents=True)
            (ui/'Cargo.toml').write_text('[package]\nname="clash-ui"\nversion="1.0.0"\n')
            (mobile/'Cargo.toml').write_text('[package]\nname="clash-android"\nversion="1.0.0"\n')
            view=ui/'mobile.slint';view.write_bytes(b'old component')
            paths='\0'.join(p.relative_to(root).as_posix() for p in root.rglob('*') if p.is_file()).encode()
            with patch.object(local_cache.subprocess,'check_output',return_value=paths), \
                    patch.dict(os.environ,{'WORKSPACE_SOURCE_CACHE':str(root/'external/source.json')}):
                local_cache.workspace_sources(root,save=True)
                profile=root/'target/aarch64-linux-android/release'
                output=profile/'build/clash-android-hash/output';output.parent.mkdir(parents=True)
                output.write_text('cargo:rerun-if-changed='+str(view)+'\n')
                fingerprint=profile/'.fingerprint/clash-android-hash';fingerprint.mkdir(parents=True)
                (fingerprint/'lib-info').write_bytes(b'cached fingerprint')
                view.write_bytes(b'new component');os.utime(view,ns=(1,1))
                local_cache.workspace_sources(root)
                self.assertFalse(fingerprint.exists())

    def test_documentation_resource_additions_preserve_all_compiler_objects(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            tracked = []
            sources = []
            for relative, package in (('crates/ui', 'client-ui'), ('vendor/winit', 'winit')):
                directory = root/relative
                directory.mkdir(parents=True)
                (directory/'Cargo.toml').write_text(f'[package]\nname="{package}"\nversion="1.0.0"\n')
                source = directory/'lib.rs'
                source.write_bytes(b'unchanged source')
                sources.append((source, source.stat().st_mtime_ns))
                tracked.extend((relative+'/Cargo.toml', relative+'/lib.rs'))
            with patch.object(local_cache.subprocess, 'check_output',
                              side_effect=lambda *args, **kwargs: '\0'.join(tracked).encode()), \
                    patch.dict(os.environ, {'WORKSPACE_SOURCE_CACHE': str(root/'external/source.json')}):
                local_cache.workspace_sources(root, save=True)
                markers = []
                for package in ('client-ui', 'winit'):
                    marker = root/'target/release/.fingerprint'/(package+'-first')/'lib-info'
                    marker.parent.mkdir(parents=True)
                    marker.write_bytes(b'cached compiler object')
                    markers.append(marker)
                for name in ('download-button.svg', 'website-button.svg'):
                    resource = root/'resources/icons'/name
                    resource.parent.mkdir(parents=True, exist_ok=True)
                    resource.write_text('<svg/>')
                    tracked.append(resource.relative_to(root).as_posix())
                (root/'README.md').write_text('Documentation with two download buttons')
                tracked.append('README.md')
                with patch('sys.stdout', new_callable=io.StringIO) as output:
                    local_cache.workspace_sources(root)
                self.assertIn('invalidated 0 changed crates', output.getvalue())
                for marker in markers:
                    self.assertEqual(marker.read_bytes(), b'cached compiler object')
                for source, stamp in sources:
                    self.assertEqual(source.stat().st_mtime_ns, stamp)

    def test_changed_embedded_resources_refresh_times_and_only_invalidate_declared_consumers(self):
        for watcher in ('none', 'file', 'directory', 'removed'):
            with self.subTest(watcher=watcher), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                icon = root/'resources/icons/app.png'
                icon.parent.mkdir(parents=True)
                icon.write_bytes(b'old icon')
                tracked = ['resources/icons/app.png']
                for relative, package in (('crates/ui', 'client-ui'), ('vendor/winit', 'winit')):
                    directory = root/relative
                    directory.mkdir(parents=True)
                    (directory/'Cargo.toml').write_text(f'[package]\nname="{package}"\nversion="1.0.0"\n')
                    tracked.append(relative+'/Cargo.toml')
                with patch.object(local_cache.subprocess, 'check_output',
                                  side_effect=lambda *args, **kwargs: '\0'.join(tracked).encode()), \
                        patch.dict(os.environ, {'WORKSPACE_SOURCE_CACHE': str(root/'external/source.json')}):
                    local_cache.workspace_sources(root, save=True)
                    markers = {}
                    for package in ('client-ui', 'winit'):
                        marker = root/'target/release/.fingerprint'/(package+'-first')/'lib-info'
                        marker.parent.mkdir(parents=True)
                        marker.write_bytes(b'cached compiler object')
                        markers[package] = marker
                    if watcher != 'none':
                        output = root/'target/release/build/client-ui-first/output'
                        output.parent.mkdir(parents=True)
                        watched = icon if watcher == 'file' else icon.parent
                        output.write_text('cargo:rerun-if-changed='+str(watched)+'\n')
                    stamp = max(marker.stat().st_mtime_ns for marker in markers.values()) + 1_000_000
                    if watcher == 'removed':
                        icon.unlink()
                        tracked.remove('resources/icons/app.png')
                    else:
                        icon.write_bytes(b'new icon')
                        os.utime(icon, ns=(1, 1))
                    with patch.object(local_cache.time, 'time_ns', return_value=stamp):
                        local_cache.workspace_sources(root)
                if watcher != 'removed':
                    self.assertEqual(icon.stat().st_mtime_ns, stamp)
                self.assertEqual(icon.parent.stat().st_mtime_ns, stamp)
                self.assertEqual(markers['client-ui'].exists(), watcher == 'none')
                self.assertEqual(markers['winit'].read_bytes(), b'cached compiler object')

    def test_dependency_manifest_updates_leave_unrelated_workspace_objects_for_cargo(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            manifest = root/'Cargo.toml'
            manifest.write_text('[workspace]\nmembers=[]\n')
            lockfile = root/'Cargo.lock'
            lockfile.write_text('version=4\n')
            vendor = root/'vendor/renderer'
            vendor.mkdir(parents=True)
            (vendor/'Cargo.toml').write_text('[package]\nname="renderer"\nversion="1.0.0"\n')
            paths = b'Cargo.toml\0Cargo.lock\0vendor/renderer/Cargo.toml\0'
            with patch.object(local_cache.subprocess, 'check_output', return_value=paths), \
                    patch.dict(os.environ, {'WORKSPACE_SOURCE_CACHE': str(root/'receipt/source.json')}):
                local_cache.workspace_sources(root, save=True)
                marker = root/'target/release/.fingerprint/renderer-first/lib-info'
                marker.parent.mkdir(parents=True)
                marker.write_bytes(b'unrelated renderer object')
                manifest.write_text('[workspace]\nmembers=[]\n[workspace.dependencies]\ntokio="1"\n')
                lockfile.write_text('version=4\n[[package]]\nname="tokio"\nversion="1.0"\n')
                local_cache.workspace_sources(root)
                self.assertTrue(marker.is_file())
                output = root/'target/release/build/renderer-first/output'
                output.parent.mkdir(parents=True)
                output.write_text('cargo:rerun-if-changed='+str(manifest)+'\n')
                local_cache.workspace_sources(root)
                self.assertFalse(marker.exists())



    def test_shared_android_sources_require_the_current_lockfiles_and_archive_digest(self):
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary);home=root/'home';out=root/'shared'
            (home/'go/pkg/mod/cache/download/example/@v').mkdir(parents=True)
            module=home/'go/pkg/mod/cache/download/example/@v/v1.0.0.zip';module.write_bytes(b'verified source zip')
            (home/'go/bin').mkdir(parents=True)
            for tool in ('gomobile','gobind'): (home/'go/bin'/tool).write_bytes(b'verified tool')
            (root/'apps/android/core').mkdir(parents=True)
            mod=root/'apps/android/core/go.mod';mod.write_bytes(b'module test')
            (root/'apps/android/core/go.sum').write_bytes(b'checksums')
            with patch.object(build_inputs,'ROOT',root),patch.object(build_inputs.Path,'home',return_value=home), \
                    patch.object(build_inputs,'current_commit',return_value='a'*40), \
                    patch.object(android_build,'ensure_binding_tool'),patch.object(build_inputs.subprocess,'run'), \
                    patch.dict(os.environ, {'GITHUB_ACTIONS': 'true'}):
                build_inputs.shared_go(out)
                module.unlink()
                build_inputs.shared_go(out,restore=True)
                self.assertEqual(module.read_bytes(),b'verified source zip')
                mod.write_bytes(b'changed dependency')
                with self.assertRaises(ValueError): build_inputs.shared_go(out,restore=True)
                mod.write_bytes(b'module test')
                archive=out/'go-source.tar.gz';archive.write_bytes(archive.read_bytes()+b'tampered')
                with self.assertRaises(ValueError): build_inputs.shared_go(out,restore=True)

    def test_shared_android_sources_reject_untidy_lockfiles_before_packing_or_building_tools(self):
        with tempfile.TemporaryDirectory() as temporary, \
                patch.object(build_inputs.subprocess, 'run', side_effect=subprocess.CalledProcessError(1, 'go')) as execute, \
                patch.object(android_build, 'ensure_binding_tool') as binding, \
                patch.object(local_cache, 'pack') as pack:
            directory = Path(temporary)
            with self.assertRaises(subprocess.CalledProcessError):
                build_inputs.shared_go(directory)
            self.assertEqual(execute.call_args.args[0][-3:], ['mod', 'tidy', '-diff'])
            binding.assert_not_called()
            pack.assert_not_called()
            self.assertFalse((directory/'receipt.json').exists())

    def test_shared_android_sources_retry_only_timeouts_and_keep_a_limit(self):
        command = ['go', '-C', str(build_inputs.ROOT/'apps/android/core'), 'mod', 'tidy', '-diff']
        timeout = subprocess.TimeoutExpired(command, 300)
        with patch.object(build_inputs.subprocess, 'run', side_effect=[timeout, None]) as execute:
            build_inputs.prepare_go_sources(['tidy', '-diff'])
            self.assertEqual(execute.call_count, 2)
            self.assertEqual(execute.call_args_list[0], execute.call_args_list[1])
        with patch.object(build_inputs.subprocess, 'run', side_effect=timeout) as execute:
            with self.assertRaises(subprocess.TimeoutExpired):
                build_inputs.prepare_go_sources(['tidy', '-diff'])
            self.assertEqual(execute.call_count, 2)
        error = subprocess.CalledProcessError(1, command)
        with patch.object(build_inputs.subprocess, 'run', side_effect=error) as execute:
            with self.assertRaises(subprocess.CalledProcessError):
                build_inputs.prepare_go_sources(['tidy', '-diff'])
            execute.assert_called_once()

    def test_interrupted_extraction_keeps_existing_files_and_compiler_cleanup_preserves_reports(self):
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary);source=root/'source';source.mkdir()
            (source/'object.rlib').write_bytes(b'new complete object')
            archive=root/'cache.tar.gz';local_cache.pack([source],archive)
            restored=root/'restored';restored.mkdir();object_file=restored/'object.rlib'
            object_file.write_bytes(b'old valid object')
            with patch.object(local_cache.shutil,'copyfileobj',side_effect=OSError('disk write interrupted')):
                with self.assertRaises(OSError):local_cache.unpack(archive,[restored])
            self.assertEqual(object_file.read_bytes(),b'old valid object')
            self.assertEqual(list(restored.glob('.cache-extract-*')),[])
            target=root/'target'
            for name in ('release/deps/bad.rlib','aarch64-linux-android/release/deps/bad.rlib',
                         'debug/deps/bad.rlib','aarch64-linux-android/debug/deps/bad.rlib',
                         'dependency-snapshot/inputs.json','android-report/logcat.txt'):
                path=target/name;path.parent.mkdir(parents=True,exist_ok=True);path.write_bytes(b'preserve only reports/inputs')
            unpacked=root/'cargo/registry/src/crate/lib.rs'
            unpacked.parent.mkdir(parents=True);unpacked.write_bytes(b'incomplete restored source')
            with patch.dict(os.environ,{'GITHUB_ACTIONS':'true','CARGO_HOME':str(root/'cargo'),
                                       'WORKSPACE_SOURCE_CACHE':str(root/'external/source.json')}):
                local_cache.discard_restore(root)
            self.assertFalse((target/'release').exists())
            self.assertFalse((target/'aarch64-linux-android/release').exists())
            self.assertFalse((target/'debug').exists())
            self.assertFalse((target/'aarch64-linux-android/debug').exists())
            self.assertTrue((target/'dependency-snapshot/inputs.json').exists())
            self.assertTrue((target/'android-report/logcat.txt').exists())
            self.assertFalse(unpacked.exists())

    def test_dependency_snapshot_archives_keep_lockfiles(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root/'snapshot'; source.mkdir()
            (source/'Cargo.lock').write_bytes(b'locked source versions')
            archive = root/'cache.tar.gz'
            local_cache.pack([source], archive)
            local_cache.unpack(archive, [root/'restored'])
            self.assertEqual((root/'restored/Cargo.lock').read_bytes(), b'locked source versions')

    def test_dependency_refresh_rejects_normal_ci_before_running_commands(self):
        for variables in ({}, {'GITHUB_ACTIONS': 'true', 'GITHUB_EVENT_NAME': 'push'}):
            with patch.dict(os.environ, variables, clear=True), \
                    patch.object(build_inputs.subprocess, 'run') as command:
                with self.assertRaisesRegex(ValueError, 'explicitly dispatched'):
                    build_inputs.refresh(Path('/unused'))
                command.assert_not_called()

    def test_approved_tool_check_rejects_search_path_drift_before_compiling(self):
        selected = build_inputs.tool_versions()
        for python_version, go_version, java_version, expected in (
            (selected['python'], 'go' + selected['go'], selected['java'].split('+')[0], None),
            ('3.14.0', 'go' + selected['go'], selected['java'].split('+')[0], 'Python'),
            (selected['python'], 'go1.26.10', selected['java'].split('+')[0], 'Go'),
            (selected['python'], 'go' + selected['go'], '17.0.21', 'Java'),
        ):
            with self.subTest(python=python_version, go=go_version, java=java_version), \
                    patch.object(build_inputs.sys, 'version', python_version), \
                    patch.object(build_inputs.subprocess, 'run', side_effect=[
                        subprocess.CompletedProcess([], 0, go_version + '\n', ''),
                        subprocess.CompletedProcess([], 0, '', '    java.version = ' + java_version + '\n'),
                    ]):
                if expected:
                    with self.assertRaisesRegex(ValueError, 'Active ' + expected):
                        build_inputs.check_tools()
                else:
                    build_inputs.check_tools()

    def test_android_package_checks_python_and_java_without_requiring_unused_go(self):
        selected = build_inputs.tool_versions()
        for java_version, accepted in ((selected['java'].split('+')[0], True), ('17.0.21', False)):
            with self.subTest(java=java_version), \
                    patch.object(build_inputs.sys, 'version', selected['python']), \
                    patch.object(build_inputs.subprocess, 'run', return_value=subprocess.CompletedProcess(
                        [], 0, '', '    java.version = ' + java_version + '\n')) as execute:
                if accepted:
                    build_inputs.check_tools(('java',))
                else:
                    with self.assertRaisesRegex(ValueError, 'Active Java'):
                        build_inputs.check_tools(('java',))
                execute.assert_called_once()
                self.assertEqual(execute.call_args.args[0][0], 'java')

    def test_desktop_toolchain_report_never_invokes_ambient_android_tools(self):
        for system in ('windows', 'macos', 'linux'):
            def execute(command, **kwargs):
                self.assertIn(command[0], ('rustc', 'cargo'))
                return subprocess.CompletedProcess(command, 0, command[0] + ' version', '')

            with self.subTest(system=system), \
                    patch.object(build_inputs.shutil, 'which', side_effect=lambda name: name) as locate, \
                    patch.object(build_inputs.subprocess, 'run', side_effect=execute) as run_tool, \
                    patch.dict(os.environ, {'ANDROID_NDK_ROOT': '/unused-android-toolchain'}):
                report = build_inputs.toolchain_report(system)
            self.assertEqual([call.args[0] for call in locate.call_args_list], ['rustc', 'cargo'])
            self.assertEqual(run_tool.call_count, 2)
            self.assertEqual(set(report), {'python', 'rustc', 'cargo'})

    def test_android_toolchain_report_records_required_tools_and_ndk(self):
        with tempfile.TemporaryDirectory() as directory:
            (Path(directory) / 'source.properties').write_text('Pkg.Revision = fixture')
            with patch.object(build_inputs.shutil, 'which', side_effect=lambda name: name), \
                    patch.object(build_inputs.subprocess, 'run', side_effect=lambda command, **kwargs:
                                 subprocess.CompletedProcess(command, 0, command[0] + ' version', '')) as execute, \
                    patch.dict(os.environ, {'ANDROID_NDK_ROOT': directory}):
                report = build_inputs.toolchain_report('android')
            self.assertEqual([call.args[0][0] for call in execute.call_args_list],
                             ['rustc', 'cargo', 'go', 'java', 'gradle'])
            self.assertEqual(set(report), {'python', 'rustc', 'cargo', 'go', 'java', 'gradle', 'android_ndk'})
            self.assertEqual(report['android_ndk'], 'Pkg.Revision = fixture')

    def test_toolchain_report_rejects_an_unknown_system_before_running_tools(self):
        with patch.object(build_inputs.subprocess, 'run') as execute, \
                self.assertRaisesRegex(ValueError, 'Unknown build system'):
            build_inputs.toolchain_report('unknown')
        execute.assert_not_called()

    def test_gradle_tool_check_rejects_another_version_on_path(self):
        selected = build_inputs.tool_versions()
        for version, accepted in ((selected['gradle'], True), ('9.6.0', False)):
            with self.subTest(version=version), \
                    patch.object(build_inputs.sys, 'version', selected['python']), \
                    patch.object(build_inputs.subprocess, 'run', return_value=subprocess.CompletedProcess(
                        [], 0, '\nGradle ' + version + '\n', '')):
                if accepted:
                    build_inputs.check_tools(('gradle',))
                else:
                    with self.assertRaisesRegex(ValueError, 'Active Gradle'):
                        build_inputs.check_tools(('gradle',))

    def test_gradle_retries_and_verifies_the_official_distribution(self):
        version = build_inputs.tool_versions()['gradle']
        prefix = 'gradle-' + version
        content = io.BytesIO()
        with zipfile.ZipFile(content, 'w') as archive:
            for name in ('bin/gradle', 'bin/gradle.bat', f'lib/gradle-launcher-{version}.jar'):
                archive.writestr(prefix + '/' + name, 'fixture ' + name)
        payload = content.getvalue()
        selected = {'version': version,
                    'url': f'https://services.gradle.org/distributions/gradle-{version}-bin.zip',
                    'sha256': hashlib.sha256(payload).hexdigest()}


        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            path_output = root / 'path'
            with patch.object(build_inputs, 'component', return_value=selected), \
                    patch.dict(os.environ, {'GITHUB_PATH': str(path_output)}), \
                    patch.object(build, 'opener') as http, \
                    patch.object(build.time, 'sleep'):
                http.return_value.open.side_effect = [OSError('HTTP 504'), OSError('HTTP 502'),
                                                       io.BytesIO(payload)]
                result = build_inputs.prepare_gradle(root / 'tools')
            self.assertEqual(http.return_value.open.call_count, 3)
            self.assertEqual(path_output.read_text().splitlines(), [str(result / 'bin')])
            self.assertTrue(os.access(result / 'bin/gradle', os.X_OK))
            self.assertEqual((result / 'bin/gradle.bat').read_text(), 'fixture bin/gradle.bat')
            self.assertFalse(any((root / 'tools').glob('.gradle-*')))

    def test_jdk_installs_only_the_approved_release_file(self):
        version = build_inputs.tool_versions()['java']
        name = 'jdk-' + version
        release = ('https://github.com/adoptium/temurin{}-binaries/releases/download/jdk-{}/jdk.tar.gz'
                   .format(version.split('.')[0], version.replace('+', '%2B')))
        for scenario in ('valid', 'checksum', 'parent', 'missing-compiler', 'other-url', 'other-version', 'no-checksum'):
            content = io.BytesIO()
            with tarfile.open(fileobj=content, mode='w:gz') as archive:
                member = {'parent': name + '/../../outside', 'missing-compiler': name + '/bin/java'}
                entry = tarfile.TarInfo(member.get(scenario, name + '/bin/javac'))
                entry.size, entry.mode = 7, 0o755
                archive.addfile(entry, io.BytesIO(b'fixture'))
            payload = content.getvalue()
            digest = {'checksum': '0' * 64, 'no-checksum': ''}.get(scenario, hashlib.sha256(payload).hexdigest())
            approved = build_inputs.approved()
            approved['upstream']['java'] = {
                'version': '17.0.21+9' if scenario == 'other-version' else version,
                'architectures': {'linux-x64': {
                    'url': 'https://example.com/jdk.tar.gz' if scenario == 'other-url' else release,
                    'sha256': digest}}}

            def save(url, target, **kwargs):
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(payload)

            with self.subTest(scenario=scenario), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                outputs = {'GITHUB_PATH': str(root / 'path'), 'GITHUB_ENV': str(root / 'env')}
                with patch.object(build_inputs, 'approved', return_value=approved), \
                        patch.object(build_inputs, 'host_system', return_value='linux'), \
                        patch.object(build_inputs, 'host_arch', return_value='x64'), \
                        patch.object(build_inputs, 'download', side_effect=save) as download, \
                        patch.dict(os.environ, outputs):
                    if scenario == 'valid':
                        result = build_inputs.prepare_java(root / 'tools')
                        self.assertTrue(os.access(result / 'bin/javac', os.X_OK))
                        self.assertEqual((root / 'path').read_text(), f'{result}/bin\n')
                        self.assertEqual((root / 'env').read_text(), f'JAVA_HOME={result}\n')
                        continue
                    with self.assertRaises((ValueError, tarfile.TarError)):
                        build_inputs.prepare_java(root / 'tools')
                self.assertEqual(download.called, scenario in ('checksum', 'parent', 'missing-compiler'))
                self.assertFalse((root / 'path').exists() or (root / 'env').exists())
                self.assertFalse((root / 'outside').exists() or (root / 'tools' / name).exists())

    def test_workflows_do_not_depend_on_the_jdk_vendor_api(self):
        for workflow in (build.ROOT / '.github/workflows').glob('*.yml'):
            self.assertNotIn('actions/setup-java', workflow.read_text(), workflow.name)

    def test_gradle_rejects_unapproved_identity_before_downloading(self):
        selected = build_inputs.approved()['upstream']['gradle']
        for changed in ({'version': '9.6.0'}, {'sha256': ''},
                        {'url': 'https://example.com/gradle.zip'}):
            with self.subTest(changed=changed), \
                    patch.object(build_inputs, 'component', return_value={**selected, **changed}), \
                    patch.object(build_inputs, 'download') as download:
                with self.assertRaisesRegex(ValueError, 'approved identity'):
                    build_inputs.prepare_gradle(Path('/unused'))
                download.assert_not_called()

    def test_gradle_rejects_corrupt_or_unsafe_archives_without_exposing_tools(self):
        version = build_inputs.tool_versions()['gradle']
        prefix = 'gradle-' + version
        for scenario in ('checksum', 'parent', 'absolute', 'symlink', 'missing-launcher'):
            content = io.BytesIO()
            with zipfile.ZipFile(content, 'w') as archive:
                archive.writestr(prefix + '/bin/gradle', 'fixture launcher')
                if scenario == 'parent':
                    archive.writestr(prefix + '/../outside', 'invalid')
                elif scenario == 'absolute':
                    archive.writestr('/' + prefix + '/outside', 'invalid')
                elif scenario == 'symlink':
                    member = zipfile.ZipInfo(prefix + '/link')
                    member.create_system = 3
                    member.external_attr = 0o120777 << 16
                    archive.writestr(member, '../../outside')
            payload = content.getvalue()
            selected = {'version': version,
                        'url': f'https://services.gradle.org/distributions/gradle-{version}-bin.zip',
                        'sha256': '0' * 64 if scenario == 'checksum' else hashlib.sha256(payload).hexdigest()}

            def save(url, target, **kwargs):
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(payload)

            with self.subTest(scenario=scenario), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                with patch.object(build_inputs, 'component', return_value=selected), \
                        patch.object(build_inputs, 'download', side_effect=save), \
                        patch.dict(os.environ, {'GITHUB_PATH': str(root / 'path')}):
                    with self.assertRaises(ValueError):
                        build_inputs.prepare_gradle(root / 'tools')
                self.assertFalse((root / 'path').exists())
                self.assertFalse((root / 'outside').exists())
                self.assertFalse((root / 'tools' / prefix).exists())
                self.assertFalse(any((root / 'tools').glob('.gradle-*')))

    def test_dependency_refresh_does_not_export_partial_lockfiles_after_resolution_failure(self):
        with tempfile.TemporaryDirectory() as temporary, \
                patch.dict(os.environ, {'GITHUB_ACTIONS': 'true', 'GITHUB_EVENT_NAME': 'workflow_dispatch'}), \
                patch.object(build_inputs.subprocess, 'run', side_effect=subprocess.CalledProcessError(1, 'cargo')):
            output = Path(temporary) / 'updates'
            with self.assertRaises(subprocess.CalledProcessError):
                build_inputs.refresh(output)
            self.assertFalse(output.exists())

    def test_dependency_refresh_sets_approved_go_version_before_resolving_modules(self):
        with tempfile.TemporaryDirectory() as temporary, \
                patch.dict(os.environ, {'GITHUB_ACTIONS': 'true', 'GITHUB_EVENT_NAME': 'workflow_dispatch'}), \
                patch.object(build_inputs.subprocess, 'run') as execute, \
                patch.object(build_inputs, 'constraints', return_value={}), \
                patch.object(build_inputs, 'current_commit', return_value='current'):
            build_inputs.refresh(Path(temporary))
        self.assertEqual([call.args[0] for call in execute.call_args_list], [
            ['cargo', 'update'], ['go', 'mod', 'edit', '-go=' + build_inputs.tool_versions()['go']],
            ['go', 'get', '-u', './...'], ['go', 'mod', 'tidy'],
        ])

    def test_resolve_uses_repository_dependencies_and_approved_tools_without_updating(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            files = {name: b'approved source' for name in build_inputs.FILES}
            files['Cargo.lock'] = b'[[package]]\nname="example"\nversion="1.0.0"\n'
            for name, content in files.items():
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(content)
            snapshot = root / 'snapshot'
            snapshot.mkdir()
            (snapshot / 'inputs.json').write_text('{"upstream":{"gradle":{"version":"99.0.0"}}}')
            with patch.object(build_inputs, 'ROOT', root), \
                    patch.object(build_inputs, 'original', side_effect=files.__getitem__), \
                    patch.object(build_inputs, 'constraints', return_value={}), \
                    patch.object(build_inputs, 'current_commit', return_value='current'), \
                    patch.object(build_inputs, 'approved', return_value={'upstream': {'gradle': {'version': '9.8.2'}}}), \
                    patch.object(build_inputs, 'read_json', side_effect=AssertionError('unexpected network update')), \
                    patch.object(build_inputs.subprocess, 'run', side_effect=AssertionError('unexpected resolver')), \
                    patch.object(build_inputs, 'resolve_latest_geo',
                                 return_value=({'tag_name': 'latest', 'resolution': 'latest'}, {})), \
                    patch.object(build_inputs, 'report'):
                build_inputs.resolve(snapshot)
                value = json.loads((snapshot / 'inputs.json').read_text())
                self.assertEqual(value['upstream']['gradle']['version'], '9.8.2')
                self.assertEqual(value['files'], {name: hashlib.sha256(content).hexdigest() for name, content in files.items()})
                self.assertTrue(all((root / name).read_bytes() == content for name, content in files.items()))
                (root / 'Cargo.lock').write_text('unapproved update')
                with self.assertRaisesRegex(ValueError, 'approved repository'):
                    build_inputs.resolve(snapshot)

    def test_latest_geo_uses_official_asset_id_and_requires_complete_metadata(self):
        payload = b'geo'
        checksum = hashlib.sha256(payload).hexdigest()
        assets = [{'id': number, 'name': name, 'size': len(payload), 'digest': 'sha256:' + checksum,
                   'url': build_inputs.GEO_ASSET + str(number), 'state': 'uploaded',
                   'browser_download_url': 'https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/' + name}
                  for number, name in enumerate(build_inputs.GEO, 1)]
        release = {'tag_name': 'latest', 'draft': False, 'prerelease': False,
                   'published_at': '2026-11-15T00:00:00Z', 'assets': assets}
        with patch.object(build_inputs, 'read_json', return_value=release) as read:
            latest = build_inputs.latest_geo_release()
        read.assert_called_once_with(build_inputs.GEO_RELEASE, '')
        self.assertEqual(latest['resolution'], 'latest')
        for asset in latest['assets']:
            self.assertEqual(asset['browser_download_url'], build_inputs.GEO_ASSET + str(asset['id']))
        for changes in ({'assets': assets[:-1]}, {'assets': assets + [assets[0]]},
                        {'draft': True}, {'tag_name': 'old'},
                        {'assets': [{**assets[0], 'url': 'https://example.com/file'}, *assets[1:]]},
                        {'assets': [{**assets[0], 'digest': 'sha256:bad'}, *assets[1:]]}):
            with self.subTest(changes=changes), \
                    patch.object(build_inputs, 'read_json', return_value={**release, **changes}), \
                    self.assertRaises(ValueError):
                build_inputs.latest_geo_release()

    def test_geo_refetches_metadata_when_release_or_asset_is_missing(self):
        first = {'tag_name': 'latest', 'published_at': 'first', 'assets': []}
        second = {'tag_name': 'latest', 'published_at': 'second', 'assets': []}
        missing = urllib.error.HTTPError('https://api.github.com/', 404, 'gone', {}, None)
        forbidden = urllib.error.HTTPError('https://api.github.com/', 403, 'forbidden', {}, None)
        with patch.object(build_inputs, 'latest_geo_release', side_effect=[first, second]) as metadata, \
                patch.object(build_inputs, 'freeze_geo', side_effect=[missing, {'resources/GeoIP.dat': 'ok'}]) as freeze, \
                patch.object(build_inputs.time, 'sleep'):
            selected, resources = build_inputs.resolve_latest_geo(Path('/unused'))
        self.assertEqual(selected, second)
        self.assertEqual(resources, {'resources/GeoIP.dat': 'ok'})
        self.assertEqual(metadata.call_count, 2)
        self.assertEqual(freeze.call_args_list[-1].args[1], {'geo': second})
        with patch.object(build_inputs, 'latest_geo_release', side_effect=[missing] * 3 + [second]) as metadata, \
                patch.object(build_inputs, 'freeze_geo', return_value={}) as freeze, \
                patch.object(build_inputs.time, 'sleep') as sleep:
            self.assertEqual(build_inputs.resolve_latest_geo(Path('/unused')), (second, {}))
        self.assertEqual(metadata.call_count, 4)
        freeze.assert_called_once_with(Path('/unused'), {'geo': second})
        self.assertEqual([invocation.args[0] for invocation in sleep.call_args_list], [1, 2, 4])
        with patch.object(build_inputs, 'latest_geo_release', side_effect=missing) as metadata, \
                patch.object(build_inputs.time, 'sleep') as sleep, \
                self.assertRaises(urllib.error.HTTPError):
            build_inputs.resolve_latest_geo(Path('/unused'))
        self.assertEqual(metadata.call_count, 5)
        self.assertEqual([invocation.args[0] for invocation in sleep.call_args_list], [1, 2, 4, 8])
        with patch.object(build_inputs, 'latest_geo_release', return_value=first) as metadata, \
                patch.object(build_inputs, 'freeze_geo', side_effect=forbidden), \
                patch.object(build_inputs.time, 'sleep') as sleep, \
                self.assertRaises(urllib.error.HTTPError):
            build_inputs.resolve_latest_geo(Path('/unused'))
        metadata.assert_called_once()
        sleep.assert_not_called()

    def test_geo_snapshot_reuses_verified_bytes_without_network_access(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            payload = b'frozen official database'
            checksum = hashlib.sha256(payload).hexdigest()
            upstream = {'geo': {'assets': [
                {'name': name, 'size': len(payload), 'digest': 'sha256:' + checksum,
                 'browser_download_url': 'https://github.com/example/geo/' + name}
                for name in build_inputs.GEO]}}
            with patch.object(build_inputs, 'download_asset') as download:
                def save(asset, path):
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_bytes(payload)
                download.side_effect = save
                resources = build_inputs.freeze_geo(root, upstream)
            value = {'upstream': upstream, 'resources': resources}
            with patch.object(build_inputs, 'download_asset', side_effect=AssertionError('unexpected download')):
                self.assertEqual(set(build_inputs.verify_geo_snapshot(value, root)), set(build_inputs.GEO))
                damaged = root / 'resources/GeoIP.dat'
                damaged.write_bytes(b'x' * len(payload))
                with self.assertRaisesRegex(ValueError, 'checksum or size'):
                    build_inputs.verify_geo_snapshot(value, root)
                damaged.unlink()
                with self.assertRaisesRegex(ValueError, 'checksum or size'):
                    build_inputs.verify_geo_snapshot(value, root)
                with self.assertRaisesRegex(ValueError, 'inventory'):
                    build_inputs.verify_geo_snapshot({**value, 'resources': {}}, root)

    def test_geo_snapshot_rejects_incomplete_assets_and_wrong_download_size(self):
        payload = b'frozen official database'
        checksum = hashlib.sha256(payload).hexdigest()
        assets = [{'name': name, 'size': len(payload), 'digest': 'sha256:' + checksum}
                  for name in build_inputs.GEO]
        with self.assertRaisesRegex(ValueError, 'incomplete'):
            build_inputs.geo_assets({'geo': {'assets': assets[:-1]}})
        with tempfile.TemporaryDirectory() as temporary, \
                patch.object(build_inputs, 'download_asset') as download:
            def save(asset, path):
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(payload)
            download.side_effect = save
            assets[0]['size'] += 1
            with self.assertRaisesRegex(ValueError, 'checksum or size'):
                build_inputs.freeze_geo(Path(temporary), {'geo': {'assets': assets}})

    def test_apply_verifies_geo_before_replacing_source_files(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            snapshot = root / 'snapshot'
            payload = b'verified geo'
            checksum = hashlib.sha256(payload).hexdigest()
            upstream = {'geo': {'assets': [
                {'name': name, 'size': len(payload), 'digest': 'sha256:' + checksum}
                for name in build_inputs.GEO]}}
            resources = {}
            for name in build_inputs.GEO.values():
                path = snapshot / 'resources' / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(payload)
                resources['resources/' + name] = checksum
            sources = {name: b'approved source' for name in build_inputs.FILES}
            for name, content in sources.items():
                path = snapshot / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(content)
                target = root / name
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(b'unchanged local source')
            files = {name: hashlib.sha256(content).hexdigest() for name, content in sources.items()}
            value = {'schema': 1, 'commit': 'current', 'constraints': {}, 'files': files,
                     'baseline': files, 'upstream': upstream, 'resources': resources}
            build.write_json(snapshot / 'inputs.json', value)
            damaged = snapshot / 'resources/GeoIP.dat'
            damaged.write_bytes(b'x' * len(payload))
            with patch.object(build_inputs, 'ROOT', root), \
                    patch.object(build_inputs, 'current_commit', return_value='current'), \
                    patch.object(build_inputs, 'constraints', return_value={}), \
                    patch.object(build_inputs, 'original', side_effect=sources.__getitem__):
                with self.assertRaisesRegex(ValueError, 'checksum or size'):
                    build_inputs.apply(snapshot)
                self.assertEqual((root / 'Cargo.lock').read_bytes(), b'unchanged local source')
                damaged.write_bytes(payload)
                build_inputs.apply(snapshot)
                self.assertEqual((root / 'Cargo.lock').read_bytes(), sources['Cargo.lock'])
                for name in build_inputs.GEO.values():
                    self.assertEqual((root / 'bundle/resources' / name).read_bytes(), payload)

    def test_version_bootstrap_does_not_require_python_311_modules(self):
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / 'versions'
            script = build.ROOT / 'scripts/build_inputs.py'
            program = '''
import builtins, runpy, sys
from pathlib import Path
original_import = builtins.__import__
def bootstrap_import(name, *args, **kwargs):
    if name == 'tomllib':
        raise ModuleNotFoundError('unavailable before Python setup')
    return original_import(name, *args, **kwargs)
builtins.__import__ = bootstrap_import
script = Path(sys.argv[1])
sys.path.insert(0, str(script.parent))
sys.argv = [str(script), 'versions']
runpy.run_path(str(script), run_name='__main__')
'''
            environment = {**os.environ, 'GITHUB_OUTPUT': str(output),
                           'GITHUB_ENV': str(Path(temporary) / 'environment')}
            subprocess.run([sys.executable, '-c', program, str(script)], env=environment,
                           check=True, capture_output=True, text=True)
            self.assertIn('python=', output.read_text())

    def test_python_baseline_and_audit_are_specific_to_target_platforms(self):
        import dependency_audit

        for system, arch, expected in (('linux', 'arm64', '3.15.3'), ('windows', 'x64', '3.15.3'),
                                       ('windows', 'arm64', '3.15.3'), ('macos', 'arm64', '3.15.3')):
            with self.subTest(system=system, arch=arch), \
                    patch.object(build_inputs, 'host_system', return_value=system), \
                    patch.object(build_inputs, 'host_arch', return_value=arch):
                self.assertEqual(build_inputs.tool_versions()['python'], expected)
        releases = [
            {'version': '3.11.9', 'stable': True, 'files': [{'platform': 'win32', 'arch': 'x64'}]},
            {'version': '3.11.18', 'stable': True, 'files': [
                {'platform': 'linux', 'arch': 'x64'}, {'platform': 'linux', 'arch': 'arm64'}]},
            {'version': '3.15.2', 'stable': True, 'files': [
                {'platform': 'linux', 'arch': 'x64'}, {'platform': 'linux', 'arch': 'arm64'}]},
        ]
        with patch.object(dependency_audit, 'metadata', return_value=releases):
            self.assertEqual(dependency_audit.tool_candidate('python_windows', '3.11.9')[0], '3.11.9')
            self.assertEqual(dependency_audit.tool_candidate('python', '3.11.18')[0], '3.15.2')

    def test_java_audit_follows_the_latest_supported_lts(self):
        import dependency_audit

        with patch.object(dependency_audit, 'metadata', side_effect=[
                {'available_lts_releases': [8, 11, 17, 21, 25]},
                [{'version': {'semver': '25.0.5+8.0.LTS', 'build': 8}}],
        ]) as fetch:
            self.assertEqual(dependency_audit.tool_candidate('java', '17.0.21+9')[0], '25.0.5+8')
        self.assertIn('/latest/25/', fetch.call_args.args[0])

    def test_android_image_audit_checks_revisions_and_ignores_preview_and_other_variants(self):
        import dependency_audit

        content = b'''<sdk>
<remotePackage path="system-images;android-35;google_apis;x86_64"><revision><major>99</major></revision></remotePackage>
<remotePackage path="system-images;android-36;google_apis;x86_64"><revision><major>8</major></revision></remotePackage>
<remotePackage path="system-images;android-37;google_apis;x86_64"><revision><major>1</major></revision><channelRef ref="channel-1"/></remotePackage>
<remotePackage path="system-images;android-38;google_apis;arm64-v8a"><revision><major>1</major></revision></remotePackage>
<remotePackage path="system-images;android-36-ext19;google_apis;x86_64"><revision><major>9</major></revision></remotePackage>
</sdk>'''
        with patch.object(dependency_audit, 'metadata', return_value=content):
            self.assertEqual(dependency_audit.android_candidate('system-image', '36-r7')[0], '36-r8')
        with patch.object(dependency_audit, 'metadata', return_value=content.replace(b'channel-1', b'channel-0')):
            self.assertEqual(dependency_audit.android_candidate('system-image', '36-r7')[0], '37-r1')
        legacy=content.replace(b'android-35',b'android-31')
        with patch.object(dependency_audit, 'metadata', return_value=legacy):
            self.assertEqual(dependency_audit.android_candidate('system-image-legacy','31-r14')[0],'31-r99')

    def test_emulator_boot_recovers_a_timed_out_probe_but_still_requires_ready_property(self):
        with tempfile.TemporaryDirectory() as temporary:
            report=Path(temporary)
            process=MagicMock()
            process.poll.return_value=None
            responses=[
                subprocess.TimeoutExpired(['adb','shell','getprop','sys.boot_completed'],10),
                subprocess.CompletedProcess([],1,'','device offline'),
                subprocess.CompletedProcess([],0,'0\n',''),
                subprocess.CompletedProcess([],0,'1\n',''),
            ]
            with patch.object(android_build.subprocess,'run',side_effect=responses) as invoke, \
                    patch.object(android_build.time,'sleep'):
                android_build.wait_emulator_boot(process,{'ANDROID_USER_HOME':'fixture'},report)
            status=json.loads((report/'boot-status.json').read_text())
            self.assertTrue(status['complete'])
            self.assertEqual([entry['state'] for entry in status['probes']],
                             ['adb_timeout','not_ready','not_ready','ready'])
            self.assertEqual(invoke.call_count,4)
            self.assertTrue(all(call.kwargs['timeout']<=10 for call in invoke.call_args_list))
            self.assertEqual(invoke.call_args.kwargs['env'],{'ANDROID_USER_HOME':'fixture'})

    def test_emulator_boot_probe_timeouts_cannot_extend_the_overall_deadline(self):
        with tempfile.TemporaryDirectory() as temporary:
            report=Path(temporary)
            process=MagicMock()
            process.poll.return_value=None
            clock=[0.0]
            def invoke(command,**kwargs):
                clock[0]+=kwargs['timeout']
                raise subprocess.TimeoutExpired(command,kwargs['timeout'])
            def sleep(seconds):
                clock[0]+=seconds
            with patch.object(android_build.subprocess,'run',side_effect=invoke) as command, \
                    patch.object(android_build.time,'monotonic',side_effect=lambda:clock[0]), \
                    patch.object(android_build.time,'sleep',side_effect=sleep):
                with self.assertRaisesRegex(RuntimeError,'did not finish booting'):
                    android_build.wait_emulator_boot(process,{},report,timeout=14)
            status=json.loads((report/'boot-status.json').read_text())
            self.assertFalse(status['complete'])
            self.assertEqual(status['elapsed_seconds'],14)
            self.assertEqual([entry.kwargs['timeout'] for entry in command.call_args_list],[10,2])
            self.assertEqual([entry['state'] for entry in status['probes']],['adb_timeout']*2)

    def test_emulator_exit_during_boot_fails_before_any_adb_probe(self):
        with tempfile.TemporaryDirectory() as temporary:
            report=Path(temporary)
            (report/'emulator.txt').write_text('emulator fixture exited')
            process=MagicMock()
            process.poll.return_value=7
            with patch.object(android_build.subprocess,'run') as invoke:
                with self.assertRaisesRegex(RuntimeError,'emulator fixture exited'):
                    android_build.wait_emulator_boot(process,{},report)
            invoke.assert_not_called()
            status=json.loads((report/'boot-status.json').read_text())
            self.assertFalse(status['complete'])
            self.assertEqual(status['probes'],[])

    def test_emulator_storage_accounts_for_the_effective_userdata_floor(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            avd = root/'device.avd'
            avd.mkdir()
            config = avd/'config.ini'
            config.write_text('hw.device.name=pixel_6\n'
                              'disk.dataPartition.size=10G\n'
                              '  disk.dataPartition.size = 12G\n'
                              'hw.ramSize=4096\n')
            free = 10 * 1024**3
            with patch.object(android_build.shutil, 'disk_usage',
                              return_value=MagicMock(free=free)):
                android_build.configure_emulator_storage(avd, root/'report')
                android_build.configure_emulator_storage(avd, root/'report')
            self.assertEqual(config.read_text(), 'hw.device.name=pixel_6\nhw.ramSize=4096\n'
                             'disk.dataPartition.size=6144M\n')
            report = json.loads((root/'report/storage.json').read_text())
            self.assertEqual(report['free_bytes'], free)
            self.assertEqual(report['userdata_mib'], 6144)
            self.assertGreater(report['required_free_bytes'], 7 * 1024**3)
            self.assertLess(report['required_free_bytes'], free)
            self.assertEqual(report['removed_host_tools'], [])

    def test_emulator_storage_reports_insufficient_space_before_changing_the_device(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            config = root/'config.ini'
            config.write_text('disk.dataPartition.size=10G\n')
            with patch.dict(os.environ, {'GITHUB_ACTIONS': ''}), \
                 patch.object(android_build, 'run') as invoke, \
                 patch.object(android_build.shutil, 'disk_usage',
                              return_value=MagicMock(free=3 * 1024**3)):
                with self.assertRaisesRegex(RuntimeError, 'available: 3.00 GiB'):
                    android_build.configure_emulator_storage(root, root/'report')
            self.assertEqual(config.read_text(), 'disk.dataPartition.size=10G\n')
            report = json.loads((root/'report/storage.json').read_text())
            self.assertEqual(report['free_bytes'], 3 * 1024**3)
            invoke.assert_not_called()

    def test_emulator_storage_reclaims_only_unused_tools_on_hosted_linux(self):
        for environment, system in (('github-hosted', 'Linux'),
                                    ('self-hosted', 'Linux'),
                                    ('github-hosted', 'Windows')):
            with self.subTest(environment=environment, system=system), \
                 tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                config = root/'config.ini'
                config.write_text('disk.dataPartition.size=10G\n')
                free_before = 5255 * 1024**2
                hosted_linux = environment == 'github-hosted' and system == 'Linux'
                with patch.dict(os.environ, {'GITHUB_ACTIONS': 'true',
                                             'RUNNER_ENVIRONMENT': environment,
                                             'RUNNER_OS': system}), \
                     patch.object(android_build, 'run') as invoke, \
                     patch.object(android_build.shutil, 'disk_usage', side_effect=[
                         MagicMock(free=free_before), MagicMock(free=15 * 1024**3),
                     ]):
                    if hosted_linux:
                        android_build.configure_emulator_storage(root, root/'report')
                        invoke.assert_called_once_with(
                            ['sudo', '-n', 'rm', '-rf', '--', '/usr/share/dotnet'], timeout=120)
                    else:
                        with self.assertRaisesRegex(RuntimeError, 'available: 5.13 GiB'):
                            android_build.configure_emulator_storage(root, root/'report')
                        invoke.assert_not_called()
                        self.assertEqual(config.read_text(), 'disk.dataPartition.size=10G\n')
                report = json.loads((root/'report/storage.json').read_text())
                self.assertEqual(report['free_bytes_before'], free_before)
                self.assertEqual(report['free_bytes'],
                                 15 * 1024**3 if hosted_linux else free_before)
                self.assertEqual(report['removed_host_tools'],
                                 ['/usr/share/dotnet'] if hosted_linux else [])

    def test_emulator_storage_rechecks_capacity_after_reclaiming_host_tools(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            config = root/'config.ini'
            config.write_text('disk.dataPartition.size=10G\n')
            with patch.dict(os.environ, {'GITHUB_ACTIONS': 'true',
                                         'RUNNER_ENVIRONMENT': 'github-hosted',
                                         'RUNNER_OS': 'Linux'}), \
                 patch.object(android_build, 'run'), \
                 patch.object(android_build.shutil, 'disk_usage', side_effect=[
                     MagicMock(free=5 * 1024**3), MagicMock(free=6 * 1024**3),
                 ]):
                with self.assertRaisesRegex(RuntimeError, 'available: 6.00 GiB'):
                    android_build.configure_emulator_storage(root, root/'report')
            self.assertEqual(config.read_text(), 'disk.dataPartition.size=10G\n')
            report = json.loads((root/'report/storage.json').read_text())
            self.assertEqual(report['free_bytes'], 6 * 1024**3)

    def test_preview_installs_apk_inspection_tools_before_starting_the_emulator(self):
        versions = build_inputs.android_versions()
        image, revision, _ = android_build.emulator_image(api=31)
        regular = android_build.emulator_sdk_packages(image, revision)
        preview = android_build.emulator_sdk_packages(image, revision, preview=True)
        self.assertEqual(preview, regular + ['build-tools;' + versions['build_tools']])
        self.assertIn('platform-tools@' + versions['platform_tools'], preview)

    def test_archived_linux_emulator_verifies_the_runtime_outside_the_sdk(self):
        version = '37.2.13'
        versions = dict(build_inputs.android_versions(), emulator=version)
        url, digest = android_build.LINUX_X64_EMULATOR_ARCHIVES[version]
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            sdk = root/'sdk'
            device_root = root/'device'
            device_root.mkdir()
            image, revision, source_revision = android_build.emulator_image(api=31)
            installed = sdk/image.replace(';', '/')
            installed.mkdir(parents=True)
            (installed/'source.properties').write_text('Pkg.Revision='+source_revision)

            def unpack(command, **kwargs):
                self.assertEqual(command[:2], ['unzip', '-q'])
                self.assertEqual(command[3], '-d')
                emulator = command[-1]/'emulator'
                emulator.mkdir()
                (emulator/'source.properties').write_text('Pkg.Revision='+version)
                (emulator/'emulator').touch()

            with patch.dict(os.environ, {'ANDROID_HOME': str(sdk)}), \
                    patch.object(android_build.sys, 'platform', 'linux'), \
                    patch.object(android_build, 'host_arch', return_value='x64'), \
                    patch.object(android_build, 'android_versions', return_value=versions), \
                    patch.object(android_build, 'install_sdk_packages') as install, \
                    patch.object(android_build, 'download') as download, \
                    patch.object(android_build, 'run', side_effect=unpack):
                binary, actual_image = android_build.prepare_emulator(sdk, sdk/'bin', device_root, api=31)
            self.assertEqual(actual_image, image)
            self.assertTrue(binary.is_file())
            self.assertTrue(binary.is_relative_to(device_root))
            self.assertFalse((sdk/'emulator').exists())
            sdk_emulator = sdk/'emulator'
            with android_build.sdk_emulator_for_avd(sdk, binary):
                self.assertTrue((sdk_emulator/'emulator').samefile(binary))
                metadata = (sdk_emulator/'package.xml').read_text()
                self.assertIn('<localPackage path="emulator"', metadata)
                self.assertIn('<major>37</major><minor>2</minor><micro>13</micro>', metadata)
            self.assertFalse(sdk_emulator.is_symlink())
            sdk_emulator.mkdir()
            (sdk_emulator/'source.properties').write_text('Pkg.Revision=99.0.0')
            with self.assertRaisesRegex(RuntimeError, 'AVD creation failed'):
                with android_build.sdk_emulator_for_avd(sdk, binary):
                    self.assertTrue((sdk_emulator/'emulator').samefile(binary))
                    raise RuntimeError('AVD creation failed')
            self.assertFalse(sdk_emulator.is_symlink())
            self.assertEqual((sdk_emulator/'source.properties').read_text(), 'Pkg.Revision=99.0.0')
            packages = install.call_args.args[0]
            self.assertFalse(any(str(package).startswith('emulator@') for package in packages))
            self.assertIn(image.replace(';', '/')+'@'+revision, packages)
            self.assertIn('build-tools/'+versions['build_tools'], packages)
            self.assertEqual(download.call_args.args[0], url)
            self.assertEqual(download.call_args.kwargs['digest'], digest)

    def test_emulator_rejects_revisions_that_differ_from_the_cache_identity(self):
        versions = build_inputs.android_versions()
        with tempfile.TemporaryDirectory() as temporary:
            sdk = Path(temporary)
            roots = (sdk/'emulator', sdk/versions['system_image'].replace(';', '/'))
            for root, revision in zip(roots, (versions['emulator'], versions['system_image_revision'])):
                root.mkdir(parents=True)
                (root/'source.properties').write_text('Pkg.Revision = ' + revision + '\n')
            android_build.verify_emulator_versions(sdk)
            for root in roots:
                properties = root/'source.properties'
                original = properties.read_text()
                for revision in ('999', 'preview', original.split('=')[1].strip() + '0'):
                    properties.write_text('Pkg.Revision = ' + revision + '\n')
                    with self.assertRaisesRegex(ValueError, 'revision differs'):
                        android_build.verify_emulator_versions(sdk)
                properties.write_text(original)
            legacy=sdk/versions['legacy_system_image'].replace(';','/')
            legacy.mkdir(parents=True)
            source_revision=versions['legacy_system_image_source_revision']
            self.assertNotEqual(source_revision,versions['legacy_system_image_revision'])
            (legacy/'source.properties').write_text('Pkg.Revision = '+source_revision+'\n')
            android_build.verify_emulator_versions(sdk,legacy=True)
            for invalid in ('999',versions['legacy_system_image_revision']):
                (legacy/'source.properties').write_text('Pkg.Revision = '+invalid+'\n')
                with self.assertRaisesRegex(ValueError,'revision differs'):
                    android_build.verify_emulator_versions(sdk,legacy=True)

    def test_historical_android_probe_images_keep_archive_and_embedded_identity_separate(self):
        for api in (26,27,28,29,30,31,32,33,34,35,36):
            with self.subTest(api=api), tempfile.TemporaryDirectory() as temporary:
                sdk=Path(temporary)
                image,archive_revision,source_revision=android_build.emulator_image(api=api)
                tag = 'default' if api == 27 else 'google_apis'
                self.assertEqual(image,f'system-images;android-{api};{tag};x86_64')
                self.assertTrue(archive_revision.isdigit())
                emulator=sdk/'emulator'
                emulator.mkdir()
                (emulator/'source.properties').write_text('Pkg.Revision='+build_inputs.android_versions()['emulator']+'\n')
                installed=sdk/image.replace(';','/')
                installed.mkdir(parents=True)
                (installed/'source.properties').write_text('Pkg.Revision='+source_revision+'\n')
                android_build.verify_emulator_versions(sdk,api=api)
                if archive_revision!=source_revision:
                    (installed/'source.properties').write_text('Pkg.Revision='+archive_revision+'\n')
                    with self.assertRaisesRegex(ValueError,'revision differs'):
                        android_build.verify_emulator_versions(sdk,api=api)
        with self.assertRaisesRegex(ValueError,'No approved'):
            android_build.emulator_image(api=25)

    def test_ime_export_retries_permission_failure_only_on_a_debuggable_emulator(self):
        for name in ('ime-report', 'application-preview'):
            with self.subTest(name=name), tempfile.TemporaryDirectory() as temporary:
                self.verify_device_report_export(Path(temporary), name)

    def verify_device_report_export(self, report, name):
        commands=[]
        uid='2000'
        def invoke(command, **kwargs):
            nonlocal uid
            commands.append(command[1:])
            if command[1]=='root':
                uid='0'
            if command[1]=='unroot':
                uid='2000'
            if command[1]=='pull':
                if commands.count(command[1:])==1:
                    return subprocess.CompletedProcess(command,1,'','Permission denied')
                (report/name/'name.png').write_bytes(b'screenshot')
            value=uid+'\n' if command[1:]==['shell','id','-u'] else '1\n' if command[1]=='shell' else ''
            return subprocess.CompletedProcess(command,0,value,'')
        with patch.object(android_build.subprocess,'run',side_effect=invoke):
            android_build.pull_device_report('/sdcard/'+name,report,required=True,name=name)
        self.assertIn(['root'],commands)
        self.assertIn(['unroot'],commands)
        self.assertIn(['wait-for-device'],commands)
        self.assertEqual(sum(command[0]=='pull' for command in commands),2)
        self.assertEqual(commands[-1],['shell','id','-u'])
        self.assertEqual(uid,'2000')
        pull_log = name.removesuffix('-report') + '-pull.txt'
        self.assertIn('Permission denied',(report/pull_log).read_text())

    def test_android_report_export_restores_identity_after_root_disconnects_and_copy_failures(self):
        for copy_succeeds, restore_succeeds in ((True,True),(False,True),(True,False)):
            with self.subTest(copy=copy_succeeds,restore=restore_succeeds), \
                    tempfile.TemporaryDirectory() as temporary:
                report=Path(temporary)
                commands=[]
                uid='2000'
                def invoke(command, **kwargs):
                    nonlocal uid
                    arguments=command[1:]
                    commands.append(arguments)
                    if arguments==['root']:
                        uid='0'
                        return subprocess.CompletedProcess(command,255,'','closed')
                    if arguments==['unroot'] and restore_succeeds:
                        uid='2000'
                    if arguments==['shell','id','-u']:
                        return subprocess.CompletedProcess(command,0,uid+'\n','')
                    if arguments[0]=='shell':
                        return subprocess.CompletedProcess(command,0,'1\n','')
                    if arguments[0]=='pull':
                        if uid!='0' or not copy_succeeds:
                            return subprocess.CompletedProcess(command,1,'','Permission denied')
                        (report/'ime-report/name.png').write_bytes(b'capture')
                    return subprocess.CompletedProcess(command,0,'','')
                with patch.object(android_build.subprocess,'run',side_effect=invoke), \
                        patch.object(android_build.time,'sleep'):
                    if copy_succeeds and restore_succeeds:
                        android_build.pull_device_report('/sdcard/report',report,required=True)
                    else:
                        expected='original ADB identity' if not restore_succeeds else 'export failed'
                        with self.assertRaisesRegex(RuntimeError,expected):
                            android_build.pull_device_report('/sdcard/report',report,required=True)
                self.assertIn(['unroot'],commands)
                self.assertEqual(uid,'2000' if restore_succeeds else '0')

    def test_ime_export_does_not_root_a_physical_or_non_debuggable_device(self):
        for values in (('0','1'),('1','0')):
            with self.subTest(properties=values), tempfile.TemporaryDirectory() as temporary:
                report=Path(temporary)
                responses=[subprocess.CompletedProcess([],1,'','Permission denied'),
                           *(subprocess.CompletedProcess([],0,value+'\n','') for value in values)]
                with patch.object(android_build.subprocess,'run',side_effect=responses) as invoke:
                    with self.assertRaisesRegex(RuntimeError,'screenshot export failed'):
                        android_build.pull_device_report('/sdcard/ime-report',report,required=True)
                self.assertNotIn([android_build.ADB,'root'],[call.args[0] for call in invoke.call_args_list])

    def test_ime_export_rejects_successful_empty_reports(self):
        with tempfile.TemporaryDirectory() as temporary:
            report=Path(temporary)
            with patch.object(android_build.subprocess,'run',
                              return_value=subprocess.CompletedProcess([],0,'0 files pulled','')) as invoke:
                with self.assertRaisesRegex(RuntimeError,'screenshot export failed'):
                    android_build.pull_device_report('/sdcard/ime-report',report,required=True)
            self.assertEqual(invoke.call_count,1)

    def test_android_report_export_recovers_offline_transport_without_root(self):
        for available in (False, True):
            with self.subTest(available=available), tempfile.TemporaryDirectory() as temporary:
                report=Path(temporary)
                pulls=0
                def invoke(command, **kwargs):
                    nonlocal pulls
                    if command[1]=='pull':
                        pulls+=1
                        if pulls==1:
                            return subprocess.CompletedProcess(command,1,'','failed to get feature set: device offline')
                        (report/'ime-report/capture.png').write_bytes(b'capture')
                    self.assertNotIn(command[1],('root','unroot'))
                    return subprocess.CompletedProcess(command,0,'','')
                with patch.object(android_build.subprocess,'run',side_effect=invoke), \
                        patch.object(android_build,'record_adb_health'), \
                        patch.object(android_build,'wait_adb_identity',return_value='2000' if available else None):
                    if available:
                        android_build.pull_device_report('/sdcard/report',report,required=True)
                    else:
                        with self.assertRaisesRegex(RuntimeError,'export failed'):
                            android_build.pull_device_report('/sdcard/report',report,required=True)
                self.assertEqual(pulls,2 if available else 1)
                self.assertIn('device offline',(report/'ime-pull.txt').read_text())

    def test_android_report_export_does_not_root_for_missing_reports(self):
        with tempfile.TemporaryDirectory() as temporary:
            report=Path(temporary)
            with patch.object(android_build.subprocess,'run',return_value=subprocess.CompletedProcess(
                    [],1,'','remote object does not exist')) as invoke:
                with self.assertRaisesRegex(RuntimeError,'export failed'):
                    android_build.pull_device_report('/sdcard/missing',report,required=True)
            self.assertEqual(invoke.call_count,1)

    def test_ime_export_can_require_native_control_state_instead_of_subscription_screenshots(self):
        with tempfile.TemporaryDirectory() as temporary:
            report=Path(temporary)
            def invoke(command, **kwargs):
                (report/'ime-report/state.json').write_text('{"editor":"android.widget.EditText"}')
                return subprocess.CompletedProcess(command,0,'1 file pulled','')
            with patch.object(android_build.subprocess,'run',side_effect=invoke):
                android_build.pull_device_report('/sdcard/native-control',report,
                                              required=True,required_pattern='state.json')
            self.assertTrue((report/'ime-report/state.json').is_file())

    def test_diagnostic_export_requires_a_receipt_without_requiring_screenshots(self):
        for complete in (False, True):
            with self.subTest(complete=complete), tempfile.TemporaryDirectory() as temporary:
                report = Path(temporary)
                def invoke(command, **kwargs):
                    destination = report / 'measurement-diagnostics'
                    (destination / 'without-vpn.json').write_text('{}')
                    if complete:
                        (destination / 'result.json').write_text('{"passed":true}')
                    return subprocess.CompletedProcess(command, 0, 'files pulled', '')
                with patch.object(android_build.subprocess, 'run', side_effect=invoke):
                    if complete:
                        android_build.pull_device_report('/sdcard/measurement-diagnostics', report,
                            required=True, required_pattern='result.json', name='measurement-diagnostics')
                    else:
                        with self.assertRaisesRegex(RuntimeError, 'evidence export failed'):
                            android_build.pull_device_report('/sdcard/measurement-diagnostics', report,
                                required=True, required_pattern='result.json', name='measurement-diagnostics')

    def test_android_tun_origin_keeps_the_probe_live_until_controller_verification(self):
        for path, acknowledgement, tunnel in (
                ('/probe', None, False), ('/hold', b'!', False), ('/hold', b'?', False),
                ('/diagnostic-probe?token=ci-only-url-secret', None, True)):
            with self.subTest(path=path, acknowledgement=acknowledgement, tunnel=tunnel):
                server, client = socket.socketpair()
                client.settimeout(1)
                errors = []
                def serve():
                    try:
                        with server:
                            android_build.network_origin_handler()(server, ('127.0.0.1', 0), None)
                    except Exception as error:
                        errors.append(error)
                worker = threading.Thread(target=serve, daemon=True)
                worker.start()
                try:
                    if tunnel:
                        client.sendall(
                            b'CONNECT 198.51.100.1:18081 HTTP/1.1\r\n'
                            b'Host: 198.51.100.1:18081\r\n\r\n'
                        )
                        response = bytearray()
                        while not response.endswith(b'\r\n\r\n'):
                            fragment = client.recv(1)
                            self.assertTrue(fragment, 'Origin rejected the diagnostic proxy tunnel')
                            response.extend(fragment)
                        self.assertTrue(response.startswith(b'HTTP/1.1 200 '))
                    client.sendall(
                        f'GET {path} HTTP/1.1\r\nHost: test\r\nConnection: close\r\nContent-Length: 1\r\n\r\n'.encode()
                    )
                    headers = bytearray()
                    while not headers.endswith(b'\r\n\r\n'):
                        fragment = client.recv(1)
                        self.assertTrue(fragment, 'Origin closed before sending HTTP headers')
                        headers.extend(fragment)
                    self.assertTrue(headers.startswith(b'HTTP/1.1 200 '))
                    expected = b'cor-android-network-ok'
                    body = bytearray()
                    while len(body) < len(expected):
                        fragment = client.recv(len(expected) - len(body))
                        self.assertTrue(fragment, 'Origin truncated the body')
                        body.extend(fragment)
                    self.assertEqual(body, expected)
                    if acknowledgement is not None:
                        self.assertIn(f'Content-Length: {len(expected) + 1}\r\n'.encode(), headers)
                        client.settimeout(0.05)
                        with self.assertRaises(socket.timeout):
                            client.recv(1)
                        client.settimeout(1)
                        client.sendall(acknowledgement)
                        self.assertEqual(client.recv(1), b'\n' if acknowledgement == b'!' else b'')
                    self.assertEqual(client.recv(1), b'')
                finally:
                    client.close()
                    worker.join(2)
                self.assertFalse(worker.is_alive())
                self.assertEqual(errors, [])

    def test_android_diagnostic_origin_keeps_repeated_head_requests_in_one_tunnel(self):
        for tunnel in (False, True):
            with self.subTest(tunnel=tunnel):
                server, client = socket.socketpair()
                client.settimeout(1)
                errors = []
                def serve():
                    try:
                        with server:
                            android_build.network_origin_handler()(server, ('127.0.0.1', 0), None)
                    except Exception as error:
                        errors.append(error)
                worker = threading.Thread(target=serve, daemon=True)
                worker.start()
                reader = client.makefile('rb')
                def headers():
                    response = []
                    while True:
                        header = reader.readline()
                        self.assertTrue(header, 'Origin closed before sending complete HTTP headers')
                        if header == b'\r\n':
                            return response
                        response.append(header)
                try:
                    if tunnel:
                        client.sendall(
                            b'CONNECT 198.51.100.1:18081 HTTP/1.1\r\n'
                            b'Host: 198.51.100.1:18081\r\n\r\n'
                        )
                        self.assertTrue(headers()[0].startswith(b'HTTP/1.1 200 '))
                    for attempt in range(2):
                        client.sendall(
                            b'HEAD /diagnostic-probe?token=ci-only-url-secret HTTP/1.1\r\n'
                            b'Host: test\r\n\r\n'
                        )
                        response = headers()
                        self.assertTrue(response[0].startswith(b'HTTP/1.1 200 '), response[0])
                        self.assertIn(b'Content-Length: 22\r\n', response)
                    client.sendall(
                        b'GET /probe HTTP/1.1\r\nHost: test\r\nConnection: close\r\n\r\n'
                    )
                    self.assertTrue(headers()[0].startswith(b'HTTP/1.1 200 '))
                    self.assertEqual(reader.read(), b'cor-android-network-ok')
                finally:
                    reader.close()
                    client.close()
                    worker.join(2)
                self.assertFalse(worker.is_alive())
                self.assertEqual(errors, [])

    def test_android_network_runs_exclude_keyboard_without_hiding_failures(self):
        candidate_cases=('localProxyAndRealTunCarryTrafficAndDisconnectCleanly',
                         'applicationRoutingPersistsAndKeepsOtherAppsOnline',
                         'quickTileRestoresColdCoreWithoutOpeningTheActivity',
                         'measurementDiagnosticsDistinguishFailuresAndExport',
                         'themePackageImportAndFailure',
                         'themePackageReopenExportAndRemove',
                         'seasonalPreviewStylesAndTabletInsets',
                         ci_test_policy.DOWNLOADED_CORE_CASE,
                         'updateInstallConsentRestoresOnceAndRejectsReplacedApk')
        for failed_case, log_error, captured_log in (
                (None,None,'network test complete'),
                (candidate_cases[0],None,'network test failed'),
                (candidate_cases[1],None,'application routing test failed'),
                (candidate_cases[2],None,'tile test failed'),
                (candidate_cases[3],None,'diagnostic export test failed'),
                ('seasonalPreviewStylesAndTabletInsets',None,'seasonal preview styles test failed'),
                (candidate_cases[0],None,'instrumentation transport timeout'),
                (None,RuntimeError('Android test log end marker is missing'),'partial log'),
                (None,None,'Mobile runtime stopped: core failure')):
            with self.subTest(failed_case=failed_case,log_error=log_error,log=captured_log), \
                    patch.dict(os.environ, {'COR_CI_EXTENDED_TESTS': 'true'}), \
                    tempfile.TemporaryDirectory() as temporary:
                root=Path(temporary)
                cases=[]
                def invoke(command, **kwargs):
                    if 'instrument' in command:
                        case=command[command.index('class')+1].split('#')[1]
                        cases.append(case)
                        if case==failed_case and captured_log=='instrumentation transport timeout':
                            raise subprocess.TimeoutExpired(command,240,
                                output=b'INSTRUMENTATION_STATUS: class=ProxyTunTest')
                        output='FAILURES!!!' if case==failed_case else 'OK (1 test)'
                        return subprocess.CompletedProcess(command,0,output,'')
                    return subprocess.CompletedProcess(command,0,'','')
                with patch.object(android_build,'ROOT',root), \
                        patch.object(android_build,'run'), \
                        patch.object(android_build.subprocess,'check_output',return_value='36\n') as properties, \
                        patch.object(android_build.subprocess,'run',side_effect=invoke) as commands, \
                        patch('http.server.ThreadingHTTPServer') as server, \
                        patch('threading.Thread'), \
                        patch.object(android_build,'start_test_log'), \
                        patch.object(android_build,'finish_test_log',return_value=(captured_log,log_error)), \
                        patch.object(android_build,'push_downloaded_core'), \
                        patch.object(android_build,'pull_device_report') as pull, \
                        patch.object(android_build,'validate_measurement_diagnostics') as validate, \
                        patch.object(android_build,'input_method_crashes') as ime_crashes:
                    if failed_case or log_error or 'Mobile runtime stopped:' in captured_log:
                        with self.assertRaises(RuntimeError):
                            android_build.test('x64',root/'app.apk',root/'test.apk')
                    else:
                        android_build.test('x64',root/'app.apk',root/'test.apk')
                    self.assertEqual(cases,list(candidate_cases))
                    self.assertTrue(all('getprop' in call.args[0] for call in properties.call_args_list))
                    self.assertFalse(any('input_method' in call.args[0] for call in commands.call_args_list))
                    pull.assert_called_once_with(
                        '/sdcard/Android/data/org.clashofrust.android/files/measurement-diagnostics',
                        root/'target/android-report/x64', required=True,
                        required_pattern='result.json', name='measurement-diagnostics')
                    validate.assert_called_once()
                    ime_crashes.assert_not_called()
                    server.return_value.shutdown.assert_called_once()
                    server.return_value.server_close.assert_called_once()
                report=root/'target/android-report/x64'
                self.assertFalse((report/'input-method-status.json').exists())
                self.assertTrue((report/'instrumentation.txt').is_file())
                statuses = json.loads((report/'instrumentation-status.json').read_text())['cases']
                self.assertEqual([record['case'] for record in statuses], list(candidate_cases))
                self.assertTrue(all(record['completed'] for record in statuses))
                self.assertEqual([record['case'] for record in statuses if not record['passed']],
                                 [failed_case] if failed_case else [])
                if captured_log=='instrumentation transport timeout':
                    self.assertTrue(statuses[0]['transport_error'])
                    self.assertEqual(statuses[0]['returncode'],255)
                    self.assertIn('INSTRUMENTATION_STATUS: class=ProxyTunTest',
                                  (report/'instrumentation.txt').read_text())

    def test_android_measurement_reports_reject_stale_misclassified_or_incompatible_evidence(self):
        cases = ['without-vpn', 'with-vpn', 'controller-authentication', 'recovered']
        def reports(api):
            result = {}
            for index, name in enumerate(cases):
                measurement = {'started_at': f'2026-11-11T00:00:0{index}Z',
                               'completed': name != 'controller-authentication',
                               'attempted': 2, 'succeeded': 1, 'node_failures': 1, 'request_failures': 0}
                if name == 'controller-authentication':
                    measurement.update(node_failures=0, failure={
                        'code': 'controller_authentication', 'http_status': 401})
                network = {}
                if api >= 29:
                    network['mtu'] = 1500
                if api >= 28:
                    network['private_dns_active'] = False
                history = [dict(measurement) for _ in range(4 if name == 'recovered' else 1)]
                result[name] = {'schema': 1, 'command': 'diagnose', 'data': {'context': {
                    'measurements': history, 'platform': {'Ok': {'sdk': api,
                        'vpn': {'connected': name == 'with-vpn'},
                        'network': {'physical_networks': [network]}}}}}}
            return result
        for api in (26, 28, 29, 36):
            for mutation in ('valid', 'false_node_failure', 'stale', 'mtu', 'credential', 'unbounded'):
                with self.subTest(api=api, mutation=mutation), tempfile.TemporaryDirectory() as temporary:
                    directory = Path(temporary)
                    values = reports(api)
                    if mutation == 'false_node_failure':
                        values['controller-authentication']['data']['context']['measurements'][-1]['node_failures'] = 2
                    elif mutation == 'stale':
                        values['with-vpn']['data']['context']['measurements'][-1]['started_at'] = '2026-11-11T00:00:00Z'
                    elif mutation == 'mtu':
                        network = values['without-vpn']['data']['context']['platform']['Ok']['network']['physical_networks'][0]
                        if api >= 29:
                            network.pop('mtu')
                        else:
                            network['mtu'] = 1500
                    elif mutation == 'credential':
                        values['recovered']['unexpected'] = 'ci-controller-rejected'
                    elif mutation == 'unbounded':
                        history = values['recovered']['data']['context']['measurements']
                        history.append(copy.deepcopy(history[-1]))
                    (directory / 'result.json').write_text(json.dumps({
                        'schema': 1, 'sdk': api, 'cases': cases, 'passed': True}))
                    for name, report in values.items():
                        (directory / (name + '.json')).write_text(json.dumps(report))
                    if mutation == 'valid':
                        android_build.validate_measurement_diagnostics(directory, api)
                    else:
                        with self.assertRaises(ValueError):
                            android_build.validate_measurement_diagnostics(directory, api)

    def test_android_candidate_runs_selected_network_cases_and_update_installer(self):
        proxy = 'org.clashofrust.android.ProxyTunTest#'
        update = 'updateInstallConsentRestoresOnceAndRejectsReplacedApk'
        update_test = 'org.clashofrust.android.UpdateInstallerTest#' + update
        basic = proxy + 'basicSystemProxyAndTun'
        routing = proxy + 'applicationRoutingPersistsAndKeepsOtherAppsOnline'
        source = (build.ROOT/'apps/android/app/src/androidTest/java/org/clashofrust/android/UpdateInstallerTest.java').read_text()
        self.assertRegex(source, r'@Test\s+public\s+void\s+'+update+r'\s*\(')
        full_cases = (basic, routing, proxy + ci_test_policy.DOWNLOADED_CORE_CASE, update_test)
        for basic_only, failed in ((True, None), *((False, failed) for failed in (None, *full_cases))):
            with self.subTest(basic_only=basic_only, failed=failed), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                observed = []
                def invoke(command, **kwargs):
                    if 'instrument' in command:
                        case = command[command.index('class') + 1]
                        observed.append(case)
                        result = 'OK (1 test)'
                        if case == failed:
                            result = 'OK (0 tests)' if case == update_test else 'FAILURES!!!'
                        return subprocess.CompletedProcess(command, 0, result, '')
                    return subprocess.CompletedProcess(command, 0, '', '')
                with patch.dict(os.environ, {
                        'COR_CI_EXTENDED_TESTS': 'false',
                        'COR_CI_ANDROID_ROUTING_TESTS': 'true',
                        'COR_CI_ANDROID_DIAGNOSTICS_TESTS': 'false',
                    }), \
                        patch.object(android_build, 'ROOT', root), \
                        patch.object(android_build, 'run'), \
                        patch.object(android_build.subprocess, 'check_output', return_value='31\n'), \
                        patch.object(android_build.subprocess, 'run', side_effect=invoke), \
                        patch('http.server.ThreadingHTTPServer') as origin, \
                        patch('threading.Thread'), \
                        patch.object(android_build, 'start_test_log'), \
                        patch.object(android_build, 'finish_test_log', return_value=('', None)), \
                        patch.object(android_build, 'push_downloaded_core') as push:
                    if failed:
                        with self.assertRaisesRegex(RuntimeError, 'Android integration test failed'):
                            android_build.test('x64', root/'app.apk', root/'test.apk')
                    else:
                        android_build.test('x64', root/'app.apk', root/'test.apk', basic_only=basic_only)
                    self.assertEqual(observed, [basic] if basic_only else list(full_cases))
                    self.assertEqual(push.call_count, 0 if basic_only else 1)
                    origin.return_value.shutdown.assert_called_once()
                report = root/'target/android-report/x64'
                self.assertTrue((report/'instrumentation.txt').is_file())
                self.assertTrue((report/'runtime-status.json').is_file())
                statuses = json.loads((report/'instrumentation-status.json').read_text())['cases']
                self.assertEqual([(entry['case'], entry['passed']) for entry in statuses],
                                 [(case.split('#')[1], case != failed) for case in observed])

    def test_android_background_rounds_extend_the_deadline_and_keep_stall_evidence(self):
        for rounds, failed in ((1, False), (40, True)):
            with self.subTest(rounds=rounds), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                timeouts = []
                def invoke(command, **kwargs):
                    if 'instrument' in command:
                        self.assertEqual(command[command.index('background_rounds') + 1], str(rounds))
                        timeouts.append(kwargs['timeout'])
                        return subprocess.CompletedProcess(command, 0, 'FAILURES!!!' if failed else 'OK (1 test)', '')
                    return subprocess.CompletedProcess(command, 0, '', '')
                with patch.object(android_build, 'ROOT', root), \
                        patch.object(android_build, 'run'), \
                        patch.object(android_build.subprocess, 'check_output', return_value='36\n'), \
                        patch.object(android_build.subprocess, 'run', side_effect=invoke), \
                        patch('http.server.ThreadingHTTPServer'), \
                        patch('threading.Thread'), \
                        patch.object(android_build, 'start_test_log'), \
                        patch.object(android_build, 'finish_test_log', return_value=('', None)), \
                        patch.object(android_build, 'pull_device_report') as pull:
                    if failed:
                        with self.assertRaisesRegex(RuntimeError, 'Android integration test failed'):
                            android_build.test('x64', root/'app.apk', root/'test.apk', basic_only=True,
                                               background_rounds=rounds)
                    else:
                        android_build.test('x64', root/'app.apk', root/'test.apk', basic_only=True)
                self.assertEqual(timeouts, [270 + 20 * (rounds - 1)])
                self.assertEqual([call.kwargs['name'] for call in pull.call_args_list],
                                 ['background-stall'] if failed else [])

    def test_device_properties_retry_only_transient_adb_errors_and_keep_terminal_failure(self):
        command = [android_build.ADB, 'shell', 'getprop', 'ro.product.manufacturer']
        transient = subprocess.CalledProcessError(255, command, stderr='device offline')
        permanent = subprocess.CalledProcessError(1, command, stderr='permission denied')
        for failures in ([transient, 'Google\n'], [subprocess.TimeoutExpired(command, 15), 'Google\n'],
                         [transient] * 3, [permanent]):
            with self.subTest(failures=failures), \
                    patch.object(android_build.subprocess, 'check_output', side_effect=failures) as read, \
                    patch.object(android_build.time, 'sleep') as delay:
                if isinstance(failures[-1], str):
                    self.assertEqual(android_build.device_property('ro.product.manufacturer'), 'Google')
                else:
                    with self.assertRaises(type(failures[-1])):
                        android_build.device_property('ro.product.manufacturer')
                self.assertEqual(read.call_count, len(failures))
                self.assertEqual(delay.call_count, len(failures) - 1)

    def test_android_ime_runs_remain_explicit_and_require_screenshot_evidence(self):
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary)
            cases=[]
            def invoke(command, **kwargs):
                if 'instrument' in command:
                    cases.append(command[command.index('class')+1].split('#')[1])
                return subprocess.CompletedProcess(command,0,'OK (1 test)','')
            def property_value(command, **kwargs):
                return 'com.example.ime/.Keyboard\n' if 'default_input_method' in command else '36\n'
            with patch.object(android_build,'ROOT',root), \
                    patch.object(android_build,'run'), \
                    patch.object(android_build.subprocess,'check_output',side_effect=property_value), \
                    patch.object(android_build.subprocess,'run',side_effect=invoke), \
                    patch('http.server.ThreadingHTTPServer') as server, \
                    patch.object(android_build,'start_test_log'), \
                    patch.object(android_build,'finish_test_log',return_value=('',None)), \
                    patch.object(android_build,'pull_device_report') as pull:
                with self.assertRaisesRegex(RuntimeError,'IME evidence is incomplete'):
                    android_build.test('x64',root/'app.apk',root/'test.apk',ime_only=True)
                self.assertEqual(cases,['subscriptionFieldsShowImeAcceptTextAndReopenAfterBack'])
                server.assert_not_called()
                pull.assert_called_once()
                self.assertTrue(pull.call_args.kwargs['required'])
            self.assertTrue((root/'target/android-report/x64/ime-api-36/regression/input-method-status.json').is_file())

    def test_application_preview_matrix_uses_every_approved_image_and_readable_names(self):
        from build_inputs import android_versions
        versions = android_versions()
        apis = set(map(int, versions['ime_system_images']))
        apis.update(int(versions[name].split(';')[1].removeprefix('android-'))
                    for name in ('system_image', 'legacy_system_image'))
        matrix = compatibility.matrix()['include']
        self.assertEqual([item['api'] for item in matrix], sorted(apis))
        self.assertEqual(next(item['android'] for item in matrix if item['api'] == 27), '8.1')
        self.assertEqual(next(item['android'] for item in matrix if item['api'] == 31), '12')
        self.assertEqual(next(item['android'] for item in matrix if item['api'] == 32), '12L')

    def test_preview_source_rejects_failed_foreign_or_different_commit_ci(self):
        source = {'id': 123, 'path': '.github/workflows/ci.yml', 'head_sha': 'a' * 40,
                  'repository': {'full_name': 'example/project'},
                  'head_repository': {'full_name': 'example/project'},
                  'status': 'completed', 'conclusion': 'success', 'event': 'pull_request'}
        self.assertEqual(compatibility.validate_run(source, 'example/project', 'a' * 40), 123)
        for changes in ({'status': 'in_progress'}, {'conclusion': 'failure'}, {'head_sha': 'b' * 40},
                        {'path': '.github/workflows/android-compatibility.yml'}, {'event': 'workflow_run'},
                        {'head_repository': {'full_name': 'external/fork'}},
                        {'repository': {'full_name': 'other/project'}}, {'id': True}):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                compatibility.validate_run(source | changes, 'example/project', 'a' * 40)

    def test_preview_source_requires_unique_live_same_run_inputs(self):
        source = {'id': 123, 'path': '.github/workflows/ci.yml', 'head_sha': 'a' * 40,
                  'repository': {'full_name': 'example/project'},
                  'head_repository': {'full_name': 'example/project'},
                  'status': 'completed', 'conclusion': 'success', 'event': 'pull_request'}
        artifacts = [{'id': number, 'name': name, 'expired': False, 'digest': 'sha256:' + 'c' * 64,
                      'workflow_run': {'id': 123, 'head_sha': 'a' * 40}}
                     for number, name in enumerate(('build-android-x64', 'dependency-snapshot'), 1)]
        def client(items):
            return lambda path: {'artifacts': items} if '/artifacts?' in path else source
        self.assertEqual(compatibility.resolve(client(artifacts), 'example/project', 'a' * 40, 123)
                         ['ci_run_id'], 123)
        for items in (artifacts[:1], artifacts + [artifacts[0]],
                      [artifacts[0] | {'expired': True}, artifacts[1]],
                      [artifacts[0] | {'workflow_run': {'id': 124, 'head_sha': 'a' * 40}}, artifacts[1]],
                      [artifacts[0] | {'workflow_run': {'id': 123, 'head_sha': 'b' * 40}}, artifacts[1]]):
            with self.subTest(items=items), self.assertRaises(ValueError):
                compatibility.resolve(client(items), 'example/project', 'a' * 40, 123)

    def test_android_preview_requires_all_pages_real_applications_and_matching_version(self):
        base = {'live': True, 'vpn': False, 'vpn_pending': False, 'detail': 0,
                'applications_loaded': True, 'applications_loading': False,
                'applications_error': '', 'applications_total': 15, 'applications_visible': 7,
                'applications_system': False, 'applications_mode': 1, 'applications_selected': 15,
                'applications_icons': 7, 'applications_icon_failures': 0,
                'applications_visibility_limited': False, 'applications_query_permission': True,
                'applications_saved_summary': '全部应用',
                'nodes_list': False, 'profiles_list': False, 'scale': 1.0}
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            cases = []
            def add(layout, name, page, **state):
                width, height = ((800, 1280) if layout == 'tablet-portrait' else
                                 (1280, 800) if layout == 'tablet-landscape' else
                                 (852, 393) if layout == 'landscape' else (393, 852))
                case_name = layout + '-' + name
                image = b'\x89PNG\r\n\x1a\n' + struct.pack('>I', 13) + b'IHDR' + struct.pack('>II', width, height)
                (directory / (case_name + '.png')).write_bytes(image)
                (directory / (case_name + '-screen.png')).write_bytes(image)
                cases.append({'name': case_name, 'image': case_name + '.png',
                              'screen_image': case_name + '-screen.png',
                              'capture_method': 'pixelcopy-window', 'black_sample_ratio': 0,
                              'pixel_width': width, 'pixel_height': height,
                              'state': base | {'width': width, 'height': height, 'page': page} | state})
            for layout in ('phone', 'landscape', 'tablet-portrait', 'tablet-landscape'):
                for name, page, state in (
                        ('home', 0, {}), ('proxies-grid', 1, {}), ('proxies-list', 1, {'nodes_list': True}),
                        ('subscriptions-grid', 2, {}), ('subscriptions-list', 2, {'profiles_list': True}),
                        ('settings-top', 9, {}), ('settings-middle', 9, {}), ('settings-bottom', 9, {}),
                        ('applications-all', 9, {'detail': 18, 'applications_mode': 0,
                                                 'applications_visible': 0, 'applications_icons': 0}),
                        ('applications-default', 9, {'detail': 18}),
                        ('applications-scrolled', 9, {'detail': 18, 'applications_scroll_y': -120})):
                    add(layout, name, page, **state)
            for name, page, state in (
                    ('subscription-editor', 2, {'detail': 3}), ('tools', 10, {}),
                    ('connections', 3, {}), ('rules', 4, {}), ('rule-shortcuts', 4, {'shortcuts_open': True}),
                    ('logs', 5, {}), ('network', 6, {}), ('ip', 7, {}), ('ai', 8, {}),
                    ('applications-system', 9, {'detail': 18, 'applications_system': True}),
                    ('applications-only', 9, {'detail': 18, 'applications_mode': 1}),
                    ('applications-exclude', 9, {'detail': 18, 'applications_mode': 2,
                                                'applications_selected': 0}),
                    ('applications-unsaved', 9, {'detail': 12})):
                add('phone', name, page, **state)
            manifest = {'schema': 3, 'scope': 'android-ui-preview', 'android_api': 31,
                        'android_release': '12', 'cases': cases}
            def write():
                (directory / 'manifest.json').write_text(json.dumps(manifest))
            write()
            android_build.validate_application_preview(directory, 31)
            for name, changes, message in (
                    ('phone-applications-all', {'applications_visible': 7}, 'application list'),
                    ('phone-applications-all', {'applications_icons': 1}, 'application icons'),
                    ('phone-applications-default', {'applications_mode': 0}, 'routing mode'),
                    ('phone-applications-exclude', {'applications_selected': 1}, 'invert'),
                    ('phone-applications-only', {'applications_selected': True}, 'selection'),
                    ('phone-applications-only', {'applications_selected': 16}, 'selection')):
                with self.subTest(name=name, changes=changes):
                    changed = next(case for case in cases if case['name'] == name)
                    original = changed['state']
                    changed['state'] = original | changes
                    write()
                    with self.assertRaisesRegex(ValueError, message):
                        android_build.validate_application_preview(directory, 31)
                    changed['state'] = original
            write()
            application = next(case for case in cases if case['name'] == 'phone-applications-default')
            for change in ({'applications_icons': 0}, {'applications_icons': True},
                           {'applications_icons': 8}, {'applications_icon_failures': -1},
                           {'applications_visibility_limited': True},
                           {'applications_query_permission': False},
                           {'applications_saved_summary': ''}):
                with self.subTest(application=change):
                    original = application['state']
                    application['state'] = original | change
                    write()
                    with self.assertRaisesRegex(ValueError, 'application (icons|visibility)'):
                        android_build.validate_application_preview(directory, 31)
                    application['state'] = original
            manifest['schema'] = 2
            write()
            with self.assertRaisesRegex(ValueError, 'identity'):
                android_build.validate_application_preview(directory, 31)
            manifest['schema'] = 3
            tablet = next(case for case in cases if case['name'] == 'tablet-portrait-home')
            for scale in (None, 0, -1, 2.75, True, float('nan'), float('inf')):
                with self.subTest(scale=scale):
                    original = tablet['state']
                    tablet['state'] = original | {'scale': scale}
                    write()
                    with self.assertRaisesRegex(ValueError, 'display scale'):
                        android_build.validate_application_preview(directory, 31)
                    tablet['state'] = original
            write()
            for change in ({'capture_method': None}, {'capture_method': 'uiautomation'},
                           {'state': tablet['state'] | {'width': 1000}},
                           {'black_sample_ratio': None}, {'black_sample_ratio': -1},
                           {'black_sample_ratio': .21}, {'black_sample_ratio': True},
                           {'black_sample_ratio': float('nan')}, {'black_sample_ratio': float('inf')}):
                with self.subTest(change=change):
                    original = dict(tablet)
                    tablet.update(change)
                    write()
                    with self.assertRaisesRegex(ValueError, 'window capture'):
                        android_build.validate_application_preview(directory, 31)
                    tablet.clear()
                    tablet.update(original)
            write()
            application = next(case for case in cases if case['name'] == 'phone-applications-default')
            for changes in ({'detail': 9}, {'live': False}, {'applications_loading': True},
                            {'applications_loaded': False}, {'applications_error': 'access denied'},
                            {'applications_total': 0}, {'applications_visible': 1},
                            {'applications_visible': 16}, {'applications_visible': True},
                            {'vpn': True}, {'vpn_pending': True}):
                with self.subTest(changes=changes):
                    original = application['state']
                    application['state'] = original | changes
                    write()
                    with self.assertRaises(ValueError):
                        android_build.validate_application_preview(directory, 31)
                    application['state'] = original
            scrolled = next(case for case in cases if case['name'] == 'phone-applications-scrolled')
            for offset in (None, 0, 1, True, float('nan')):
                with self.subTest(offset=offset):
                    original = scrolled['state']
                    scrolled['state'] = original | {'applications_scroll_y': offset}
                    write()
                    with self.assertRaisesRegex(ValueError, 'did not scroll'):
                        android_build.validate_application_preview(directory, 31)
                    scrolled['state'] = original
            write()
            with self.assertRaisesRegex(ValueError, 'version'):
                android_build.validate_application_preview(directory, 30)
            missing = cases.pop()
            write()
            with self.assertRaisesRegex(ValueError, 'incomplete'):
                android_build.validate_application_preview(directory, 31)
            cases.append(missing)
            write()
            (directory / 'phone-applications-default.png').write_bytes(b'not an image')
            with self.assertRaisesRegex(ValueError, 'screenshot'):
                android_build.validate_application_preview(directory, 31)

    def test_application_preview_rejects_the_wrong_device_before_installing_apks(self):
        with patch.object(android_build.subprocess, 'check_output', return_value='36\n'), \
                patch.object(android_build, 'test') as run_test:
            with self.assertRaisesRegex(ValueError, 'selected Android version'):
                android_build.application_preview(Path('/missing-build'), 31)
            run_test.assert_not_called()

    def test_application_preview_keeps_the_live_adb_installation(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            sdk = root/'sdk'
            tool = sdk/'build-tools'/build_inputs.android_versions()['build_tools']/'aapt2'
            tool.parent.mkdir(parents=True)
            tool.touch()
            source = root/'build'
            source.mkdir()
            (source/'build.tar.gz').write_bytes(b'archive')
            (source/'build.tar.gz.sha256').write_text('a' * 64)
            with patch.dict(os.environ, {'ANDROID_HOME': str(sdk)}), \
                    patch.object(android_build, 'ROOT', root), \
                    patch.object(android_build.subprocess, 'check_output', return_value='31\n'), \
                    patch.object(android_build, 'sha256', return_value='a' * 64), \
                    patch('workflow_artifacts.extract_build'), \
                    patch.object(android_build, 'prepare_sdk') as prepare, \
                    patch.object(android_build, 'verify_build'), \
                    patch.object(android_build, 'commit', return_value='b' * 40), \
                    patch.object(android_build, 'test') as run_test:
                android_build.application_preview(source, 31)
            prepare.assert_not_called()
            self.assertTrue(run_test.call_args.kwargs['applications_only'])

    def test_android_compatibility_reuses_ci_build_and_skips_screenshot_and_extended_tests(self):
        for diagnostics, screenshots, routing, expected in (
                (False, False, False, [{'basic_only': True}]),
                (False, True, False, [{'basic_only': True}, {'applications_only': True}]),
                (True, False, False, [{'applications_only': False, 'diagnostics_only': True}]),
                (True, True, False, [{'applications_only': False, 'diagnostics_only': True},
                                     {'applications_only': True}]),
                (False, False, True, [{'basic_only': True}, {'routing_only': True}]),
                (False, True, True, [{'basic_only': True}, {'routing_only': True},
                                     {'applications_only': True}]),
                (True, False, True, [{'applications_only': False, 'diagnostics_only': True},
                                     {'routing_only': True}]),
                (True, True, True, [{'applications_only': False, 'diagnostics_only': True},
                                    {'routing_only': True}, {'applications_only': True}])):
            with self.subTest(diagnostics=diagnostics, screenshots=screenshots, routing=routing), \
                    tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                source = root / 'build'
                source.mkdir()
                (source / 'build.tar.gz').write_bytes(b'archive')
                (source / 'build.tar.gz.sha256').write_text('a' * 64)
                (root / 'aapt2').touch()
                with patch.object(android_build, 'ROOT', root), \
                        patch.object(android_build, 'sdk_tools', return_value=root), \
                        patch.object(android_build, 'device_property', return_value='31'), \
                        patch.object(android_build, 'sha256', return_value='a' * 64), \
                        patch('workflow_artifacts.extract_build'), \
                        patch.object(android_build, 'verify_build'), \
                        patch.object(android_build, 'commit', return_value='b' * 40), \
                        patch.object(android_build, 'test') as run_test:
                    android_build.application_preview(source, 31, diagnostics, True, screenshots, routing,
                                                      background_rounds=40)
                self.assertEqual(
                    [{key: value for key, value in call.kwargs.items()
                      if key not in ('apk', 'test_apk', 'background_rounds')} for call in run_test.call_args_list],
                    expected)
                self.assertEqual([call.kwargs['background_rounds'] for call in run_test.call_args_list
                                  if 'basic_only' in call.kwargs], [] if diagnostics else [40])

    def test_application_preview_never_starts_network_tests_and_requires_exported_evidence(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            commands = []
            def execute(command, **kwargs):
                commands.append(list(map(str, command)))
                return subprocess.CompletedProcess(command, 0, 'OK (1 test)', '')
            with patch.object(android_build, 'ROOT', root), \
                    patch.object(android_build, 'run', side_effect=execute), \
                    patch.object(android_build.subprocess, 'run', side_effect=execute), \
                    patch.object(android_build.subprocess, 'check_output', return_value='31\n'), \
                    patch('http.server.ThreadingHTTPServer') as origin, \
                    patch.object(android_build, 'start_test_log'), \
                    patch.object(android_build, 'finish_test_log', return_value=('', None)), \
                    patch.object(android_build, 'pull_device_report') as pull, \
                    patch.object(android_build, 'validate_application_preview',
                                 side_effect=ValueError('missing screenshot')) as verify:
                with self.assertRaisesRegex(RuntimeError, 'missing screenshot'):
                    android_build.test('x64', root/'app.apk', root/'test.apk', applications_only=True)
                origin.assert_not_called()
                self.assertFalse(any('ACTIVATE_VPN' in command for command in commands))
                instruments = [command for command in commands if 'instrument' in command]
                self.assertEqual(len(instruments), 1)
                self.assertIn('org.clashofrust.android.ProxyTunTest#androidUiPreviewCapturesPagesAndApplications',
                              instruments[0])
                verify.assert_called_once_with(
                    root/'target/android-report/x64/applications-api-31/application-preview', 31)
                pull.assert_called_once_with(
                    '/sdcard/Android/data/org.clashofrust.android/files/application-preview',
                    root/'target/android-report/x64/applications-api-31',
                    required=True, name='application-preview')

    def test_android_application_rules_preserve_consent_and_prior_network_evidence(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            report = root/'target/android-report/x64'
            report.mkdir(parents=True)
            (report/'instrumentation.txt').write_text('basic proxy and TUN evidence')
            commands = []
            def execute(command, **kwargs):
                commands.append(list(map(str, command)))
                return subprocess.CompletedProcess(command, 0, 'OK (1 test)', '')
            with patch.object(android_build, 'ROOT', root), \
                    patch.object(android_build, 'run', side_effect=execute), \
                    patch.object(android_build.subprocess, 'run', side_effect=execute), \
                    patch.object(android_build, 'device_property', return_value='31'), \
                    patch('http.server.ThreadingHTTPServer'), \
                    patch.object(android_build, 'start_test_log'), \
                    patch.object(android_build, 'finish_test_log', return_value=('', None)):
                android_build.test('x64', root/'app.apk', root/'test.apk', routing_only=True)
            self.assertEqual((report/'instrumentation.txt').read_text(), 'basic proxy and TUN evidence')
            self.assertTrue((report/'application-rules/runtime-status.json').is_file())
            self.assertFalse(any('ACTIVATE_VPN' in command for command in commands))
            instruments = [command for command in commands if 'instrument' in command]
            self.assertEqual(len(instruments), 1)
            self.assertIn('org.clashofrust.android.ProxyTunTest#applicationRoutingPersistsAndKeepsOtherAppsOnline',
                          instruments[0])

    def test_android_apk_validation_records_badging_without_test_mode_state(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            image = bytearray(120)
            image[:6] = b'\x7fELF\x02\x01'
            struct.pack_into('<H', image, 18, 62)
            struct.pack_into('<Q', image, 32, 64)
            struct.pack_into('<HH', image, 54, 56, 1)
            struct.pack_into('<I', image, 64, 1)
            struct.pack_into('<Q', image, 112, 16384)
            apk = root/'app.apk'
            with zipfile.ZipFile(apk, 'w') as archive:
                for name in ('libclash_mobile.so', 'libgojni.so'):
                    archive.writestr('lib/x86_64/'+name, image)
            metadata = ("package: name='org.clashofrust.android' versionCode='123' versionName='1.2.3'\n"
                        "sdkVersion:'26'\ntargetSdkVersion:'36'\n")
            with patch.object(android_build, 'ROOT', root), \
                    patch.object(android_build, 'sdk_tools', return_value=root), \
                    patch.object(android_build, 'package_version', return_value='1.2.3'), \
                    patch.object(android_build.subprocess, 'check_output', return_value=metadata):
                result = android_build.validate_apk(apk, 'x64')
            self.assertEqual(result['version_code'], 123)
            self.assertEqual(result['native_bytes'], 240)
            self.assertEqual((root/'target/android-report/x64/apk-badging.txt').read_text(), metadata)

    def test_android_runtime_report_separates_adjacent_app_and_system_ui_crashes(self):
        log=('E AndroidRuntime: FATAL EXCEPTION: main\n'
             'E AndroidRuntime: Process: com.android.systemui, PID: 42\n'
             'E AndroidRuntime: java.lang.NullPointerException: navigation bar\n'
             'E AndroidRuntime: FATAL EXCEPTION: main\n'
             'E AndroidRuntime: Process: org.clashofrust.android, PID: 43\n'
             'E AndroidRuntime: java.lang.IllegalStateException: application\n')
        report=android_build.runtime_crash_status(log)
        self.assertTrue(report['log_scoped'])
        self.assertEqual(report['application_crashes'],
                         [{'process':'org.clashofrust.android',
                           'exception':'java.lang.IllegalStateException: application'}])
        self.assertEqual(report['system_ui_crashes'],
                         [{'process':'com.android.systemui',
                           'exception':'java.lang.NullPointerException: navigation bar'}])
        self.assertFalse(android_build.runtime_crash_status(log,False)['log_scoped'])
        self.assertEqual(android_build.runtime_crash_status('ordinary log')['application_crashes'],[])

    def test_android_runtime_report_includes_native_panics_without_a_java_exception(self):
        log = (
            '11-10 08:36:18.681 3904 3969 E GoLog: thread panicked at layout.rs:567\n'
            '11-10 08:36:18.692 3904 3953 E RustPanic: index out of bounds: the len is 4 but the index is 4\n'
        )
        report = android_build.runtime_crash_status(log)
        self.assertEqual(report['application_crashes'],
                         [{'process': 'org.clashofrust.android',
                           'exception': 'RustPanic: index out of bounds: the len is 4 but the index is 4'}])
        self.assertEqual(report['system_ui_crashes'], [])
        self.assertEqual(android_build.runtime_crash_status('I RustPanic: tag example')['application_crashes'], [])

    def test_android_ime_crash_report_uses_only_the_current_run_and_selected_input_method(self):
        crash=('E AndroidRuntime: FATAL EXCEPTION: main\n'
               'E AndroidRuntime: Process: com.example.ime, PID: 42\n'
               'E AndroidRuntime: java.lang.NullPointerException: unavailable keyboard\n')
        log=crash+'I CorAndroidTest: start-current-test\n'+crash
        current=android_build.scoped_test_log(log,'start-current-test')
        self.assertEqual(android_build.input_method_crashes(current,'com.example.ime'),
                         [{'process':'com.example.ime',
                           'exception':'java.lang.NullPointerException: unavailable keyboard'}])
        self.assertEqual(android_build.input_method_crashes(current,'org.clashofrust.android'),[])
        self.assertEqual(android_build.input_method_crashes(
            android_build.scoped_test_log(crash+'I CorAndroidTest: start-current-test\n','start-current-test'),
            'com.example.ime'),[])
        with self.assertRaisesRegex(RuntimeError,'start marker is missing'):
            android_build.scoped_test_log(log,'unrecorded-marker')

    def test_android_ime_crash_report_ignores_other_packages_and_ordinary_log_errors(self):
        log=('E AndroidRuntime: FATAL EXCEPTION: main\n'
             'E AndroidRuntime: Process: com.example.other, PID: 42\n'
             'E AndroidRuntime: java.lang.IllegalArgumentException: bad input\n'
             'E AndroidRuntime: Process: com.example.ime.extra, PID: 43\n'
             'E InputMethodManager: java.lang.NullPointerException: remote connection\n')
        self.assertEqual(android_build.input_method_crashes(log,'com.example.ime'),[])

    def test_android_ime_log_accepts_invalid_utf8_without_hiding_crashes_or_losing_scope(self):
        log=(b'I system: old invalid message \xc0\n'
             b'I CorAndroidTest: current-ime-test\n'
             b'I system: new invalid message \xc0\n'
             b'E AndroidRuntime: FATAL EXCEPTION: main\n'
             b'E AndroidRuntime: Process: com.example.ime, PID: 42\n'
             b'E AndroidRuntime: java.lang.NullPointerException: bad keyboard \xc0\n')
        current=android_build.scoped_test_log(log,'current-ime-test')
        self.assertNotIn('old invalid message',current)
        self.assertIn('new invalid message \ufffd',current)
        self.assertEqual(android_build.input_method_crashes(current,'com.example.ime'),
                         [{'process':'com.example.ime',
                           'exception':'java.lang.NullPointerException: bad keyboard \ufffd'}])
        with self.assertRaisesRegex(RuntimeError,'start marker is missing'):
            android_build.scoped_test_log(log,'absent-ime-test')

    def test_android_log_stream_preserves_bytes_and_checks_crashes_between_both_markers(self):
        with tempfile.TemporaryDirectory() as temporary:
            report=Path(temporary)
            process=MagicMock()
            process.poll.return_value=None
            def start(command, **kwargs):
                self.assertNotIn('-d',command)
                self.assertNotIn('-T',command)
                kwargs['stdout'].write(b'I system: previous log\n')
                kwargs['stdout'].flush()
                return process
            def emit(command, **kwargs):
                marker=command[-1]
                with (report/'logcat.raw').open('ab') as output:
                    output.write(f'I CorAndroidTest: {marker}\n'.encode())
                    if not marker.endswith('-end'):
                        output.write(b'I system: invalid byte \xc0\n'
                                     b'E AndroidRuntime: FATAL EXCEPTION: main\n'
                                     b'E AndroidRuntime: Process: com.example.ime, PID: 42\n'
                                     b'E AndroidRuntime: java.lang.NullPointerException: keyboard\n')
                return subprocess.CompletedProcess(command,0)
            with patch.object(android_build.subprocess,'Popen',side_effect=start), \
                    patch.object(android_build.subprocess,'run',side_effect=emit):
                capture=android_build.start_test_log(report,'current-test')
                captured,error=android_build.finish_test_log(capture,report,'current-test')
            self.assertIsNone(error)
            self.assertNotIn('previous log',captured)
            self.assertNotIn('current-test-end',captured)
            self.assertIn('\ufffd',captured)
            self.assertIn(b'\xc0',(report/'logcat.raw').read_bytes())
            self.assertEqual(len(android_build.input_method_crashes(captured,'com.example.ime')),1)
            process.terminate.assert_called_once()

    def test_android_log_stream_failure_preserves_raw_evidence_and_requires_complete_scope(self):
        for ended,timeout in ((True,False),(False,True)):
            with self.subTest(ended=ended), tempfile.TemporaryDirectory() as temporary:
                report=Path(temporary)
                raw=b'I CorAndroidTest: current-test\nI system: partial evidence\n'
                (report/'logcat.raw').write_bytes(raw)
                process=MagicMock()
                process.poll.return_value=1 if ended else None
                with patch.object(android_build.subprocess,'run'), \
                        patch.object(android_build,'record_adb_health'), \
                        patch.object(android_build,'wait_adb_identity',return_value=None), \
                        patch.object(android_build.time,'monotonic',side_effect=[0,31]), \
                        patch.object(android_build.time,'sleep') as pause:
                    captured,error=android_build.finish_test_log(process,report,'current-test')
                self.assertIsNotNone(error)
                self.assertIn('partial evidence',captured)
                self.assertEqual((report/'logcat.raw').read_bytes(),raw)
                pause.assert_not_called()
                if timeout:
                    process.terminate.assert_called_once()
                else:
                    process.terminate.assert_not_called()
        with self.assertRaisesRegex(RuntimeError,'end marker is missing'):
            android_build.scoped_test_log(b'I CorAndroidTest: current-test\n','current-test','current-test-end')

    def test_android_recovered_log_requires_both_boundaries_and_continuous_overlap(self):
        start=b'I CorAndroidTest: current-test\n'
        end=b'I CorAndroidTest: current-test-end\n'
        lines=[f'I fixture: event-{index}\n'.encode() for index in range(16)]
        crash=(b'E AndroidRuntime: FATAL EXCEPTION: main\n'
               b'E AndroidRuntime: Process: org.clashofrust.android, PID: 42\n'
               b'E AndroidRuntime: java.lang.IllegalStateException: broken \xc0\n')
        raw=start+b''.join(lines)
        for replay, accepted in ((raw+crash+end,True),
                                 (b''.join(lines[4:])+crash+end,True),
                                 (b''.join(lines[10:])+crash+end,False),
                                 (b''.join(lines[4:])+crash,False)):
            with self.subTest(replay=replay,accepted=accepted):
                if accepted:
                    merged=android_build.merge_test_log(raw+b'partial record',replay,'current-test','current-test-end')
                    self.assertIn(b'\xc0',merged)
                    log=android_build.scoped_test_log(merged,'current-test','current-test-end')
                    self.assertEqual(len(android_build.runtime_crash_status(log,True)['application_crashes']),1)
                else:
                    with self.assertRaises(RuntimeError):
                        android_build.merge_test_log(raw,replay,'current-test','current-test-end')
        merged=android_build.merge_test_log(start+crash+b''.join(lines),start+b''.join(lines)+end,
                                            'current-test','current-test-end')
        self.assertIn(crash,merged)

    def test_android_log_stream_recovers_from_device_buffers_without_discarding_a_crash(self):
        for complete in (True,False):
            with self.subTest(complete=complete), tempfile.TemporaryDirectory() as temporary:
                report=Path(temporary)
                raw=b'I CorAndroidTest: current-test\nI fixture: before disconnect\n'
                replay=(raw if complete else b'overwritten buffer\n')+(
                    b'E RustPanic: panicked at fixture\nI CorAndroidTest: current-test-end\n')
                (report/'logcat.raw').write_bytes(raw)
                process=MagicMock()
                process.poll.return_value=1
                def invoke(command,timeout,binary=False):
                    if command[1]=='logcat':
                        self.assertTrue(binary)
                        return subprocess.CompletedProcess(command,0,replay,b'')
                    return subprocess.CompletedProcess(command,0,'','')
                with patch.object(android_build,'wait_adb_identity',return_value='2000'), \
                        patch.object(android_build,'record_adb_health'), \
                        patch.object(android_build,'adb_evidence_command',side_effect=invoke):
                    captured,error=android_build.finish_test_log(process,report,'current-test')
                self.assertEqual(error is None,complete)
                self.assertEqual((report/'logcat.raw').read_bytes(),raw)
                self.assertEqual((report/'logcat-recovery.raw').read_bytes(),replay)
                self.assertEqual(json.loads((report/'logcat-recovery-status.json').read_text())['recovered'],complete)
                if complete:
                    self.assertEqual(len(android_build.runtime_crash_status(captured,True)['application_crashes']),1)

    def test_android_log_stream_cleans_up_when_start_marker_cannot_be_written(self):
        with tempfile.TemporaryDirectory() as temporary:
            report=Path(temporary)
            process=MagicMock()
            process.poll.return_value=None
            process.wait.side_effect=[subprocess.TimeoutExpired([],5),0]
            with patch.object(android_build.subprocess,'Popen',return_value=process), \
                    patch.object(android_build.subprocess,'run',side_effect=subprocess.TimeoutExpired([],15)):
                with self.assertRaises(subprocess.TimeoutExpired):
                    android_build.start_test_log(report,'current-test')
            process.terminate.assert_called_once()
            process.kill.assert_called_once()

    def test_android_log_start_reconnects_only_for_transport_failures(self):
        for status, retries in ((255,True),(1,False)):
            with self.subTest(status=status), tempfile.TemporaryDirectory() as temporary:
                report=Path(temporary)
                first, second=MagicMock(),MagicMock()
                first.poll.return_value=None
                second.poll.return_value=None
                failure=subprocess.CalledProcessError(status,[],stderr='')
                with patch.object(android_build.subprocess,'Popen',side_effect=[first,second]) as spawn, \
                        patch.object(android_build.subprocess,'run',
                            side_effect=[failure,subprocess.CompletedProcess([],0,'','')]), \
                        patch.object(android_build,'wait_test_log_marker') as boundary, \
                        patch.object(android_build.time,'sleep'):
                    if retries:
                        self.assertIs(android_build.start_test_log(report,'boundary'),second)
                        boundary.assert_called_once_with(second,report,'boundary')
                    else:
                        with self.assertRaises(subprocess.CalledProcessError):
                            android_build.start_test_log(report,'boundary')
                        boundary.assert_not_called()
                self.assertEqual(spawn.call_count,2 if retries else 1)
                first.terminate.assert_called_once()

    def test_android_force_stop_retries_only_bounded_transport_errors(self):
        for status,attempts in ((255,2),(1,1)):
            with self.subTest(status=status):
                failure=subprocess.CalledProcessError(status,[],stderr='')
                with patch.object(android_build,'run',
                        side_effect=[failure,None]) as invoke, \
                        patch.object(android_build.time,'sleep'):
                    if status==255:
                        android_build.stop_app_before_test()
                    else:
                        with self.assertRaises(subprocess.CalledProcessError):
                            android_build.stop_app_before_test()
                self.assertEqual(invoke.call_count,attempts)
        with patch.object(android_build,'run',
                side_effect=subprocess.CalledProcessError(255,[],stderr='connection closed')) as invoke, \
                patch.object(android_build.time,'sleep'):
            with self.assertRaises(subprocess.CalledProcessError):
                android_build.stop_app_before_test()
        self.assertEqual(invoke.call_count,3)

    def test_android_protection_death_selects_only_the_api_36_cor_ci_emulator(self):
        with tempfile.TemporaryDirectory() as temporary, \
                patch.dict(os.environ, {'RUNNER_TEMP': str(Path(temporary).resolve())}):
            avd_path = Path(os.environ['RUNNER_TEMP'], 'cor-emulator/.android/avd/cor-ci.avd')
            avd_path.mkdir(parents=True)
            launch_file = avd_path / android_build.PROTECTION_DEATH_LAUNCH_FILE
            identity = 'a' * 32 + ':1'
            launch_file.write_text(identity+'\n')
            for values in (
                    ['physical-device'],
                    ['emulator-5554', '/home/user/personal/cor-ci.avd\nOK\n'],
                    ['emulator-5554', f'{avd_path}\nOK\n', '31\n'],
                    ['emulator-5554', f'{avd_path}\nOK\n', '36\n', 'b' * 32 + ':1'],
                    ['emulator-5554', f'{avd_path}\nOK\n', '36\n', identity, '2\n']):
                with self.subTest(values=values), \
                        patch.object(android_build.subprocess, 'check_output', side_effect=values) as probe:
                    with self.assertRaisesRegex(RuntimeError, 'cor-ci emulator'):
                        android_build.protection_death_device()
                    self.assertEqual(probe.call_count, len(values))
            device = [android_build.ADB, '-s', 'emulator-5554']
            sdk_probe = device + ['shell', 'getprop', 'ro.build.version.sdk']
            with patch.object(android_build.subprocess, 'check_output',
                              side_effect=['emulator-5554\n', f'{avd_path}\nOK\n',
                                           subprocess.TimeoutExpired(sdk_probe, 15), '36\n',
                                           identity, '1\n']) as probe, \
                    patch.object(android_build.time, 'sleep') as delay:
                self.assertEqual(android_build.protection_death_device(), (device, identity))
                delay.assert_called_once_with(1)
                self.assertEqual(probe.call_args_list[1].args[0], device + ['emu', 'avd', 'path'])
                self.assertEqual([request.args[0] for request in probe.call_args_list[2:4]],
                                 [sdk_probe, sdk_probe])
                self.assertEqual(probe.call_args_list[4].args[0],
                                 device + ['shell', 'cat', android_build.PROTECTION_DEATH_GUEST_LAUNCH])
                self.assertEqual(probe.call_args.args[0], device + android_build.PROTECTION_DEATH_BOOT_COUNT)
            launch_file.write_text('b' * 32 + ':1')
            with patch.object(android_build.subprocess, 'check_output',
                              return_value=f'{avd_path}\nOK\n') as probe:
                with self.assertRaisesRegex(RuntimeError, 'current API 36 cor-ci emulator launch'):
                    android_build.protection_death_device(device, launch_identity=identity)
                probe.assert_called_once_with(device + ['emu', 'avd', 'path'], text=True, timeout=15)
            with patch.object(android_build.subprocess, 'check_output') as probe:
                with self.assertRaisesRegex(RuntimeError, 'emulator path changed'):
                    android_build.protection_death_device(
                        device, launch_identity=identity, expected_path=avd_path.parent/'other.avd')
                probe.assert_not_called()

    def test_android_protection_death_rejects_symlinks_at_each_avd_path_component(self):
        components = ('runner', 'cor-emulator', '.android', 'avd', 'cor-ci.avd')
        for index, component in enumerate(components):
            with self.subTest(component=component), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary).resolve()
                alias = root.joinpath(*components[:index+1])
                alias.parent.mkdir(parents=True, exist_ok=True)
                target = root/'personal'
                actual = target.joinpath(*components[index+1:])
                actual.mkdir(parents=True)
                try:
                    alias.symlink_to(target, target_is_directory=True)
                except (NotImplementedError, OSError) as error:
                    self.skipTest(f'Directory symlinks are unavailable: {error}')
                (actual/android_build.PROTECTION_DEATH_LAUNCH_FILE).write_text('a' * 32 + ':1')
                with patch.dict(os.environ, {'RUNNER_TEMP': str(root/'runner')}), \
                        patch.object(android_build.subprocess, 'check_output') as probe:
                    with self.assertRaisesRegex(RuntimeError, 'symbolic link'):
                        android_build.protection_death_device()
                    probe.assert_not_called()

    def test_android_protection_death_records_launch_only_after_guest_acknowledges_marker(self):
        with tempfile.TemporaryDirectory() as temporary:
            avd_path = Path(temporary)
            launch_file = avd_path/android_build.PROTECTION_DEATH_LAUNCH_FILE
            device = [android_build.ADB, '-s', 'emulator-5554']
            token = 'a' * 32
            identity = token + ':1'
            with patch.object(android_build, 'cor_ci_device', return_value=device) as select, \
                    patch.object(android_build.uuid, 'uuid4', return_value=android_build.uuid.UUID(hex=token)), \
                    patch.object(android_build.subprocess, 'check_output', return_value='1\n') as boot_probe, \
                    patch.object(android_build, 'run') as run:
                run.side_effect = subprocess.TimeoutExpired([], 15)
                with self.assertRaises(subprocess.TimeoutExpired):
                    android_build.record_protection_death_launch(avd_path, device)
                self.assertFalse(launch_file.exists())
                run.side_effect = None
                android_build.record_protection_death_launch(avd_path, device)
                self.assertEqual(launch_file.read_text().strip(), identity)
                self.assertEqual(select.call_args_list, [call(avd_path, device), call(avd_path, device)])
                boot_probe.assert_called_with(device + android_build.PROTECTION_DEATH_BOOT_COUNT, text=True, timeout=15)
                run.assert_called_with(
                    device + ['shell', f'printf %s {identity} > {android_build.PROTECTION_DEATH_GUEST_LAUNCH}'],
                    timeout=15, capture_output=True, text=True)

    def test_android_protection_death_emulator_entry_records_a_fresh_launch_after_boot(self):
        device = [android_build.ADB, '-s', 'emulator-5554']
        for boot_fails in (False, True):
            with self.subTest(boot_fails=boot_fails), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary).resolve()
                avd_path = root/'cor-emulator/.android/avd/cor-ci.avd'
                avd_path.mkdir(parents=True)
                launch_file = avd_path/android_build.PROTECTION_DEATH_LAUNCH_FILE
                launch_file.write_text('old launch')

                def ready(*args):
                    self.assertFalse(launch_file.exists())
                    if boot_fails:
                        raise RuntimeError('boot failed')

                with patch.dict(os.environ, {'RUNNER_TEMP': str(root), 'ANDROID_HOME': str(root/'sdk')}), \
                        patch.object(sys, 'argv', ['android.py', 'emulator', '--arch', 'x64']), \
                        patch.object(android_build, 'ROOT', root), \
                        patch.object(android_build, 'prepare_sdk_manager', return_value=root/'tools'), \
                        patch.object(android_build, 'prepare_emulator',
                                     return_value=(root/'emulator', 'system-images;android-36;test;x86_64')), \
                        patch.object(android_build, 'sdk_emulator_for_avd', return_value=nullcontext()), \
                        patch.object(android_build, 'configure_emulator_storage'), \
                        patch.object(android_build.subprocess, 'Popen'), \
                        patch.object(android_build, 'run') as invoke, \
                        patch.object(android_build, 'wait_emulator_boot', side_effect=ready), \
                        patch.object(android_build, 'cor_ci_device', return_value=device) as select, \
                        patch.object(android_build, 'record_protection_death_launch') as record:
                    if boot_fails:
                        with self.assertRaisesRegex(RuntimeError, 'boot failed'):
                            android_build.main()
                        select.assert_not_called()
                        record.assert_not_called()
                    else:
                        android_build.main()
                        select.assert_called_once_with(avd_path)
                        record.assert_called_once_with(avd_path, device)
                        shell_calls = [request.args[0] for request in invoke.call_args_list
                                       if 'shell' in request.args[0]]
                        self.assertTrue(shell_calls)
                        self.assertTrue(all(command[:4] == device + ['shell'] for command in shell_calls))

    def test_android_protection_death_requires_signal_evidence_and_a_fresh_process(self):
        device = [android_build.ADB, '-s', 'emulator-5554']
        token = 'a' * 32
        prepared = (f'INSTRUMENTATION_STATUS: cor_death_prepared={token}:101\n'
                    'INSTRUMENTATION_STATUS_CODE: 2\n'
                    'INSTRUMENTATION_RESULT: shortMsg=Process crashed.\n'
                    'INSTRUMENTATION_CODE: 0\n')
        recovered = (f'INSTRUMENTATION_STATUS: cor_death_observed={token}:101:202\n'
                     'INSTRUMENTATION_STATUS_CODE: 2\n'
                     f'INSTRUMENTATION_STATUS: cor_death_tun={token}:202\n'
                     'INSTRUMENTATION_STATUS_CODE: 2\n'
                     'INSTRUMENTATION_STATUS_CODE: 0\n'
                     'INSTRUMENTATION_RESULT: stream=\n'
                     'OK (1 test)\n'
                     'INSTRUMENTATION_CODE: -1\n')
        for scenario, expected_error in (
                ('success', None), ('sticky-restart', None),
                ('wrong-token', 'expected process death'),
                ('ordinary-pass', 'expected process death'),
                ('transport-timeout', 'failed in prepareAndKill'),
                ('victim-still-running', 'original protection test PID'),
                ('pid-transport-error', 'original protection test PID'),
                ('same-pid', 'different process'),
                ('missing-exit-evidence', 'did not verify both'),
                ('missing-test-success', 'did not verify both'),
                ('missing-tun-evidence', 'did not verify both'),
                ('duplicate-tun-evidence', 'did not verify both'),
                ('wrong-tun-pid', 'did not verify both'),
                ('wrong-recovery-pid', 'did not verify both'),
                ('replacement-before-recovery', 'emulator launch changed'),
                ('failed-recovery', 'did not verify both')):
            with self.subTest(scenario=scenario), tempfile.TemporaryDirectory() as temporary:
                report = Path(temporary)
                status = {'schema': 1, 'passed': False}
                commands = []
                pids = iter(['101', '101' if scenario == 'same-pid' else '202'])
                verified = []

                def verify_device():
                    if (scenario == 'replacement-before-recovery' and commands
                            and commands[-1][4] == 'pidof'
                            and sum(cmd[4:6] == ['am', 'start'] for cmd in commands) == 2):
                        raise RuntimeError('emulator launch changed')
                    verified.append(len(commands))

                def invoke(command, **kwargs):
                    commands.append(command)
                    self.assertEqual(command[:4], device + ['shell'])
                    args = command[4:]
                    if args[:2] == ['pm', 'clear']:
                        return subprocess.CompletedProcess(command, 0, 'Success\n', '')
                    if args[:2] == ['am', 'start']:
                        return subprocess.CompletedProcess(command, 0, 'Status: ok\n', '')
                    if args[0] == 'pidof':
                        return subprocess.CompletedProcess(command, 0, next(pids)+'\n', '')
                    self.assertIn(args[:2], (['appops', 'set'], ['pm', 'grant']))
                    return subprocess.CompletedProcess(command, 0, '', '')

                def evidence(command, timeout):
                    commands.append(command)
                    self.assertEqual(command[:4], device + ['shell'])
                    if command[4] == 'pidof':
                        if scenario == 'pid-transport-error':
                            return subprocess.CompletedProcess(command, 1, '', 'error: device offline')
                        if scenario in ('victim-still-running', 'sticky-restart'):
                            return subprocess.CompletedProcess(command, 0,
                                '101\n' if scenario == 'victim-still-running' else '202\n', '')
                        return subprocess.CompletedProcess(command, 1, '', '')
                    self.assertEqual(command[4:9], ['am', 'instrument', '-w', '-r', '--no-restart'])
                    self.assertEqual(command[command.index('death_token')+1], token)
                    if command[command.index('class')+1].endswith('#prepareAndKill'):
                        if scenario == 'transport-timeout':
                            return subprocess.CompletedProcess(command, 255, prepared, 'ADB command timed out')
                        output = {'wrong-token': prepared.replace(token, 'b' * 32),
                                  'ordinary-pass': prepared + 'OK (1 test)\n'}.get(scenario, prepared)
                    else:
                        self.assertEqual(command[command.index('death_pid')+1], '101')
                        output = {'missing-exit-evidence': 'OK (1 test)\nINSTRUMENTATION_CODE: -1\n',
                                  'missing-test-success': recovered.replace('INSTRUMENTATION_STATUS_CODE: 0\n', ''),
                                  'missing-tun-evidence': recovered.replace(
                                      f'INSTRUMENTATION_STATUS: cor_death_tun={token}:202\n', ''),
                                  'duplicate-tun-evidence': recovered + (
                                      f'INSTRUMENTATION_STATUS: cor_death_tun={token}:202\n'),
                                  'wrong-tun-pid': recovered.replace(f'cor_death_tun={token}:202',
                                                                      f'cor_death_tun={token}:303'),
                                  'wrong-recovery-pid': recovered.replace(':202', ':303'),
                                  'failed-recovery': recovered + 'FAILURES!!!\n'}.get(scenario, recovered)
                    return subprocess.CompletedProcess(command, 0, output, '')

                with patch.object(android_build, 'run', side_effect=invoke), \
                        patch.object(android_build, 'adb_evidence_command', side_effect=evidence), \
                        patch.object(android_build.uuid, 'uuid4', return_value=android_build.uuid.UUID(hex=token)):
                    if expected_error:
                        with self.assertRaisesRegex(RuntimeError, expected_error):
                            android_build.test_protection_process_death(device, report, status, verify_device)
                    else:
                        android_build.test_protection_process_death(device, report, status, verify_device)
                self.assertEqual(verified, list(range(len(commands))))
                phases = [cmd for cmd in commands if 'instrument' in cmd]
                self.assertTrue(phases)
                self.assertFalse(any('force-stop' in cmd for cmd in commands))
                self.assertEqual(sum(cmd[4:6] == ['pm', 'clear'] for cmd in commands), 1)
                self.assertFalse(status['passed'])
                self.assertEqual(status.get('recovery_verified', False), expected_error is None)
                self.assertEqual(status.get('tun_verified', False), expected_error is None)
                if scenario == 'transport-timeout':
                    self.assertEqual((report/'prepareAndKill.txt').read_text(), prepared+'ADB command timed out')
                if scenario == 'replacement-before-recovery':
                    self.assertEqual(len(phases), 1)
                    self.assertTrue(status['prepare_terminated'])
                    self.assertEqual((report/'prepareAndKill.txt').read_text(), prepared)
                    self.assertFalse((report/'recoverAfterDeath.txt').exists())
                if not expected_error:
                    self.assertEqual((status['victim_pid'], status['recovery_pid']), (101, 202))
                    self.assertEqual(len(phases), 2)
                    self.assertEqual(commands[commands.index(phases[0])+1][4], 'pidof')
                    self.assertTrue((report/'recoverAfterDeath.txt').is_file())
                elif not status.get('prepare_terminated'):
                    self.assertEqual(len(phases), 1)
                    self.assertFalse((report/'recoverAfterDeath.txt').exists())

    def test_android_protection_death_origin_is_local_and_closes_after_failure(self):
        with self.assertRaisesRegex(RuntimeError, 'fixture failure'):
            with android_build.protection_death_origin(port=0) as server:
                self.assertEqual(server.server_address[0], '127.0.0.1')
                url = f'http://127.0.0.1:{server.server_address[1]}/probe'
                with urllib.request.urlopen(url, timeout=5) as response:
                    self.assertEqual(response.read(), b'cor-android-network-ok')
                raise RuntimeError('fixture failure')
        self.assertEqual(server.fileno(), -1)

    def test_android_protection_death_origin_closes_active_connect_tunnels(self):
        def read_ok_headers(response):
            status = response.readline()
            self.assertTrue(status.startswith(b'HTTP/1.1 200 '), status)
            for line in iter(response.readline, b''):
                if line == b'\r\n':
                    return
            self.fail('Origin closed before sending complete headers')

        for phase_fails in (False, True):
            with self.subTest(phase_fails=phase_fails), contextlib.ExitStack() as clients:
                outcome = self.assertRaisesRegex(RuntimeError, 'fixture failure') if phase_fails else nullcontext()
                with outcome, android_build.protection_death_origin(port=0) as server:
                    responses = []
                    for held in (True, False):
                        connection = clients.enter_context(socket.create_connection(server.server_address, timeout=2))
                        response = clients.enter_context(connection.makefile('rb'))
                        responses.append(response)
                        connection.sendall(b'CONNECT 198.51.100.1:18081 HTTP/1.1\r\n'
                                           b'Host: 198.51.100.1:18081\r\n\r\n')
                        read_ok_headers(response)
                        if held:
                            connection.sendall(b'GET /hold HTTP/1.1\r\nHost: 198.51.100.1\r\n'
                                               b'Connection: close\r\nContent-Length: 1\r\n\r\n')
                            read_ok_headers(response)
                            expected = b'cor-android-network-ok'
                            self.assertEqual(response.read(len(expected)), expected)
                    if phase_fails:
                        raise RuntimeError('fixture failure')
                self.assertEqual(server.fileno(), -1)
                for response in responses:
                    self.assertEqual(response.read(1), b'')

    def test_android_protection_death_only_keeps_instrumentation_and_report_separate(self):
        device = [android_build.ADB, '-s', 'emulator-5554']
        token = 'a' * 32
        avd_path = Path('/runner/cor-ci.avd')
        events = []

        @contextmanager
        def origin():
            events.append('bind')
            yield
            self.assertFalse(json.loads(receipt.read_text())['passed'])
            events.append('release')

        with tempfile.TemporaryDirectory() as temporary, \
                patch.object(android_build, 'ROOT', Path(temporary)), \
                patch.object(android_build, 'cor_ci_avd_path', return_value=avd_path), \
                patch.object(android_build, 'protection_death_device', return_value=(device, token)) as verify, \
                patch.object(android_build, 'device_property', return_value='36') as property_probe, \
                patch.object(android_build, 'start_test_log') as start_log, \
                patch.object(android_build, 'finish_test_log', return_value=('', None)) as finish_log, \
                patch.object(android_build, 'stop_app_before_test') as force_stop, \
                patch.object(android_build, 'protection_death_origin', side_effect=origin), \
                patch.object(android_build, 'test_protection_process_death') as death, \
                patch.object(android_build.subprocess, 'run',
                             return_value=subprocess.CompletedProcess([], 0, 'Success\n', '')) as evidence:
            app = Path(temporary, 'app.apk')
            test = Path(temporary, 'test.apk')
            report = Path(temporary, 'target/android-report/x64/protection-process-death')
            receipt = report/'process-death-status.json'

            def check_receipt(command, **kwargs):
                self.assertFalse(json.loads(receipt.read_text())['passed'])
                self.assertEqual(events[0], 'bind')
                self.assertNotIn('release', events)
                events.append(command)
                return evidence.return_value

            evidence.side_effect = check_receipt
            verified = []

            def guard(*args, **kwargs):
                verified.append(len(events))
                return device, token

            verify.side_effect = guard
            android_build.test('x64', app, test, protection_death_only=True)
            self.assertEqual(events[1:3], [device + ['install', '-r', path] for path in (app, test)])
            self.assertEqual(events[-1], 'release')
            self.assertTrue(all(index in verified for index in range(1, len(events)-1)))
            self.assertEqual(start_log.call_args.args[0], report)
            verifier = death.call_args.args[3]
            self.assertEqual(start_log.call_args.kwargs, {'adb': device, 'verify_device': verifier})
            self.assertEqual(finish_log.call_args.kwargs, {'adb': device, 'verify_device': verifier})
            self.assertTrue(all(request.kwargs == {'adb': device} for request in property_probe.call_args_list))
            self.assertEqual(verify.call_args_list[0], call(expected_path=avd_path))
            self.assertTrue(all(request == call(device, launch_identity=token, expected_path=avd_path)
                                for request in verify.call_args_list[1:]))
            self.assertEqual(death.call_args.args[:2], (device, report))
            force_stop.assert_not_called()
            self.assertTrue(all(request.args[0][:4] == device + ['shell'] for request in evidence.call_args_list[2:]))
            self.assertTrue(all(request.kwargs['timeout'] == 60 for request in evidence.call_args_list[:2]))
            self.assertTrue(all(request.kwargs['timeout'] == 15 for request in evidence.call_args_list[2:]))
            self.assertTrue(json.loads(receipt.read_text())['passed'])

    def test_android_protection_death_keeps_report_locked_until_final_receipt(self):
        device = [android_build.ADB, '-s', 'emulator-5554']
        origin_closed = False
        interleaved = False
        write_json = android_build.write_json

        @contextmanager
        def origin():
            nonlocal origin_closed
            origin_closed = False
            yield
            origin_closed = True

        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            report = root/'target/android-report/x64/protection-process-death'
            receipt = report/'process-death-status.json'
            install_report = report/'install-app.txt'

            def test_once():
                android_build.test('x64', protection_death_only=True)

            def write_receipt(path, value):
                nonlocal interleaved
                if path == receipt and value['passed'] and not interleaved:
                    self.assertTrue(origin_closed)
                    interleaved = True
                    outstanding_receipt = receipt.read_bytes()
                    outstanding_install = install_report.read_bytes()
                    with self.assertRaisesRegex(RuntimeError, 'already using the report directory'):
                        test_once()
                    self.assertEqual(receipt.read_bytes(), outstanding_receipt)
                    self.assertEqual(install_report.read_bytes(), outstanding_install)
                write_json(path, value)

            with patch.object(android_build, 'ROOT', root), \
                    patch.object(android_build, 'protection_death_origin', side_effect=origin) as start_origin, \
                    patch.object(android_build, 'cor_ci_avd_path', return_value=root), \
                    patch.object(android_build, 'protection_death_device', return_value=(device, 'a' * 32)), \
                    patch.object(android_build, 'adb_evidence_command', side_effect=[
                        subprocess.CompletedProcess([], 0, output, '')
                        for output in ('first install', 'first test install',
                                       'second install', 'second test install')
                    ]), \
                    patch.object(android_build, 'device_property', return_value='36'), \
                    patch.object(android_build, 'start_test_log'), \
                    patch.object(android_build, 'test_protection_process_death'), \
                    patch.object(android_build, 'collect_protection_death_evidence'), \
                    patch.object(android_build, 'cleanup_protection_death'), \
                    patch.object(android_build, 'write_json', side_effect=write_receipt):
                test_once()
                self.assertTrue(interleaved)
                start_origin.assert_called_once()
                self.assertTrue(json.loads(receipt.read_text())['passed'])
                self.assertEqual(install_report.read_text(), 'first install')

                test_once()
                self.assertEqual(start_origin.call_count, 2)
                self.assertTrue(json.loads(receipt.read_text())['passed'])
                self.assertEqual(install_report.read_text(), 'second install')

    def test_android_protection_death_report_lock_releases_after_abrupt_exit(self):
        with tempfile.TemporaryDirectory() as temporary:
            report = Path(temporary)/'report'
            command = [
                sys.executable, '-c',
                'import os, sys\n'
                'from pathlib import Path\n'
                'from android import protection_death_report_lock\n'
                'with protection_death_report_lock(Path(sys.argv[1])):\n'
                '    os._exit(23)\n',
                str(report),
            ]
            result = subprocess.run(command, cwd=Path(android_build.__file__).parent,
                                    capture_output=True, text=True, timeout=15)
            self.assertEqual(result.returncode, 23, result.stderr)
            with android_build.protection_death_report_lock(report):
                with self.assertRaisesRegex(RuntimeError, 'already using the report directory'):
                    with android_build.protection_death_report_lock(report):
                        self.fail('The held report lock admitted a second run')

    def test_android_protection_death_records_origin_shutdown_failure(self):
        device = [android_build.ADB, '-s', 'emulator-5554']
        error = OSError('fixture origin shutdown failed')

        @contextmanager
        def origin():
            yield
            cleanup.assert_called_once()
            raise error

        with tempfile.TemporaryDirectory() as temporary:
            report = Path(temporary)
            with patch.object(android_build, 'protection_death_origin', side_effect=origin) as start_origin, \
                    patch.object(android_build, 'cor_ci_avd_path', return_value=report), \
                    patch.object(android_build, 'protection_death_device', return_value=(device, 'a' * 32)), \
                    patch.object(android_build, 'adb_evidence_command',
                                 return_value=subprocess.CompletedProcess([], 0, 'Success\n', '')), \
                    patch.object(android_build, 'device_property', return_value='36'), \
                    patch.object(android_build, 'start_test_log'), \
                    patch.object(android_build, 'test_protection_process_death'), \
                    patch.object(android_build, 'collect_protection_death_evidence'), \
                    patch.object(android_build, 'cleanup_protection_death') as cleanup:
                with self.assertRaises(OSError) as failure:
                    android_build.run_protection_death_test(Path('app.apk'), Path('test.apk'), report)
                self.assertIs(failure.exception, error)
                receipt = report/'process-death-status.json'
                status = json.loads(receipt.read_text())
                self.assertFalse(status['passed'])
                self.assertEqual(status['error'], str(error))
                self.assertFalse(list(report.glob('origin-failure-*.json')))

                start_origin.side_effect = None
                start_origin.return_value = nullcontext()
                android_build.run_protection_death_test(Path('app.apk'), Path('test.apk'), report)
                self.assertTrue(json.loads(receipt.read_text())['passed'])

    def test_android_protection_death_port_conflict_invalidates_stale_success_and_preserves_evidence(self):
        origin = android_build.protection_death_origin
        with tempfile.TemporaryDirectory() as temporary, origin(port=0) as active:
            report = Path(temporary)
            receipt = report/'process-death-status.json'
            previous_status = '{"passed": true, "serial": "emulator-5554"}'
            receipt.write_text(previous_status)
            prepared = report/'prepareAndKill.txt'
            prepared.write_text('previous run evidence')
            logcat = report/'logcat.raw'
            logcat.write_bytes(b'previous logcat evidence')

            def bind_occupied_origin():
                self.assertEqual(json.loads(receipt.read_text()), {'schema': 1, 'passed': False})
                return origin(port=active.server_port)

            with patch.object(android_build, 'protection_death_origin',
                              side_effect=bind_occupied_origin) as start_origin, \
                    patch.object(android_build, 'protection_death_device') as verify, \
                    patch.object(android_build, 'adb_evidence_command') as adb, \
                    patch.object(android_build, 'cleanup_protection_death') as cleanup:
                with android_build.protection_death_report_lock(report):
                    with self.assertRaisesRegex(RuntimeError, 'already using the report directory'):
                        android_build.run_protection_death_test(Path('app.apk'), Path('test.apk'), report)
                    start_origin.assert_not_called()
                    self.assertEqual(receipt.read_text(), previous_status)
                    self.assertFalse(list(report.glob('origin-failure-*.json')))
                with self.assertRaises(OSError) as failure:
                    android_build.run_protection_death_test(Path('app.apk'), Path('test.apk'), report)
                start_origin.assert_called_once()
                verify.assert_not_called()
                adb.assert_not_called()
                cleanup.assert_not_called()
            status = json.loads(receipt.read_text())
            self.assertFalse(status['passed'])
            self.assertEqual(status['error'], str(failure.exception))
            self.assertNotIn('serial', status)
            self.assertEqual(prepared.read_text(), 'previous run evidence')
            self.assertEqual(logcat.read_bytes(), b'previous logcat evidence')
            origin_failure, = report.glob('origin-failure-*.json')
            self.assertEqual(json.loads(origin_failure.read_text()), status)
            with urllib.request.urlopen(f'http://127.0.0.1:{active.server_port}/probe', timeout=5) as response:
                self.assertEqual(response.read(), b'cor-android-network-ok')

    def test_android_protection_death_invalidates_stale_success_before_preparation(self):
        device = [android_build.ADB, '-s', 'emulator-5554']
        token = 'a' * 32
        for prerequisite in ('guard', 'first install', 'replacement before second install',
                             'second install timeout', 'properties', 'log startup'):
            with self.subTest(prerequisite=prerequisite), tempfile.TemporaryDirectory() as temporary:
                report = Path(temporary, 'target/android-report/x64/protection-process-death')
                receipt = report/'process-death-status.json'
                report.mkdir(parents=True)
                receipt.write_text('{"passed": true}')
                previous_reports = ('recoverAfterDeath.txt', 'runtime-status.json',
                                    'device.json', 'logcat.txt', 'connectivity.txt')
                for name in previous_reports:
                    (report/name).write_text('previous result')
                (report/'unrelated.txt').write_text('keep')
                error = RuntimeError(prerequisite)
                with patch.object(android_build, 'ROOT', Path(temporary)), \
                        patch.object(android_build, 'protection_death_origin', return_value=nullcontext()), \
                        patch.object(android_build, 'cor_ci_avd_path', return_value=report), \
                        patch.object(android_build, 'protection_death_device', return_value=(device, token)) as guard, \
                        patch.object(android_build, 'adb_evidence_command',
                                     return_value=subprocess.CompletedProcess([], 0, 'Success\n', '')) as install, \
                        patch.object(android_build, 'device_property', return_value='36') as prop, \
                        patch.object(android_build, 'start_test_log') as start_log, \
                        patch.object(android_build, 'cleanup_protection_death') as cleanup:
                    if prerequisite == 'guard':
                        guard.side_effect = error
                    elif prerequisite == 'first install':
                        install.side_effect = error
                    elif prerequisite == 'replacement before second install':
                        guard.side_effect = [(device, token), (device, token), error]
                    elif prerequisite == 'second install timeout':
                        install.side_effect = [
                            install.return_value,
                            subprocess.CompletedProcess([], 255, 'Installing\n', 'ADB command timed out after 60s'),
                        ]
                    elif prerequisite == 'properties':
                        prop.side_effect = error
                    else:
                        start_log.side_effect = error
                    with self.assertRaises(RuntimeError) as failure:
                        android_build.test('x64', protection_death_only=True)
                    if prerequisite == 'second install timeout':
                        error = failure.exception
                        self.assertIn('install-test.txt', str(error))
                        self.assertEqual((report/'install-test.txt').read_text(),
                                         'Installing\nADB command timed out after 60s')
                    else:
                        self.assertIs(failure.exception, error)
                    if prerequisite == 'replacement before second install':
                        install.assert_called_once()
                        self.assertEqual((report/'install-app.txt').read_text(), 'Success\n')
                    cleanup.assert_not_called()
                for name in previous_reports:
                    if name == 'device.json' and prerequisite == 'log startup':
                        self.assertNotEqual((report/name).read_text(), 'previous result')
                    else:
                        self.assertFalse((report/name).exists(), name)
                self.assertEqual((report/'unrelated.txt').read_text(), 'keep')
                self.assertEqual(json.loads(receipt.read_text())['error'], str(error))
                self.assertFalse(json.loads(receipt.read_text())['passed'])

    def test_android_protection_death_keeps_original_error_and_cleans_after_evidence(self):
        device = [android_build.ADB, '-s', 'emulator-5554']
        token = 'a' * 32
        package = 'org.clashofrust.android'
        for scenario in ('phase fails', 'log boundary fails', 'native runtime fails',
                         'diagnostics fail', 'launch changed before diagnostics', 'launch changed during cleanup'):
            with self.subTest(scenario=scenario), tempfile.TemporaryDirectory() as temporary:
                report = Path(temporary)
                original = RuntimeError('phase failed')
                captured = RuntimeError('log boundary failed') if scenario == 'log boundary fails' else None
                log = 'Android startup: failed' if scenario == 'native runtime fails' else ''
                commands = []
                cleanup_commands = [
                    ['am', 'force-stop', package], ['pm', 'clear', package],
                    ['appops', 'set', package, 'ACTIVATE_VPN', 'default'],
                    ['pm', 'revoke', package, 'android.permission.POST_NOTIFICATIONS'],
                ]
                collecting = False

                def verify(*args, **kwargs):
                    after_installs = len(commands) == 2
                    if ((scenario == 'launch changed before diagnostics' and after_installs and collecting)
                            or (scenario == 'launch changed during cleanup' and commands
                                and commands[-1][4:] == cleanup_commands[0])):
                        raise RuntimeError('launch changed')
                    return device, token

                def finish_log(*args, **kwargs):
                    nonlocal collecting
                    collecting = True
                    return log, captured

                def invoke(command, **kwargs):
                    commands.append(command)
                    if ((scenario in ('phase fails', 'diagnostics fail') and command[-1] == 'connectivity')
                            or (scenario == 'phase fails' and command[-1] == package)):
                        raise subprocess.TimeoutExpired(command, 15, output=b'partial output', stderr=b'partial error')
                    return subprocess.CompletedProcess(command, 0, 'Success\n', '')

                with patch.object(android_build, 'cor_ci_avd_path', return_value=report), \
                        patch.object(android_build, 'protection_death_device', side_effect=verify), \
                        patch.object(android_build, 'device_property', return_value='36'), \
                        patch.object(android_build, 'start_test_log'), \
                        patch.object(android_build, 'finish_test_log', side_effect=finish_log), \
                        patch.object(android_build, 'protection_death_origin', return_value=nullcontext()), \
                        patch.object(android_build, 'test_protection_process_death',
                                     side_effect=original if scenario == 'phase fails' else None), \
                        patch.object(android_build.subprocess, 'run', side_effect=invoke):
                    with self.assertRaises(RuntimeError) as failure:
                        android_build.run_protection_death_test(Path('app.apk'), Path('test.apk'), report)
                self.assertTrue(all(command[:4] == device + ['shell'] for command in commands[2:]))
                status = json.loads((report/'process-death-status.json').read_text())
                self.assertFalse(status['passed'])
                cleanup = json.loads((report/'cleanup-status.json').read_text())
                if scenario == 'launch changed before diagnostics':
                    self.assertEqual(cleanup['commands'], {})
                    self.assertEqual(cleanup['blocked_command'], 'force_stop')
                    self.assertEqual(len(commands), 2)
                    self.assertIn('launch changed', status['error'])
                    continue
                self.assertEqual(commands[2:2+len(android_build.ANDROID_TEST_DIAGNOSTICS)],
                    [device + ['shell', *command] for command in android_build.ANDROID_TEST_DIAGNOSTICS.values()])
                if scenario == 'launch changed during cleanup':
                    self.assertEqual(list(cleanup['commands']), ['force_stop'])
                    self.assertTrue(cleanup['commands']['force_stop']['passed'])
                    self.assertEqual(cleanup['blocked_command'], 'clear_fixture')
                    self.assertEqual(commands[-1], device + ['shell', *cleanup_commands[0]])
                    self.assertIn('launch changed', status['error'])
                    continue
                self.assertEqual(commands[-4:], [device + ['shell', *command] for command in cleanup_commands])
                if scenario == 'phase fails':
                    self.assertIs(failure.exception, original)
                    self.assertTrue(any('diagnostics failed' in note for note in status['notes']))
                    self.assertTrue(any('cleanup failed' in note for note in status['notes']))
                    self.assertIn('partial output', (report/'connectivity.txt').read_text())
                    self.assertIn('partial error', cleanup['commands']['force_stop']['stderr'])
                    self.assertTrue(cleanup['commands']['notifications']['passed'])
                elif captured is not None:
                    self.assertIn('log boundary failed', status['error'])
                elif scenario == 'diagnostics fail':
                    self.assertIn('connectivity diagnostics failed', status['error'])
                    self.assertTrue(cleanup['passed'])
                else:
                    self.assertIn('Native Android UI/runtime failed', status['error'])

    def test_android_timeout_records_the_stacks_of_the_running_test(self):
        for pid, expected in (('4321\n', ['-b', '-j']), ('', [])):
            with self.subTest(pid=pid), tempfile.TemporaryDirectory() as temporary:
                report = Path(temporary)
                flags = []
                def invoke(command, timeout):
                    if 'pidof' in command:
                        return subprocess.CompletedProcess(command, 0 if pid else 1, pid, '')
                    self.assertEqual(command[1:5], ['shell', 'su', '0', 'debuggerd'])
                    self.assertEqual(command[6], '4321')
                    flags.append(command[5])
                    return subprocess.CompletedProcess(command, 0, f'stack {command[5]}\n', '')
                with patch.object(android_build, 'adb_evidence_command', side_effect=invoke):
                    android_build.record_stalled_app(report, 'case-round-1')
                self.assertEqual(flags, expected)
                saved = (report/'case-round-1-threads.txt').read_text()
                for flag in expected:
                    self.assertIn(f'stack {flag}', saved)

    def test_android_origin_tells_an_accepted_connection_from_an_answered_request(self):
        import http.server
        import urllib.request
        accepted = []
        server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), android_build.network_origin_handler(accepted))
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            address = server.server_address
            with socket.create_connection(address, timeout=5):
                deadline = time.monotonic() + 5
                while not accepted and time.monotonic() < deadline:
                    time.sleep(0.01)
                self.assertEqual([entry['requests'] for entry in accepted], [0])
                opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
                with opener.open(f'http://127.0.0.1:{address[1]}/probe', timeout=5) as response:
                    self.assertEqual(response.read(), b'cor-android-network-ok')
            self.assertEqual(sorted(entry['requests'] for entry in accepted), [0, 1])
        finally:
            server.shutdown()
            server.server_close()
            worker.join(5)

    def test_android_protection_death_timeout_preserves_text_and_raw_adb_output(self):
        command = [android_build.ADB, 'shell', 'am', 'instrument']
        for binary in (False, True):
            with self.subTest(binary=binary), patch.object(android_build.subprocess, 'run',
                    side_effect=subprocess.TimeoutExpired(command, 15, output=b'prepared\n\xff', stderr=b'warning')):
                result = android_build.adb_evidence_command(command, 15, binary=binary)
                self.assertEqual(result.returncode, 255)
                self.assertEqual(result.stdout, b'prepared\n\xff' if binary else 'prepared\n\ufffd')
                notice = 'warning\nADB command timed out after 15s'
                self.assertEqual(result.stderr, notice.encode() if binary else notice)

    def test_android_protection_death_log_markers_require_the_original_launch(self):
        device = [android_build.ADB, '-s', 'emulator-5554']
        error = RuntimeError('emulator launch changed')
        with tempfile.TemporaryDirectory() as temporary:
            report = Path(temporary)
            process = MagicMock()
            process.poll.return_value = None
            with patch.object(android_build.subprocess, 'Popen', return_value=process), \
                    patch.object(android_build, 'run') as mark, \
                    patch.object(android_build, 'stop_test_log') as stop:
                verify = MagicMock(side_effect=[None, error])
                with self.assertRaisesRegex(RuntimeError, 'emulator launch changed'):
                    android_build.start_test_log(report, 'phase', adb=device, verify_device=verify)
                mark.assert_not_called()
                stop.assert_called_once_with(process)

            raw = b'CorAndroidTest: phase\nprior device evidence\n'
            (report/'logcat.raw').write_bytes(raw)
            with patch.object(android_build, 'run') as mark, \
                    patch.object(android_build, 'stop_test_log'), \
                    patch.object(android_build, 'record_adb_health'), \
                    patch.object(android_build, 'wait_adb_identity', return_value='2000'), \
                    patch.object(android_build, 'adb_evidence_command') as replay:
                verify = MagicMock(side_effect=error)
                output, boundary_error = android_build.finish_test_log(
                    process, report, 'phase', adb=device, verify_device=verify)
                mark.assert_not_called()
                replay.assert_not_called()
                self.assertEqual(verify.call_count, 2)
                self.assertIs(boundary_error, error)
                self.assertEqual(output, raw.decode())
                self.assertEqual((report/'logcat.raw').read_bytes(), raw)
                self.assertIn(str(error), (report/'logcat-recovery.txt').read_text())

    def test_android_log_stream_requires_a_captured_start_marker_before_running_tests(self):
        with tempfile.TemporaryDirectory() as temporary:
            report=Path(temporary)
            process=MagicMock()
            process.poll.return_value=None
            with patch.object(android_build.subprocess,'Popen',return_value=process), \
                    patch.object(android_build.subprocess,'run'), \
                    patch.object(android_build.time,'monotonic',side_effect=[0,31]):
                with self.assertRaisesRegex(RuntimeError,'did not capture its marker'):
                    android_build.start_test_log(report,'current-test')
            process.terminate.assert_called_once()

    def test_android_input_method_preparation_never_mutates_a_physical_or_other_api_device(self):
        for values in (('0','1','31'),('1','0','31'),('1','1','36')):
            with self.subTest(properties=values), tempfile.TemporaryDirectory() as temporary:
                with patch.object(android_build.subprocess,'check_output',side_effect=values), \
                        patch.object(android_build.subprocess,'run') as invoke:
                    if values[2]=='31':
                        with self.assertRaisesRegex(RuntimeError,'debuggable API 31 emulator'):
                            android_build.prepare_emulator_input_method(Path(temporary))
                    else:
                        android_build.prepare_emulator_input_method(Path(temporary))
                invoke.assert_not_called()

    def test_android_input_method_preparation_keeps_a_different_keyboard_unchanged(self):
        with tempfile.TemporaryDirectory() as temporary:
            with patch.object(android_build.subprocess,'check_output',
                              side_effect=['1','1','31','com.example.ime/.Keyboard']), \
                    patch.object(android_build.subprocess,'run') as invoke:
                android_build.prepare_emulator_input_method(Path(temporary))
            invoke.assert_not_called()

    def test_android_input_method_preparation_preserves_identity_and_rejects_incomplete_setup(self):
        service='com.google.android.inputmethod.latin/com.android.inputmethod.latin.LatinIME'
        for reset_ok in (True,False):
            with self.subTest(reset_ok=reset_ok), tempfile.TemporaryDirectory() as temporary:
                report=Path(temporary)
                def invoke(command, **kwargs):
                    output=(b'approved Gboard version' if command[1:3]==['shell','dumpsys']
                            else 'Success\n' if reset_ok else 'Failed\n')
                    return subprocess.CompletedProcess(command,0,output,
                                                       b'' if isinstance(output,bytes) else '')
                with patch.object(android_build.subprocess,'check_output',
                                  side_effect=['1','1','31',service,service]), \
                        patch.object(android_build.subprocess,'run',side_effect=invoke) as execute:
                    if reset_ok:
                        android_build.prepare_emulator_input_method(report)
                    else:
                        with self.assertRaisesRegex(RuntimeError,'Could not prepare'):
                            android_build.prepare_emulator_input_method(report)
                record=json.loads((report/'input-method-setup.json').read_text())
                self.assertEqual(record['complete'],reset_ok)
                self.assertTrue(record['before_application_tests'])
                self.assertEqual(record['input_method'],service)
                self.assertEqual((report/'input-method-package-before-setup.txt').read_bytes(),
                                 b'approved Gboard version')
                mutations=[call.args[0][1:] for call in execute.call_args_list][1:]
                self.assertEqual(mutations[0],['shell','pm','clear','com.google.android.inputmethod.latin'])
                self.assertEqual(len(mutations),3 if reset_ok else 1)

    def test_android_native_ime_control_never_resets_a_physical_or_other_api_device(self):
        for values in (('0','1','31'),('1','0','31'),('1','1','36')):
            with self.subTest(properties=values), tempfile.TemporaryDirectory() as temporary:
                with patch.object(android_build.subprocess,'check_output',side_effect=values), \
                        patch.object(android_build.subprocess,'run') as invoke:
                    with self.assertRaisesRegex(RuntimeError,'debuggable API 31 emulator'):
                        android_build.platform_ime_control(Path(temporary),'com.example.ime/.Keyboard')
                invoke.assert_not_called()

    def test_android_native_ime_controls_preserve_crashes_without_replacing_production_results(self):
        crash=('E AndroidRuntime: FATAL EXCEPTION: main\n'
               'E AndroidRuntime: Process: com.example.ime, PID: 42\n'
               'E AndroidRuntime: java.lang.NullPointerException: native editor\n')
        with tempfile.TemporaryDirectory() as temporary:
            report=Path(temporary)
            def invoke(command, **kwargs):
                output='Success\n' if command[1:4]==['shell','pm','clear'] else b'evidence'
                return subprocess.CompletedProcess(command,0,output,'' if isinstance(output,str) else b'')
            with patch.object(android_build.subprocess,'check_output',side_effect=['1','1','31']), \
                    patch.object(android_build.subprocess,'run',side_effect=invoke) as execute, \
                    patch.object(android_build,'start_test_log'), \
                    patch.object(android_build,'finish_test_log',return_value=(crash,None)), \
                    patch.object(android_build,'pull_device_report'), \
                    patch.object(android_build.time,'monotonic',side_effect=[0,16,0,16]):
                android_build.platform_ime_control(report,'com.example.ime/.Keyboard')
            reset_commands=[call.args[0] for call in execute.call_args_list
                            if call.args[0][1:4]==['shell','pm','clear']]
            self.assertEqual(reset_commands,[[android_build.ADB,'shell','pm','clear','com.example.ime']]*2)
            for requests in (1,2):
                result=json.loads((report/'platform-control'/f'show-{requests}'/'result.json').read_text())
                self.assertEqual(len(result['crashes']),1)
                self.assertTrue(result['diagnostic_only'])
                self.assertFalse(result['replaces_production_result'])

    def test_android_preparation_uses_the_approved_sdk_and_skips_unused_package_tools(self):
        versions = build_inputs.android_versions()
        for package_only in (False, True):
            with self.subTest(package_only=package_only), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                sdk = root / 'sdk'
                output = root / 'environment'
                with patch.dict(os.environ, {'ANDROID_HOME': str(sdk), 'RUNNER_TEMP': str(root),
                                             'GITHUB_ENV': str(output)}), \
                        patch.object(android_build, 'install_sdk_packages') as install:
                    android_build.prepare_sdk(package_only=package_only)
                commands = [list(map(str, call.args[0])) for call in install.call_args_list]
                self.assertEqual(commands[0], [str(sdk / 'cmdline-tools/latest/bin/sdkmanager'),
                                               'cmdline-tools;' + versions['cmdline_tools']])
                self.assertEqual(commands[1][:7], [
                    str(sdk / 'cmdline-tools' / versions['cmdline_tools'] / 'bin/android'),
                    '--sdk='+str(sdk), 'sdk', 'install', '--force',
                    'platform-tools@'+versions['platform_tools'], 'build-tools/' + versions['build_tools'],
                ])
                if package_only:
                    self.assertEqual(len(commands[1]), 7)
                    self.assertFalse(output.exists())
                else:
                    self.assertEqual(commands[1][7:], ['platforms/android-' + versions['platform'],
                                                       'ndk/' + versions['ndk']])
                    self.assertEqual(output.read_text(), 'ANDROID_NDK_ROOT=' + str(sdk / 'ndk' / versions['ndk']) + '\n')

    def test_android_gradle_uses_the_approved_ndk_for_each_architecture(self):
        for arch, (abi, _, _, _) in android_build.ABIS.items():
            for debug in ('0', '1'):
                with self.subTest(arch=arch, debug=debug), \
                        patch.dict(os.environ, {'GITHUB_RUN_NUMBER': '42', 'RUNNER_DEBUG': debug}), \
                        patch.object(android_build, 'android_versions', return_value={'ndk': '30.0.12345678'}):
                    command = android_build.gradle('assembleRelease', arch=arch)
                self.assertIn('-PappNdkVersion=30.0.12345678', command)
                self.assertIn('-PappAbi=' + abi, command)
                self.assertEqual('--info' in command, debug == '1')
                self.assertEqual('-Dorg.gradle.deprecation.trace=true' in command, debug == '1')
                self.assertEqual(command[-1], 'assembleRelease')

    def test_android_maven_cache_copies_only_resolved_modules_and_verifies_offline(self):
        with tempfile.TemporaryDirectory() as temporary:
            home = Path(temporary) / 'gradle'
            cache = home / 'caches/modules-2'
            cache.mkdir(parents=True)
            (cache / 'interrupted-restore').touch()
            dependencies = {'files-2.1/artifact.jar', 'metadata-2.107/descriptor.bin'}

            def run_online(command, *, cwd, env):
                self.assertEqual(tuple(command[-3:]), android_build.GRADLE_BUILD_TASKS)
                online_home = Path(env['GRADLE_USER_HOME'])
                self.assertNotEqual(online_home, home)
                self.assertNotIn('--offline', command)
                for name in dependencies | {'modules-2.lock', 'gc.properties', '../transforms/result'}:
                    path = online_home / 'caches/modules-2' / name
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.touch()
                if download.call_count == 1:
                    return 1, 'Received status code 429 from server: Too Many Requests'
                return 0, ''

            def verify_offline(command, *, cwd):
                self.assertEqual(tuple(command[-3:]), android_build.GRADLE_BUILD_TASKS)
                self.assertIn('--offline', command)
                self.assertIn('clean', command)
                self.assertFalse((home / 'caches/transforms').exists())
                self.assertEqual({path.relative_to(cache).as_posix()
                                  for path in cache.rglob('*') if path.is_file()}, dependencies)
                (cache / 'modules-2.lock').touch()
                (cache / 'gc.properties').touch()

            with patch.dict(os.environ, {'GRADLE_USER_HOME': str(home), 'ANDROID_NDK_ROOT': '/ndk'}), \
                    patch.object(android_build, 'bind_core') as bind, \
                    patch.object(android_build, 'seed_resources') as seed, \
                    patch.object(android_build, 'streamed_command', side_effect=run_online) as download, \
                    patch.object(android_build, 'run', side_effect=verify_offline) as gradle_run, \
                    patch.object(android_build.random, 'uniform', return_value=23) as jitter, \
                    patch.object(android_build.time, 'sleep') as delay:
                android_build.prepare_maven_cache()
            self.assertEqual(bind.call_args.args[0], 'x64')
            self.assertEqual(bind.call_args.args[1]['ANDROID_NDK_HOME'], '/ndk')
            seed.assert_called_once_with()
            self.assertEqual(download.call_count, 2)
            self.assertEqual(download.call_args_list[0], download.call_args_list[1])
            jitter.assert_called_once_with(15, 45)
            delay.assert_called_once_with(23)
            gradle_run.assert_called_once()
            self.assertEqual({path.relative_to(cache).as_posix() for path in cache.rglob('*') if path.is_file()},
                             dependencies)

    def test_android_generated_resources_package_translations_and_remove_stale_locales(self):
        with tempfile.TemporaryDirectory() as temporary:
            android = Path(temporary)
            generated = android/'app/generated-res'
            stale = generated/'values-test'
            stale.mkdir(parents=True)
            (stale/'strings.xml').touch()
            with patch.object(android_build, 'ANDROID', android):
                android_build.seed_resources()
            source = build.ROOT/'translations/android/system'
            self.assertFalse(stale.exists())
            for catalog in source.glob('values*/strings.xml'):
                self.assertEqual((generated/catalog.relative_to(source)).read_bytes(), catalog.read_bytes())
            self.assertTrue((generated/'drawable-nodpi/app_logo.png').is_file())
            self.assertTrue((generated/'drawable-nodpi/notification_logo.png').is_file())

    def test_language_registry_has_bundled_platform_resources(self):
        translations = build.ROOT/'translations'
        entries = re.findall(
            r'^\s*\w+\s*=>\s*\("([^"]+)",\s*"[^"]+",\s*"([^"]*)",',
            (translations/'languages.rs').read_text(encoding='utf-8'), re.MULTILINE)
        self.assertGreaterEqual(len(entries), 2)
        windows_catalogs = (translations/'windows/nsis').glob('*.nsh')
        self.assertEqual({catalog.stem for catalog in windows_catalogs}, {tag for tag, _ in entries})
        slint_tags = {slint for _, slint in entries if slint}
        for directory, domain in (('desktop', 'clash-client-ui'), ('android', 'clash-android')):
            catalogs = (translations/directory/'slint').glob(f'*/LC_MESSAGES/{domain}.po')
            self.assertEqual({catalog.parent.parent.name for catalog in catalogs}, slint_tags)

        android = translations/'android/system'
        base_keys = {item.attrib['name'] for item in ET.parse(android/'values/strings.xml').getroot()}
        for tag, _ in entries:
            if tag == 'en':
                continue
            parts = tag.split('-')
            qualifiers = ['values-b+' + '+'.join(parts)]
            if len(parts) == 1:
                qualifiers.append(f'values-{tag}')
            if len(parts) == 2 and len(parts[1]) == 2:
                qualifiers.append(f'values-{parts[0]}-r{parts[1]}')
            catalogs = [android/qualifier/'strings.xml' for qualifier in qualifiers]
            with self.subTest(locale=tag):
                catalog = next((path for path in catalogs if path.is_file()), None)
                self.assertIsNotNone(catalog)
                translated_keys = {item.attrib['name'] for item in ET.parse(catalog).getroot()}
                self.assertEqual(translated_keys, base_keys)

    def test_migrated_rust_views_keep_translatable_text_in_catalogs(self):
        for path in (
            'apps/desktop/src/application/commands.rs',
            'apps/desktop/src/application/presentation.rs',
            'apps/android/native/src/application_routing.rs',
            'apps/android/native/src/application_routing_mode.rs',
            'apps/android/native/src/site_report.rs',
            'apps/cli/src/output/human/fields.rs',
            'apps/cli/src/output/human/lists.rs',
            'apps/cli/src/output/human/table.rs',
            'apps/cli/src/tui/form.rs',
            'apps/cli/src/tui/settings.rs',
            'crates/client-core/src/detection/ip/report.rs',
            'crates/client-core/src/detection/overview/presentation.rs',
            'crates/client-core/src/update/channel.rs',
            'crates/client-core/src/update/error.rs',
            'crates/client-runtime/src/update/install.rs',
        ):
            source = (build.ROOT/path).read_text(encoding='utf-8')
            production = source.split('\n#[cfg(test)]\nmod tests {', 1)[0]
            with self.subTest(path=path):
                self.assertNotRegex(production, r'\.\s*text\s*\(')

    def test_windows_installer_uses_complete_localized_messages(self):
        source = (build.ROOT/'installer/clash-of-rust.nsi').read_text(encoding='utf-8')
        catalogs = build.ROOT/'translations/windows/nsis'
        self.assertIn(
            r'!searchreplace INSTALLER_LANGUAGES "${__FILEDIR__}/../translations/windows/nsis" "/" "${COMPILER_PATH_SEPARATOR}"',
            source)
        includes = re.findall(
            r'^!include /CHARSET=UTF8 "\$\{INSTALLER_LANGUAGES\}\$\{COMPILER_PATH_SEPARATOR\}([^"/]+)\.nsh"$',
            source, re.M)
        self.assertCountEqual(includes, [catalog.stem for catalog in catalogs.glob('*.nsh')])
        self.assertEqual(includes[:1], ['en'])
        keys = set(re.findall(r'\$\((Installer\w+)\)', source))
        self.assertTrue(keys)
        for tag in includes:
            with self.subTest(tag=tag):
                catalog = (catalogs/f'{tag}.nsh').read_text(encoding='utf-8')
                languages = re.findall(r'^!insertmacro MUI_LANGUAGE "(\w+)"$', catalog, re.M)
                self.assertEqual(len(languages), 1)
                lang_id = '${LANG_' + languages[0].upper() + '}'
                self.assertIn(f'!insertmacro InstallerVersionInfo {lang_id} "', catalog)
                translated = re.findall(rf'^LangString (\w+) {re.escape(lang_id)} "', catalog, re.M)
                self.assertCountEqual(translated, keys)
                shortcuts = re.findall(r'^!define (INSTALLER_UNINSTALL_SHORTCUT_\w+) "', catalog, re.M)
                self.assertEqual(len(shortcuts), 1)
                shortcut = '${' + shortcuts[0] + '}'
                self.assertIn(f'LangString InstallerUninstallShortcut {lang_id} "{shortcut}"', catalog)
                self.assertIn(rf'Delete "$SMPROGRAMS\Clash of Rust\{shortcut}.lnk"', source)

    def test_android_ci_waits_for_one_maven_cache_and_builds_each_abi_offline(self):
        workflow = (build.ROOT / '.github/workflows/ci.yml').read_text()
        producer, matrix = workflow.split('\n  android_maven:\n')[1].split('\n  android:\n')
        matrix = matrix.split('\n  check:\n')[0]
        for arch in android_build.ABIS:
            self.assertIn(f'- arch: {arch}', matrix)
        self.assertIn('needs: [inputs, android_maven]', matrix)
        self.assertIn('build --arch ${{ matrix.arch }} --gradle-offline', matrix)
        self.assertIn('name: android-maven-dependencies', producer)
        self.assertIn('name: android-maven-dependencies', matrix)
        self.assertIn("hashFiles('.github/build-versions.json',", producer)
        for identity in ('**/*.gradle.kts', '**/gradle.properties', '**/gradle/*.toml',
                         '**/gradle/verification-metadata.xml', '**/gradle.lockfile'):
            self.assertIn(f'apps/android/{identity}', producer)
        self.assertNotIn('restore-keys:', producer)
        self.assertNotIn('actions/cache/save@', producer)
        # Entries saved before the compiler caches are the first ones evicted.
        budget = workflow.split('\n  cache_budget:\n')[1]
        self.assertIn('needs: [inputs, android_maven, android, check]', budget)
        self.assertIn("if: github.ref == 'refs/heads/main' && needs.android_maven.result == 'success'", budget)
        self.assertIn('key: ${{ needs.android_maven.outputs.cache_key }}', budget)
        self.assertLess(budget.index('CACHE_POLICY_SCRIPT'), budget.index('actions/cache/save@'))

    def test_android_sdk_bootstrap_prefers_the_native_cli_and_reuses_the_pinned_install(self):
        versions = build_inputs.android_versions()
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            sdk = root/'sdk'
            bootstrap = sdk/'cmdline-tools/latest/bin'
            bootstrap.mkdir(parents=True)
            (bootstrap/'android').touch()
            with patch.dict(os.environ, {'ANDROID_HOME': str(sdk), 'RUNNER_TEMP': str(root)}), \
                    patch.object(android_build, 'install_sdk_packages') as install:
                android_build.prepare_sdk(package_only=True)
                commands = [list(map(str, call.args[0])) for call in install.call_args_list]
                self.assertEqual(commands[0], [
                    str(bootstrap/'android'), '--sdk='+str(sdk), 'sdk', 'install', '--force',
                    'cmdline-tools/'+versions['cmdline_tools']])
                pinned = sdk/'cmdline-tools'/versions['cmdline_tools']/'bin'
                pinned.mkdir(parents=True)
                (pinned/'android').touch()
                install.reset_mock()
                android_build.prepare_sdk(package_only=True)
                install.assert_called_once()
                self.assertEqual(install.call_args.args[0][0], pinned/'android')

    def test_packaging_reuses_ci_tool_metadata_without_querying_new_versions(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            path = directory / 'inputs.json'
            path.write_text(json.dumps({'commit': 'current', 'upstream': {'nsis': {'sha256': 'a'*64}},
                                        'warnings': []}))
            before = path.read_bytes()
            with patch.object(build_inputs, 'current_commit', return_value='current'), \
                    patch.object(build_inputs, 'read_json', side_effect=AssertionError('unexpected tool upgrade')), \
                    patch.object(build_inputs, 'report'):
                build_inputs.packaging(directory)
            self.assertEqual(path.read_bytes(), before)

    def test_go_audit_checks_exact_modules_and_does_not_execute_updates(self):
        import dependency_audit

        queries=[]
        def fetch(url, raw=False):
            queries.append(url)
            if '/offline/' in url:
                raise urllib.error.URLError('offline')
            if raw:
                return b'module example.org/Module\n'
            return {'Version': 'v1.3.0' if '!module' in url else 'v0.0.0-20260112195520-a5071408f32f'}
        entries = [('go', 'go4.org/netipx', 'v0.0.0-20260823151212-3075585bcbeb', dependency_audit.go_candidate),
                   ('go', 'example.org/Module', 'v1.2.0', dependency_audit.go_candidate),
                   ('go', 'example.org/offline', 'v2.0.0', dependency_audit.go_candidate)]
        with tempfile.TemporaryDirectory() as temporary, \
                patch.object(dependency_audit, 'inventory', return_value=entries), \
                patch.object(dependency_audit, 'metadata', side_effect=fetch), \
                patch.object(build_inputs.subprocess, 'run', side_effect=AssertionError('unexpected update')):
            dependency_audit.audit(Path(temporary))
            records = json.loads((Path(temporary) / 'dependency-audit.json').read_text())['results']
        self.assertEqual([entry['status'] for entry in records], ['current', 'review', 'unavailable'])
        self.assertIn('https://proxy.golang.org/go4.org/netipx/@latest', queries)
        self.assertFalse(any(url.endswith('/go4.org/@latest') for url in queries))
        self.assertGreater(build_inputs.go_version('v1.0.0'),build_inputs.go_version('v1.0.0-rc.1'))
        self.assertGreater(build_inputs.go_version('v1.0.0-rc.10'),build_inputs.go_version('v1.0.0-rc.2'))

    def test_release_metadata_network_fallback_respects_explicit_version(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary)/'core.json'
            cached = {'tag_name':'v1.2.3','assets':[]}
            path.write_text(json.dumps({'release':cached}))
            with patch.object(build_inputs, 'component', return_value=None), \
                 patch.object(build_inputs, 'approved', return_value={'upstream': {}}), \
                 patch.object(build_inputs, 'read_json', side_effect=urllib.error.URLError('network unavailable')):
                self.assertEqual(build_inputs.resource_release('mihomo', path), cached)
                with self.assertRaisesRegex(RuntimeError, 'no verified'):
                    build_inputs.resource_release('mihomo', path, version='v9.0.0')

    def test_network_fallback_can_migrate_legacy_resource_receipts(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary)/'core.json'
            value = {'version':'v1.2.3','source':'https://github.com/MetaCubeX/mihomo/releases/download/v1.2.3/mihomo-linux-arm64-v1.2.3.gz',
                     'archive_sha256':'a'*64,'exe_sha256':'b'*64}
            path.write_text(json.dumps(value))
            with patch.object(build_inputs, 'component', return_value=None), \
                 patch.object(build_inputs, 'approved', return_value={'upstream': {}}), \
                 patch.object(build_inputs, 'read_json', side_effect=urllib.error.URLError('offline')):
                release = build_inputs.resource_release('mihomo', path)
                self.assertEqual(release['tag_name'], 'v1.2.3')
                self.assertEqual(release['assets'][0]['digest'], 'sha256:'+'a'*64)
                value['archive_sha256'] = 'invalid'; path.write_text(json.dumps(value))
                with self.assertRaisesRegex(RuntimeError, 'no verified'):
                    build_inputs.resource_release('mihomo', path)
                records = [{'name':local,'sha256':'c'*64,'size':1,'source':'https://example.test/'+remote}
                           for remote, local in build_inputs.GEO.items()]
                path.write_text(json.dumps({'version':'latest | 2026-10-16','files':records}))
                release = build_inputs.resource_release('geo', path)
                self.assertEqual({asset['name'] for asset in release['assets']}, set(build_inputs.GEO))
                path.write_text(json.dumps({'version':'latest','files':records[:1]}))
                with self.assertRaisesRegex(RuntimeError, 'no verified'):
                    build_inputs.resource_release('geo', path)

    def test_nsis_version_query_failure_uses_only_verified_cached_compiler(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            compiler = root/'tools/nsis/current/makensis.exe'
            compiler.parent.mkdir(parents=True)
            compiler.write_bytes(b'verified compiler')
            (root/'tools/nsis/tool.json').write_text(json.dumps({'compiler_sha256':build.sha256(compiler)}))
            with patch.object(build, 'ROOT', root), patch.object(build_inputs, 'component', return_value=None), \
                 patch.object(build_inputs, 'approved', side_effect=urllib.error.URLError('unavailable')):
                self.assertEqual(build.nsis(), compiler)
                compiler.write_bytes(b'corrupt')
                with self.assertRaises(urllib.error.URLError): build.nsis()

    def test_nsis_completed_install_survives_a_locked_temporary_download(self):
        for persistent in (False, True):
            with self.subTest(persistent=persistent), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                installer = root/'tools/nsis-installer.exe'
                compiler = root/'tools/nsis/current/makensis.exe'
                selected = {'version':'test', 'url':'https://example.test/nsis.exe', 'sha256':'1'*64}
                original_unlink = Path.unlink
                attempts = []
                def unlink(path, *args, **kwargs):
                    if path == installer:
                        attempts.append(path)
                        if persistent or len(attempts) == 1:
                            raise PermissionError('installer still open')
                    return original_unlink(path, *args, **kwargs)
                def install(*args, **kwargs):
                    candidate = root/'tools/nsis-stage/makensis.exe'
                    candidate.parent.mkdir(parents=True)
                    candidate.write_bytes(b'installed compiler')
                def download(*args, **kwargs):
                    installer.parent.mkdir(parents=True, exist_ok=True)
                    installer.write_bytes(b'installer')
                with patch.object(build, 'ROOT', root), patch.object(build_inputs, 'component', return_value=selected), \
                     patch.object(build, 'download', side_effect=download), \
                     patch.object(build.subprocess, 'run', side_effect=install), \
                     patch.object(Path, 'unlink', unlink), patch.object(build.time, 'sleep'):
                    self.assertEqual(build.nsis(), compiler)
                    self.assertEqual(build.nsis(), compiler)
                self.assertEqual(len(attempts), 3 if persistent else 2)
                self.assertEqual(compiler.read_bytes(), b'installed compiler')
                receipt = json.loads((root/'tools/nsis/tool.json').read_text())
                self.assertEqual(receipt['compiler_sha256'], build.sha256(compiler))

    def test_dependency_cli_and_readers_share_the_configured_snapshot_directory(self):
        directory = Path(os.environ['BUILD_INPUTS_DIR'])
        (directory/'inputs.json').write_text(json.dumps({'marker':'selected snapshot'}))
        self.assertEqual(build_inputs.manifest(), {'marker':'selected snapshot'})
        with patch.object(build_inputs, 'apply') as apply, \
             patch('sys.argv', ['build_inputs.py', 'apply']):
            build_inputs.main()
            apply.assert_called_once_with(directory)

    def test_export_rejects_missing_stale_or_modified_dependency_snapshots(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            snapshot = Path(os.environ['BUILD_INPUTS_DIR'])/'inputs.json'
            with patch.object(build_inputs, 'ROOT', root), \
                 patch.object(build_inputs, 'current_commit', return_value='current'):
                with self.assertRaisesRegex(ValueError, 'requires the current'):
                    build_inputs.verified_manifest()
                files = {}
                for name in build_inputs.FILES:
                    path = root/name
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_text('resolved '+name)
                    files[name] = build.sha256(path)
                value = {'schema':1, 'commit':'old', 'files':files}
                snapshot.write_text(json.dumps(value))
                with self.assertRaisesRegex(ValueError, 'requires the current'):
                    build_inputs.verified_manifest()
                value['commit'] = 'current'
                snapshot.write_text(json.dumps(value))
                self.assertEqual(build_inputs.verified_manifest(), value)
                (root/'Cargo.lock').write_text('changed after resolving')
                with self.assertRaisesRegex(ValueError, 'changed after resolution: Cargo.lock'):
                    build_inputs.verified_manifest()

    def test_android_dependency_retry_is_bounded_and_keeps_compiler_errors(self):
        def process(status, output):
            child = MagicMock()
            child.__enter__.return_value = child
            child.stdout = output.splitlines(keepends=True)
            child.wait.return_value = status
            return child
        command = ['cargo', 'clippy', '--locked']
        unavailable = 'fatal: requested URL returned error: 503\n'
        with patch.object(android_build.subprocess, 'Popen', side_effect=[process(101, unavailable), process(0, 'Finished\n')]) as spawn, \
             patch.object(android_build.time, 'sleep') as delay:
            android_build.cargo_build(command)
            self.assertEqual(spawn.call_count, 2)
            delay.assert_called_once_with(15)
        with patch.object(android_build.subprocess, 'Popen', side_effect=[process(101, unavailable) for _ in range(3)]) as spawn, \
             patch.object(android_build.time, 'sleep'):
            with self.assertRaises(subprocess.CalledProcessError): android_build.cargo_build(command)
            self.assertEqual(spawn.call_count, 3)
        with patch.object(android_build.subprocess, 'Popen', return_value=process(101, 'error[E0308]: mismatched types\n')) as spawn, \
             patch.object(android_build.time, 'sleep') as delay:
            with self.assertRaises(subprocess.CalledProcessError): android_build.cargo_build(command)
            spawn.assert_called_once()
            delay.assert_not_called()

    def test_android_binding_retries_checksum_transport_failures_with_the_same_cache(self):
        reset = ('gomobile: go mod tidy failed: exit status 1\n'
                 'go: example.com/module: verifying go.mod: reading '
                 'https://sum.golang.org/tile/8/0/081: stream error: stream ID 2277; '
                 'INTERNAL_ERROR; received from peer\n')
        env = {'GODEBUG': 'tlsmlkem=0,http2client=1', 'GOCACHE': 'abi-cache', 'GOSUMDB': 'sum.golang.org'}
        with tempfile.TemporaryDirectory() as temporary, \
             patch.object(android_build, 'ANDROID', Path(temporary)), \
             patch.object(android_build, 'ensure_binding_tool'), \
             patch.object(android_build.time, 'sleep') as delay, \
             patch.object(android_build.random, 'uniform', return_value=17), \
             patch.object(android_build, 'streamed_command', side_effect=[(1, reset), (0, '')]) as bind:
            android_build.bind_core('x64', env)
            first, second = bind.call_args_list
            self.assertEqual(first.args, second.args)
            self.assertEqual(first.kwargs['env'], env)
            self.assertEqual(second.kwargs['env'], dict(env, GODEBUG='tlsmlkem=0,http2client=0'))
            delay.assert_called_once_with(17)
        for failure, attempts in ((reset, 6), ('verifying module: checksum mismatch', 1),
                                  ('core.go:12: undefined: Binding', 1)):
            with self.subTest(failure=failure), tempfile.TemporaryDirectory() as temporary, \
                 patch.object(android_build, 'ANDROID', Path(temporary)), \
                 patch.object(android_build, 'ensure_binding_tool'), \
                 patch.object(android_build.time, 'sleep') as delay, \
                 patch.object(android_build, 'streamed_command', return_value=(1, failure)) as bind:
                with self.assertRaises(subprocess.CalledProcessError) as raised:
                    android_build.bind_core('x64', env)
                self.assertEqual(raised.exception.output, failure)
                self.assertEqual(bind.call_count, attempts)
                self.assertEqual(delay.call_count, attempts - 1)

    def test_android_cross_clippy_rebuilds_its_host_and_abi_profiles_once(self):
        target = 'x86_64-linux-android'
        command = ['cargo', 'clippy', '--target', target, '--release', '--locked']
        missing_slint = "error[E0463]\x1b[0m: can't find crate for `slint`\n"
        for restored, failure, retry_status, expected_clean in (
            (True, missing_slint, 0, True),
            (True, missing_slint, 101, True),
            (True, "error[E0463]: can't find crate for `slint_macros`\n", 0, True),
            (False, missing_slint, 101, False),
            (True, "error[E0463]: can't find crate for `std`\n", 101, False),
        ):
            with self.subTest(restored=restored, failure=failure, retry_status=retry_status), \
                 tempfile.TemporaryDirectory() as temporary, \
                 patch.object(android_build, 'streamed_command',
                              side_effect=[(101, failure), (retry_status, failure)]) as build_command:
                root = Path(temporary)
                profile = root/'target'/target/'release'
                host_profile = root/'target/release'
                other_abi = root/'target/aarch64-linux-android/release'
                for directory in (profile, host_profile, other_abi):
                    directory.mkdir(parents=True)
                    (directory/'object.rmeta').write_bytes(b'artifact')
                kwargs = {'restored_profiles': (host_profile, profile) if restored else (),
                          'cwd': root}
                if retry_status == 0:
                    android_build.cargo_build(command, **kwargs)
                else:
                    with self.assertRaises(subprocess.CalledProcessError):
                        android_build.cargo_build(command, **kwargs)
                self.assertEqual(profile.exists(), not expected_clean)
                self.assertEqual(host_profile.exists(), not expected_clean)
                self.assertTrue((other_abi/'object.rmeta').is_file())
                self.assertEqual(build_command.call_args_list,
                                 [call(command, cwd=root)] * (2 if expected_clean else 1))

    def test_android_sdk_retries_closed_downloads_without_retrying_package_errors(self):
        for detail, retries in (
                ('Failed to download package archive for system-images/android-35: closed',True),
                ('Failed to download package archive for emulator: unexpected EOF',True),
                ('Failed to download package archive for emulator: connection reset by peer',True),
                ('Warning: An error occurred while preparing SDK package Android SDK Command-line Tools: Premature EOF.',True),
                ('Error: Failed to write to file\nCaused by:\n    gzip decompression failed: Peer disconnected',True),
                ('gzip decompression failed:\nconnection reset by peer',True),
                ('gzip decompression failed: invalid gzip header',False),
                ('Error: Failed to write to file\nCaused by:\n    No space left on device',False),
                ('An error occurred while preparing SDK package Android SDK Command-line Tools: No space left on device.',False),
                ('Premature EOF',False),
                ('Package closed is not available',False)):
            with self.subTest(detail=detail), tempfile.TemporaryDirectory() as temporary:
                with patch.object(android_build,'streamed_command',
                                  side_effect=[(1,detail),(0,'Installed')]) as execute, \
                        patch.object(android_build.time,'sleep') as pause:
                    if retries:
                        android_build.install_sdk_packages(['android','sdk','install'],Path(temporary))
                        self.assertEqual(execute.call_count,2)
                        pause.assert_called_once_with(15)
                    else:
                        with self.assertRaises(subprocess.CalledProcessError):
                            android_build.install_sdk_packages(['android','sdk','install'],Path(temporary))
                        execute.assert_called_once()
                        pause.assert_not_called()

    def test_android_sdk_download_retry_is_bounded_and_uses_fresh_user_caches(self):
        def process(status, output):
            child = MagicMock()
            child.__enter__.return_value = child
            child.stdout = output.splitlines(keepends=True)
            child.wait.return_value = status
            return child

        command = ['android', '--sdk=/sdk', 'sdk', 'install', 'system-images/android-35/google_apis/x86_64@7']
        corrupt = 'Error reading Zip content from a SeekableByteChannel\n'
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            with patch.object(android_build.subprocess, 'Popen',
                              side_effect=[process(1, corrupt), process(0, 'Installed\n')]) as spawn, \
                 patch.object(android_build.time, 'sleep') as delay:
                android_build.install_sdk_packages(command, root)
                self.assertEqual(spawn.call_count, 2)
                self.assertNotEqual(spawn.call_args_list[0].kwargs['env']['ANDROID_USER_HOME'],
                                    spawn.call_args_list[1].kwargs['env']['ANDROID_USER_HOME'])
                delay.assert_called_once_with(15)
            with patch.object(android_build.subprocess, 'Popen',
                              side_effect=[process(1, corrupt) for _ in range(3)]) as spawn, \
                 patch.object(android_build.time, 'sleep'):
                with self.assertRaises(subprocess.CalledProcessError):
                    android_build.install_sdk_packages(command, root)
                self.assertEqual(spawn.call_count, 3)
            with patch.object(android_build.subprocess, 'Popen',
                              return_value=process(1, 'Package does not exist\n')) as spawn, \
                 patch.object(android_build.time, 'sleep') as delay:
                with self.assertRaises(subprocess.CalledProcessError):
                    android_build.install_sdk_packages(command, root)
                spawn.assert_called_once()
                delay.assert_not_called()

    def test_cache_budget_preserves_latest_main_and_removes_retired_caches(self):
        def entry(number, key, size, ref='refs/heads/main'):
            return {'id': number, 'key': key, 'size_in_bytes': size, 'ref': ref,
                    'last_accessed_at': f'2026-10-16T10:00:{number:02d}Z',
                    'created_at': f'2026-10-16T09:00:{number:02d}Z'}
        old = entry(1, 'android-v2-arm64-workspace-'+'a'*64+'-android-Linux-x64-aaaaaaaa-bbbbbbbb', 30)
        new = entry(2, 'android-v2-arm64-workspace-'+'b'*64+'-android-Linux-x64-aaaaaaaa-cccccccc', 30)
        go = entry(3, 'source-go-version-modules', 40)
        gradle = entry(4, 'gradle-content-unique-blob', 40)
        self.assertEqual(storage.eviction_plan([old, new, go, gradle], 1), [gradle, go, old])
        other_branch = entry(5, old['key'], 30, 'refs/pull/18/merge')
        self.assertEqual(storage.eviction_plan([new, other_branch], 100), [other_branch])
        old_maven = entry(6, 'android-maven-v1-ubuntu-24.04-x64-'+'a'*64, 20)
        new_maven = entry(7, 'android-maven-v1-ubuntu-24.04-x64-'+'b'*64, 20)
        self.assertEqual(storage.eviction_plan([old_maven, new_maven, gradle], 100), [old_maven, gradle])
        vm_tools = entry(8, 'linux-host-apt-v1-ubuntu-24.04-arm-'+'a'*16+'-20261110.1.0', 20)
        prepared_vm = entry(9, 'linux-prepared-v1-debian-12-arm64-2026-46-'+'a'*64, 20)
        self.assertEqual(storage.eviction_plan([vm_tools, prepared_vm], 100), [prepared_vm, vm_tools])
        for older,newer in (
                ('linux-host-apt-v1-ubuntu-24.04-arm-'+'a'*16+'-20261110.1.0',
                 'linux-host-apt-v1-ubuntu-24.04-arm-'+'a'*16+'-20261117.1.0'),
                ('linux-python-ubuntu20-v1-x64-'+'a'*64, 'linux-python-ubuntu20-v1-x64-'+'b'*64),
                ('linux-cloud-ubuntu20-v1-arm64-'+'a'*64, 'linux-cloud-ubuntu20-v1-arm64-'+'b'*64),
                ('linux-apt-ubuntu20-v1-x64-100-1', 'linux-apt-ubuntu20-v1-x64-101-1'),
                ('android-go-Linux-X64-1.26.0-'+'a'*64,'android-go-Linux-X64-1.27.0-'+'b'*64),
                ('skia-source-Linux-X64-0.153.3-'+'a'*64,'skia-source-Linux-X64-0.154.0-'+'b'*64),
                ('resources-macos-x64-'+'a'*64+'-2026-10-16','resources-macos-x64-'+'b'*64+'-'+'c'*64),
                ('tools-nsis-'+'a'*64,'tools-nsis-'+'b'*64),
        ):
            self.assertEqual(storage.lineage(older),storage.lineage(newer))
        with self.assertRaises(ValueError): storage.eviction_plan([], 0)

    def test_cache_main_migration_keeps_one_generation_per_target(self):
        pairs = []
        for arch in ('arm64', 'armv7', 'x64'):
            suffix = '-workspace-'+'a'*64+'-android-Linux-x64-aaaaaaaa-bbbbbbbb'
            pairs.append(('android-v2-'+arch+suffix, 'android-main-v1-'+arch+suffix))
        for profile in ('release', 'dev'):
            pairs.append(('memory-ubuntu22-v2-'+profile+'-aaaaaaaa-bbbbbbbb',
                          'memory-main-v1-'+profile+'-benchmark-Linux-x64-cccccccc-dddddddd'))
            pairs.append(('memory-main-v2-'+profile+'-benchmark-Linux-x64-aaaaaaaa-bbbbbbbb',
                          'memory-main-v2-'+profile+'-prepare-Linux-x64-aaaaaaaa-bbbbbbbb'))
        for previous_key, latest_key in pairs:
            with self.subTest(key=latest_key):
                previous = {'id': 1, 'key': previous_key, 'ref': 'refs/heads/main',
                            'size_in_bytes': 10, 'created_at': '2026-11-10',
                            'last_accessed_at': '2026-11-12'}
                latest = dict(previous, id=2, key=latest_key, created_at='2026-11-11')
                self.assertEqual(storage.lineage(previous_key), storage.lineage(latest_key))
                self.assertEqual(storage.eviction_plan([previous, latest], 100), [previous])
                changed = re.sub(r'[0-9a-f]{8,}', lambda match: 'f'*len(match[0]), latest_key)
                newest = dict(latest, id=3, key=changed, created_at='2026-11-12')
                self.assertEqual(storage.eviction_plan([previous, latest, newest], 100),
                                 [latest, previous])

    def test_cache_main_keeps_profiles_architectures_and_unknown_keys_separate(self):
        ubuntu_vm_prefix = linux_ci.target_for('ubuntu', '20.04', 'x64').matrix_entry(
            published_update=True)['vm_cache_prefix']
        mint_vm_prefix = linux_ci.target_for('linuxmint', '21.3', 'x64').matrix_entry(
            published_update=True)['vm_cache_prefix']
        keys = [
            'android-main-v4-arm64-workspace-'+'a'*64+'-android-Linux-x64-aaaaaaaa-bbbbbbbb',
            'android-main-v4-x64-workspace-'+'a'*64+'-android-Linux-x64-aaaaaaaa-bbbbbbbb',
            'memory-main-v1-release-benchmark-Linux-x64-aaaaaaaa-bbbbbbbb',
            'memory-main-v1-dev-benchmark-Linux-x64-aaaaaaaa-bbbbbbbb',
            ubuntu_vm_prefix+'20261117.1.0',
            mint_vm_prefix+'20261117.1.0',
            'future-tool-one',
            'future-tool-two',
        ]
        entries = [{'id': index, 'key': key, 'ref': 'refs/heads/main',
                    'size_in_bytes': 10, 'created_at': '2026-11-11',
                    'last_accessed_at': '2026-11-11'}
                   for index, key in enumerate(keys)]
        self.assertEqual(storage.eviction_plan(entries, 1), [])
        older_duplicate = dict(entries[-1], id=100, created_at='2026-11-10')
        self.assertEqual(storage.eviction_plan([older_duplicate, *entries], 100),
                         [older_duplicate])
        newer_duplicate = dict(entries[-1], id=100, version='changed-archive-paths')
        self.assertEqual(storage.eviction_plan([*entries, newer_duplicate], 100),
                         [entries[-1]])

    def test_cache_retires_vm_tool_profiles_outside_the_active_matrix(self):
        pop = linux_ci.target_for('pop', '24.04', 'x64')
        basic = pop.matrix_entry(published_update=True)['vm_cache_prefix']
        desktop = replace(pop, full_desktop=True).matrix_entry()['vm_cache_prefix']
        self.assertNotEqual(basic, desktop)
        self.assertFalse(storage.retired(basic+'20261117.1.0'))
        self.assertTrue(storage.retired(desktop+'20261117.1.0'))

    def test_cache_removes_branch_deltas_regardless_of_ref_or_access_time(self):
        older = {
            'id': 1, 'key': 'branch-delta-v1-native-macos-'+'a'*64+'-'+'1'*40,
            'ref': 'refs/pull/34/merge', 'size_in_bytes': 30,
            'created_at': '2026-11-09T00:00:00Z', 'last_accessed_at': '2026-11-10T12:00:00Z',
        }
        newer = dict(older, id=2,
                     key='branch-delta-v1-native-macos-'+'b'*64+'-'+'2'*40,
                     created_at='2026-11-10T00:00:00Z', last_accessed_at='2026-11-10T00:00:00Z')
        self.assertEqual(storage.eviction_plan([older, newer], 100), [newer, older])
        other_ref = dict(newer, ref='refs/pull/35/merge')
        self.assertEqual(storage.eviction_plan([older, other_ref], 100), [other_ref, older])
        main_delta = dict(older, ref='refs/heads/main')
        self.assertEqual(storage.eviction_plan([main_delta, newer], 100), [newer, main_delta])

    def test_cache_branch_refs_never_keep_objects_or_tool_copies(self):
        def entry(number, key, ref):
            return {'id': number, 'key': key, 'ref': ref, 'size_in_bytes': 10,
                    'created_at': f'2026-11-10T00:00:0{number}Z',
                    'last_accessed_at': f'2026-11-10T00:00:0{number}Z'}

        workspace = 'android-main-v4-arm64-workspace-'
        previous = entry(1, workspace + 'a'*64 + '-android-Linux-x64-aaaaaaaa-bbbbbbbb', 'refs/heads/main')
        latest = entry(2, workspace + 'b'*64 + '-android-Linux-x64-cccccccc-dddddddd', 'refs/pull/34/merge')
        tools_previous = dict(entry(3, 'android-go-build-v1-'+'x64-'+'a'*64, 'refs/heads/main'), version='same')
        tools_latest = dict(entry(4, tools_previous['key'], 'refs/pull/34/merge'), version='same')
        tools_other_arch = entry(5, 'android-go-build-v1-'+'arm64-'+'b'*64, 'refs/heads/main')
        self.assertEqual(storage.eviction_plan(
            [previous, latest, tools_previous, tools_latest, tools_other_arch], 100),
            [tools_latest, latest])
        different_version = dict(tools_latest, version='different')
        self.assertEqual(storage.eviction_plan([tools_previous, different_version], 100),
                         [different_version])
        for key in ('unknown-tool', 'branch-delta-v1-native-linux-short',
                    'branch-delta-v1-unrecognized-family-'+'a'*64+'-'+'1'*40):
            with self.subTest(key=key):
                branch = entry(6, key, 'refs/pull/34/merge')
                self.assertEqual(storage.eviction_plan([branch], 100), [branch])

    def test_cache_budget_keeps_main_and_removes_all_branch_profiles(self):
        def entry(number, key, ref):
            return {'id': number, 'key': key, 'ref': ref, 'size_in_bytes': 10,
                    'created_at': f'2026-11-10T00:00:0{number}Z',
                    'last_accessed_at': f'2026-11-10T00:00:0{number}Z'}

        main = entry(1, 'unknown-main-tool', 'refs/heads/main')
        pull = entry(2, 'unknown-pull-tool', 'refs/pull/34/merge')
        self.assertEqual(storage.eviction_plan([main, pull], 10), [pull])
        release = entry(3, 'branch-delta-v1-memory-release-'+'a'*64+'-'+'1'*40, 'refs/pull/34/merge')
        dev = entry(4, 'branch-delta-v1-memory-dev-'+'a'*64+'-'+'1'*40, 'refs/pull/34/merge')
        self.assertEqual(storage.eviction_plan([release, dev], 20), [dev, release])

    def test_full_compiler_environments_are_not_kept_on_branch_refs(self):
        def entry(number, key):
            return {'id': number, 'key': key, 'ref': 'refs/pull/34/merge', 'size_in_bytes': 10,
                    'created_at': f'2026-11-10T00:00:0{number}Z',
                    'last_accessed_at': f'2026-11-10T00:00:0{number}Z'}
        prefix = 'android-go-build-v1-'
        previous = entry(1, prefix+'arm64-'+'a'*64)
        latest = entry(2, prefix+'arm64-'+'b'*64)
        other = entry(3, prefix+'x64-'+'c'*64)
        self.assertFalse(storage.retired(latest['key']))
        self.assertEqual(storage.eviction_plan([previous, latest, other], 100), [other, latest, previous])
        previous = entry(1, 'native-release-v2-windows-11-arm-check-Windows_NT-arm64-aaaaaaaa-bbbbbbbb')
        latest = entry(2, 'native-release-v2-windows-11-arm-vendor-'+'a'*64
                       +'-local-deps-v1-check-Windows_NT-arm64-aaaaaaaa-bbbbbbbb')
        self.assertEqual(storage.eviction_plan([previous, latest], 100), [latest, previous])

    def test_cache_cleanup_rechecks_size_and_fork_report_never_deletes(self):
        entries = [{'id': 1, 'key': 'tool-one', 'ref': 'refs/pull/1/merge', 'size_in_bytes': 30,
                    'last_accessed_at': '2026-10-15', 'created_at': '2026-10-15'},
                   {'id': 2, 'key': 'tool-two', 'ref': 'refs/heads/main', 'size_in_bytes': 50,
                    'last_accessed_at': '2026-10-16', 'created_at': '2026-10-16'}]
        writes = []
        def client(path, method='GET'):
            if method == 'DELETE':
                writes.append(path)
                entries[:] = [e for e in entries if not path.endswith('/' + str(e['id']))]
                return
            return {'actions_caches': copy.deepcopy(entries)}
        with patch.dict(build.os.environ, {}, clear=True), patch.object(storage.time, 'sleep'):
            report = storage.prune(client, 50, read_only=True)
            self.assertEqual(writes, [])
            self.assertEqual(report['after'], 80)
            report = storage.prune(client, 50, dry_run=True)
            self.assertEqual(writes, [])
            self.assertEqual(report['after'], 80)
            self.assertEqual(report['planned'], 1)
            self.assertEqual(report['projected'], 50)
            report = storage.prune(client, 50)
            self.assertEqual(writes, ['/actions/caches/1'])
            self.assertEqual(report['after'], 50)
            self.assertEqual(report['removed'], 1)
            with patch('sys.stdout', new_callable=io.StringIO) as output:
                report = storage.prune(client, 10)
            self.assertEqual(report['after'], 50)
            self.assertEqual(report['removed'], 0)
            self.assertIn('Latest main caches exceed', output.getvalue())

    def test_cache_inventory_reads_every_page(self):
        calls = []
        def client(path):
            calls.append(path)
            return {'actions_caches': list(range(100)) if path.endswith('&page=1') else [100]}
        self.assertEqual(len(storage.caches(client)), 101)
        self.assertEqual(calls, ['/actions/caches?per_page=100&page=1', '/actions/caches?per_page=100&page=2'])

    def test_android_binding_cache_requires_the_pinned_tool_metadata(self):
        import re
        version = re.search(r'golang.org/x/mobile\s+(v\S+)', (android_build.ANDROID/'core/go.mod').read_text())[1]
        expected = '/tools/gomobile: go1.26.0\npath\tgolang.org/x/mobile/cmd/gomobile\nmod\tgolang.org/x/mobile\t' + version + '\thash\n'
        with patch.object(android_build.shutil, 'which', return_value='/tools/gomobile'), \
             patch.object(android_build.subprocess, 'check_output', return_value='go1.26.0\n'), \
             patch.object(android_build.subprocess, 'run') as inspect, patch.object(android_build, 'run') as install:
            inspect.return_value = subprocess.CompletedProcess([], 0, expected, '')
            android_build.ensure_binding_tool('gomobile')
            install.assert_not_called()
            inspect.return_value = subprocess.CompletedProcess([], 0, expected.replace(version, 'v0.0.0-outdated'), '')
            android_build.ensure_binding_tool('gomobile')
            install.assert_called_once_with(['go', 'install', 'golang.org/x/mobile/cmd/gomobile@' + version])
            install.reset_mock()
            inspect.return_value = subprocess.CompletedProcess([], 0, expected.replace('go1.26.0', 'go1.25.0'), '')
            android_build.ensure_binding_tool('gomobile')
            install.assert_called_once_with(['go', 'install', 'golang.org/x/mobile/cmd/gomobile@' + version])

    def test_android_identity_accepts_old_and_current_aapt2_but_rejects_wrong_hosts(self):
        identity="package: name='org.clashofrust.android' versionCode='1000281' versionName='0.5.12-dev.1'\n"
        for name in ('sdkVersion','minSdkVersion'):
            output=identity+name+":'26'\ntargetSdkVersion:'36'\n"
            self.assertEqual(android_build.apk_identity(output,'0.5.12-dev.1'),1000281)
            for invalid in (output.replace(":'26'",":'25'"),output.replace(":'36'",":'35'"),
                            output.replace('org.clashofrust.android','another.app'),output.replace('0.5.12-dev.1','0.5.11')):
                with self.assertRaises(ValueError): android_build.apk_identity(invalid,'0.5.12-dev.1')

    def test_shared_core_has_no_desktop_toolkit_or_host_dependency(self):
        core = tomllib.loads((build.core_directory()/'Cargo.toml').read_text())
        # Mobile hosts must be able to use all shared policies without linking
        # the desktop application, platform authorization code or GUI toolkits.
        dependencies = set(core.get('dependencies', {}))
        for target in core.get('target', {}).values():
            dependencies.update(target.get('dependencies', {}))
        forbidden = {'clash-of-rust', 'clash-client-ui', 'slint', 'iced', 'iced_graphics', 'cosmic-text',
                     'tray-icon', 'windows', 'windows-sys', 'winreg', 'zbus',
                     'objc2', 'objc2-app-kit', 'objc2-foundation', 'block2'}
        self.assertFalse(dependencies & forbidden)
        for module in (build.core_directory()/'src').rglob('*.rs'):
            text = module.read_text()
            self.assertNotIn('crate::platform', text, str(module))
            self.assertNotIn('crate::engine', text, str(module))

    def test_workspace_and_legacy_version_and_source_paths(self):
        self.assertEqual(build.manifest_version('[package]\nversion="0.4.12"\n'), '0.4.12')
        self.assertEqual(build.manifest_version('[workspace.package]\nversion="0.5.11-dev.1"\n'), '0.5.11-dev.1')
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root/'Cargo.toml').write_text('[package]\nversion="0.4.12"\n')
            self.assertEqual(build.package_version(root), '0.4.12')
            self.assertEqual(build.desktop_directory(root), root)
            self.assertEqual(build.core_directory(root), root)
            (root/'apps/desktop').mkdir(parents=True)
            (root/'crates/client-core').mkdir(parents=True)
            (root/'apps/desktop/Cargo.toml').touch()
            (root/'crates/client-core/Cargo.toml').touch()
            (root/'Cargo.toml').write_text('[workspace.package]\nversion="0.5.11-dev.1"\n')
            self.assertEqual(build.package_version(root), '0.5.11-dev.1')
            self.assertEqual(build.desktop_directory(root), root/'apps/desktop')
            self.assertEqual(build.core_directory(root), root/'crates/client-core')

    def test_release_job_protocol_matches_workflow_display_names(self):
        workflow = (build.ROOT/'.github/workflows/ci.yml').read_text()
        self.assertNotIn('  ubuntu_latest:', workflow)
        self.assertNotIn('runs-on: ubuntu-latest', workflow)
        self.assertNotIn('Ubuntu latest-x64 proxy and TUN', release.CI_JOBS)
        publishing = (build.ROOT/'.github/workflows/release.yml').read_text()
        self.assertIn('    name: package-android-${{ matrix.arch }}\n', publishing)
        self.assertNotIn('  ubuntu_20:', publishing)
        self.assertNotIn('  ubuntu_latest:', publishing)
        self.assertNotIn('scripts/test-release-package.py', publishing)

    def test_failed_cargo_json_preserves_human_diagnostics(self):
        message = json.dumps({'reason': 'compiler-message', 'message': {'rendered': 'error[E0308]: expected borrowed window'}})+'\n'
        with tempfile.TemporaryDirectory() as directory, patch('build_support.subprocess.run') as runner, patch('sys.stdout', new_callable=io.StringIO) as output:
            runner.return_value = subprocess.CompletedProcess(['cargo'], 101, stdout=message)
            log = Path(directory)/'build.jsonl'
            with self.assertRaises(subprocess.CalledProcessError):
                build.cargo_messages(['cargo', 'test'], log=log)
            self.assertEqual(log.read_text(), message)
            self.assertIn('error[E0308]', output.getvalue())

    def test_asset_verification_checks_each_pe_independently(self):
        spec = importlib.util.spec_from_file_location('prepare_assets', build.ROOT/'scripts/prepare-assets.py')
        assets = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(assets)

        def executable(path, magic, group=True, complete=True):
            data = bytearray(0x400)
            pe, root = 0x80, 0x200
            struct.pack_into('<I', data, 0x3c, pe)
            data[pe:pe + 4] = b'PE\0\0'
            struct.pack_into('<H', data, pe + 6, 1)
            optional = pe + 24
            size = 240 if magic == 0x20b else 224
            struct.pack_into('<H', data, pe + 20, size)
            struct.pack_into('<H', data, optional, magic)
            directory = optional + (112 if magic == 0x20b else 96)
            struct.pack_into('<I', data, directory + 16, 0x1000)
            struct.pack_into('<IIII', data, optional + size + 8, 0x200, 0x1000, 0x200, root)
            directories = [
                (0, [(3, 0x80000020)] + ([(14, 0x80000040)] if group else [])),
                (0x20, [(1, 0x80000060), (2, 0x80000080)]),
                (0x40, [(1, 0x800000a0)]),
                (0x60, [(1033, 0xc0)]), (0x80, [(1033, 0xd0)]), (0xa0, [(1033, 0xe0)]),
            ]
            for offset, entries in directories:
                struct.pack_into('<HH', data, root + offset + 12, 0, len(entries))
                for index, (name, target) in enumerate(entries):
                    struct.pack_into('<II', data, root + offset + 16 + index * 8, name, target)
            for offset, rva, length in ((0xc0, 0x1100, 2), (0xd0, 0x1102, 3), (0xe0, 0x1105, 1)):
                struct.pack_into('<II', data, root + offset, rva, length)
            data[root + 0x100:root + 0x106] = b'abcdeg' if complete else b'abxxxg'
            path.write_bytes(data)

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            icons = root/'resources/icons'
            icons.mkdir(parents=True)
            frames = [(2, 38), (3, 40)]
            ico = struct.pack('<HHH', 0, 1, 2)
            ico += b''.join(struct.pack('<BBBBHHII', 1, 1, 0, 0, 1, 32, size, offset)
                            for size, offset in frames) + b'abcde'
            (icons/'app.ico').write_bytes(ico)
            first, second, bad = root/'app.exe', root/'installer.exe', root/'bad.exe'
            executable(first, 0x20b)
            executable(second, 0x10b)
            with patch.object(assets, 'ROOT', root), patch('sys.stdout', io.StringIO()):
                assets.verify_icons([first, second])
                executable(bad, 0x20b, group=False)
                with self.assertRaises(AssertionError):
                    assets.verify_icons([first, bad])
                executable(bad, 0x10b, complete=False)
                with self.assertRaises(AssertionError):
                    assets.verify_icons([second, bad])

    def test_windows_installer_launch_is_optional_and_interactive(self):
        source = (build.ROOT/'installer/clash-of-rust.nsi').read_text(encoding='utf-8')
        self.assertIn('MUI_FINISHPAGE_RUN_FUNCTION LaunchClient', source)
        self.assertIn('NSD_SetState} $mui.FinishPage.Run ${BST_CHECKED}', source)
        finish_show = source.split('Function ShowCliPathOption\n')[1].split('FunctionEnd')[0]
        self.assertIn('${NSD_CreateCheckbox} 120u 130u 195u 10u "$(InstallerAddCliPath)"', finish_show)
        self.assertNotIn('SetWindowPos', finish_show)
        self.assertNotIn('nsExec::ExecToLog', source)
        self.assertIn('!define MUI_LANGDLL_ALLLANGUAGES', source)
        self.assertIn('!insertmacro MUI_RESERVEFILE_LANGDLL', source)
        on_init = source.split('Function .onInit\n')[1].split('FunctionEnd')[0]
        self.assertNotIn('StrCpy $LANGUAGE ${LANG_SIMPCHINESE}', on_init)
        self.assertIn('!insertmacro MUI_LANGDLL_DISPLAY', on_init)
        self.assertLess(on_init.index('Call WaitForHandoff'), on_init.index('!insertmacro MUI_LANGDLL_DISPLAY'))
        self.assertLess(on_init.index('!insertmacro MUI_LANGDLL_DISPLAY'), on_init.index('$(InstallerConfirmReplace)'))
        self.assertLess(on_init.index('!insertmacro MUI_LANGDLL_DISPLAY'), on_init.index('CheckRunning init_'))
        self.assertIn('WriteRegStr ${PRODUCT_HIVE} "${PRODUCT_KEY}" "InstallerLanguage" "$LANGUAGE"', source)
        un_init = source.split('Function un.onInit\n')[1].split('FunctionEnd')[0]
        self.assertNotIn('StrCpy $LANGUAGE ${LANG_SIMPCHINESE}', un_init)
        self.assertIn('ReadRegStr $0 ${PRODUCT_HIVE} "${PRODUCT_KEY}" "InstallerLanguage"', un_init)
        launch = source.split('Function LaunchClient\n')[1].split('FunctionEnd')[0]
        for guard in ('IfSilent launch_done', '$UpdateMode == 1', 'HideWindow'):
            self.assertLess(launch.index(guard), launch.index('ExecWait'))
        self.assertEqual(source.count('--launch-after-install'), 1)
        install = source.split('Section "Clash of Rust" MainSection')[1].split('SectionEnd')[0]
        self.assertLess(install.index('Call ShutdownExisting'), install.index('Call RemoveExisting'))
        self.assertLess(install.index('CheckRunning pre_replace_'), install.index('Call RemoveExisting'))

    @unittest.skipUnless(sys.platform.startswith('linux'), 'Linux package scripts')
    def test_linux_first_launch_requires_a_local_installing_desktop(self):
        from linux_native_package import first_launch_script
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            record = root/'record'
            state_dir = root/'run'
            state_file = state_dir/'relaunch-uid'
            for tool, body in {
                'loginctl': 'case "$1:$2" in show-user:1000) echo 4 ;; show-session:self) '
                            '[ -z "$DETACHED" ] && echo "$SESSION" ;; show-session:4) echo "$SESSION" ;; esac',
                'systemd-run': 'echo "$@" >> "$RECORD"; exit 1',
            }.items():
                path = root/tool
                path.write_text('#!/bin/sh\n' + body + '\n')
                path.chmod(0o755)
            details = 'User=1000\nActive=yes\nRemote=no\nClass=user\nLockedHint=no\nType=wayland'
            def install(package, *args, relaunch_uid=None, arch_hook='post_install', fake_proc=None, **changes):
                record.unlink(missing_ok=True)
                state_dir.mkdir(exist_ok=True)
                state_file.unlink(missing_ok=True)
                if relaunch_uid is not None:
                    state_file.write_text(f'{relaunch_uid}\n')
                script = first_launch_script(package).removeprefix('%post\n')
                if package == 'arch':
                    self.assertIn('post_upgrade()', script)
                    script += f'{arch_hook} 1.0 0.9\n'
                script = script.replace('PATH=/usr/bin:/bin', 'PATH="$TOOLS:/usr/bin:/bin"')
                script = script.replace('-x /usr/bin/', '-x "$TOOLS"/')
                script = script.replace('/run/clash-of-rust', str(state_dir))
                env = dict(TOOLS=str(root), RECORD=str(record), SUDO_UID='1000', SESSION=details)
                if fake_proc is not None:
                    script = script.replace('/proc/', '"$FAKE_PROC"/').replace('pid=$$', 'pid="$FAKE_PID"')
                    env['FAKE_PROC'], env['FAKE_PID'] = fake_proc
                subprocess.run(['/bin/sh', '-c', script, 'install', *args], env=env | changes, check=True)
                self.assertFalse(state_file.exists(), 'relaunch marker must be consumed once')
                return record.read_text().splitlines() if record.exists() else []
            launch = ['--user --machine=1000@.host --quiet --collect --no-block -p KillMode=process -- /usr/bin/clash-of-rust']
            self.assertEqual(install('deb', 'configure'), launch)
            self.assertEqual(install('rpm', '1', SESSION=details.replace('wayland', 'x11')), launch)
            self.assertEqual(install('arch'), launch)
            self.assertEqual(install('deb', 'configure', DETACHED='yes'), launch)
            self.assertEqual(install('deb', 'configure', DETACHED='yes', SUDO_UID=''), [])
            self.assertEqual(install('deb', 'configure', SESSION=details.replace('wayland', 'tty')), [])
            # Upgrades without a stopped GUI stay quiet.
            self.assertEqual(install('rpm', '2'), [])
            self.assertEqual(install('deb', 'configure', '0.7.5'), [])
            self.assertEqual(install('arch', arch_hook='post_upgrade'), [])
            self.assertEqual(install('deb', 'abort-upgrade', relaunch_uid='1000'), [])
            # Upgrades that stopped a running GUI relaunch it for the same local user,
            # including graphical package managers without SUDO_UID/PKEXEC_UID.
            self.assertEqual(install('deb', 'configure', '0.7.5', relaunch_uid='1000'), launch)
            self.assertEqual(install('deb', 'configure', '0.7.5', relaunch_uid='1000', DETACHED='yes', SUDO_UID=''), launch)
            self.assertEqual(install('rpm', '2', relaunch_uid='1000'), launch)
            self.assertEqual(install('arch', arch_hook='post_upgrade', relaunch_uid='1000'), launch)
            self.assertEqual(install('deb', 'configure', '0.7.5', relaunch_uid='1000', SUDO_UID='1001'), [])
            self.assertEqual(install('deb', 'configure', '0.7.5', relaunch_uid='0'), [])
            self.assertEqual(install('deb', 'configure', '0.7.5', relaunch_uid='1000', COR_SKIP_LAUNCH='1'), [])
            # In-app update helpers own restarting the updated client; postinst must not race them.
            for mode in ('--install-update', '--install-update-terminal'):
                fake_proc = root/f'proc-{mode.lstrip("-")}'
                for pid, comm, ppid, cmdline in [
                    (400, 'sh', 300, b'/bin/sh\0postinst\0configure\0'),
                    (300, 'dpkg (1)', 200, b'/usr/bin/dpkg\0-i\0pkg.deb\0'),
                    (200, 'pkexec', 150, b'/usr/bin/pkexec\0/usr/bin/dpkg\0'),
                    (150, 'update-helper', 1, f'/tmp/clash-of-rust-update-demo/update-helper\0{mode}\0/tmp/clash-of-rust-update-demo\0'.encode()),
                ]:
                    entry = fake_proc/str(pid)
                    entry.mkdir(parents=True, exist_ok=True)
                    (entry/'stat').write_text(f'{pid} ({comm}) S {ppid} 1 1 0 -1\n')
                    (entry/'cmdline').write_bytes(cmdline)
                self.assertEqual(
                    install('deb', 'configure', '0.7.6', relaunch_uid='1000', fake_proc=(str(fake_proc), '400')),
                    [],
                    mode,
                )
                self.assertEqual(
                    install('deb', 'configure', fake_proc=(str(fake_proc), '400')),
                    [],
                    f'first-install guard {mode}',
                )
            for changes in [dict(SUDO_UID='0'), dict(SUDO_UID='1001'), dict(CI='true'),
                            dict(SSH_TTY='/dev/pts/1'), dict(DEBIAN_FRONTEND='noninteractive'),
                            dict(COR_SKIP_LAUNCH='1'), dict(DPKG_ROOT='/image')]:
                self.assertEqual(install('deb', 'configure', **changes), [], changes)
            for key, value in [('Active=yes','Active=no'), ('Remote=no','Remote=yes'),
                               ('LockedHint=no','LockedHint=yes'), ('Class=user','Class=greeter'),
                               ('User=1000','User=0'), ('Type=wayland','Type=tty')]:
                self.assertEqual(install('deb', 'configure', SUDO_UID='',
                                         SESSION=details.replace(key, value)), [], key)

    @unittest.skipUnless(sys.platform.startswith('linux'), 'Linux package scripts')
    def test_linux_upgrade_requests_exit_from_installed_gui_only(self):
        from linux_native_package import before_replace_script
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            app = root/'clash-of-rust'
            app.touch()
            proc = root/'proc/123'
            fd = proc/'fd'
            fd.mkdir(parents=True)
            lock = root/'gui-session.lock'
            lock.touch()
            (fd/'9').symlink_to(lock)
            nonce = 'a1234567-1234-1234-1234-123456789abc'
            record = root/'gui-session.json'
            request = root/'gui-exit'
            relaunch_file = root/'run/relaunch-uid'
            for package in ('deb', 'arch', 'rpm'):
                script = before_replace_script(package).removeprefix('%pre\n').replace('%%', '%')
                if package == 'arch':
                    script += 'pre_upgrade 2 1\n'
                script = script.replace('/opt/clash-of-rust/', '"$FIXTURE"/').replace('/proc/', '"$FIXTURE"/proc/')
                script = script.replace('/run/clash-of-rust', '"$FIXTURE"/run')
                script = script.replace('timeout 3 setpriv', '"$FIXTURE/drop"')
                script = script.replace('sleep 1', ':')
                (root/'drop').write_text('#!/bin/sh\nshift 4\n"$@" || exit 1\n'
                                         '[ ! -f "$FIXTURE/gui-exit" ] || unlink "$FIXTURE/proc/123/exe"\n')
                (root/'drop').chmod(0o755)
                script = script.replace('stat -c %u', 'echo 1000; :').replace('stat -c %g', 'echo 1000; :')
                script_with_pid = script.replace('pid=$$', 'pid="$FAKE_PID"')
                def upgrade(fake_pid='1'):
                    return subprocess.run(['/bin/sh', '-c', script_with_pid, 'install', 'upgrade'],
                                          env=dict(FIXTURE=str(root), FAKE_PID=fake_pid), capture_output=True, text=True)
                (proc/'exe').symlink_to(app)
                record.write_text('{"pid":999,"nonce":"' + nonce + '"}')
                self.assertNotEqual(upgrade().returncode, 0)
                self.assertFalse(request.exists())
                self.assertFalse(relaunch_file.exists())
                record.write_text('{"pid":123,"nonce":"' + nonce + '"}')
                result = upgrade()
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(request.read_text(), nonce)
                self.assertEqual(relaunch_file.read_text().strip(), '1000')
                request.unlink()
                relaunch_file.unlink()
                # When triggered by an in-app update helper (including older versions),
                # preinst still requests a clean exit but must not write relaunch-uid.
                for pid, comm, ppid, cmdline in [
                    (400, 'sh', 300, b'/bin/sh\0preinst\0upgrade\0'),
                    (300, 'dpkg (1)', 200, b'/usr/bin/dpkg\0-i\0pkg.deb\0'),
                    (200, 'pkexec', 150, b'/usr/bin/pkexec\0/usr/bin/dpkg\0'),
                    (150, 'update-helper', 1, b'/tmp/clash-of-rust-update-hYGE9k/update-helper\0--install-update\0/tmp/clash-of-rust-update-hYGE9k\0'),
                ]:
                    entry = root/'proc'/str(pid)
                    entry.mkdir(parents=True, exist_ok=True)
                    (entry/'stat').write_text(f'{pid} ({comm}) S {ppid} 1 1 0 -1\n')
                    (entry/'cmdline').write_bytes(cmdline)
                (proc/'exe').symlink_to(app)
                result = upgrade('400')
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(request.read_text(), nonce)
                self.assertFalse(relaunch_file.exists(), 'in-app updates must not trigger postinst relaunch')
                request.unlink()
                (proc/'exe').symlink_to(lock)
                self.assertEqual(upgrade().returncode, 0)
                self.assertFalse(request.exists())
                self.assertFalse(relaunch_file.exists(), 'stale relaunch marker must be cleared when no GUI runs')
                (proc/'exe').unlink()

    @unittest.skipUnless(os.name == 'posix', 'POSIX shell required')
    def test_macos_first_launch_opens_only_a_verified_new_copy(self):
        from macos_package import APP_NAME, INSTALL_COMMAND
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            apps = root/'Applications'
            apps.mkdir()
            source = root/APP_NAME
            source.mkdir()
            (source/'version').write_text('candidate')
            target = apps/APP_NAME
            command = root/'Install and Open.command'
            script = INSTALL_COMMAND.read_text().replace('apps=/Applications', 'apps="$HOME/Applications"')
            script = script.replace('"/Applications/', '"$HOME/system/Applications/').replace('$(/usr/bin/id -u)', '1000')
            script = script.replace('/usr/bin/ditto', '"$HOME/copy"').replace('/usr/bin/open', '"$HOME/launch"')
            for tool in ('/usr/bin/stat', '/usr/bin/plutil', '/usr/sbin/lsof', '/bin/ps'):
                script = script.replace(tool, '"$HOME/' + Path(tool).name + '"')
            script = script.replace('sleep 1', ':')
            command.write_text(script.replace('/usr/bin/codesign', '"$HOME/verify"'))
            for name, body in {
                'verify': 'echo check >> "$HOME/log"; [ "$FAIL" != check ]',
                'copy': 'echo copy >> "$HOME/log"; [ "$FAIL" != copy ] && cp -R "$1" "$2"',
                'launch': 'echo "$1" >> "$HOME/log"; test -f "$1/version" && [ "$FAIL" != open ]',
                'stat': 'echo 1:1',
                'ps': 'exit 0',
                'lsof': 'if [ "$FAIL" = busy ] || [ ! -e "$HOME/gui-exit" ]; then echo 42; fi',
                'plutil': 'case "$2" in CFBundleIdentifier) echo org.clashofrust.desktop ;; '
                          'pid) echo 42 ;; nonce) echo a1234567-1234-1234-1234-123456789abc ;; esac',
            }.items():
                path = root/name
                path.write_text('#!/bin/sh\n' + body + '\n')
                path.chmod(0o755)
            for fail, events in [('check', ['check']), ('copy', ['check', 'copy']),
                                 ('', ['check', 'copy', 'check', str(target)]), ('busy', ['check', 'check', 'copy', 'check']),
                                 ('open', ['check', 'check', 'copy', 'check', str(target)])]:
                log = root/'log'
                log.write_text('')
                result = subprocess.run(['/bin/sh', command], env=dict(HOME=str(root), FAIL=fail, CLASH_OF_RUST_DATA_DIR=str(root)),
                                        capture_output=True, text=True)
                self.assertEqual(result.returncode == 0, not fail, result.stderr)
                self.assertEqual(log.read_text().splitlines(), events)
                self.assertEqual(list(apps.glob('.clash-of-rust.*')), [])
                if fail in ('check', 'copy'):
                    self.assertFalse(target.exists())
                elif not fail:
                    (source/'version').write_text('replacement')
                    (root/'gui-session.json').touch()
            self.assertEqual((root/'gui-exit').read_text(), 'a1234567-1234-1234-1234-123456789abc')
            self.assertEqual((target/'version').read_text(), 'candidate')
            subprocess.run(['/bin/sh', command], check=True, env=dict(HOME=str(root), FAIL='',
                           CLASH_OF_RUST_DATA_DIR=str(root)))
            self.assertEqual((target/'version').read_text(), 'replacement')

    def test_disk_image_retries_only_busy_errors_and_bounds_attempts(self):
        import macos_package as mac
        busy = subprocess.CompletedProcess([], 1, '', 'hdiutil: create failed - Resource busy\n')
        ok = subprocess.CompletedProcess([], 0, 'created\n', '')
        denied = subprocess.CompletedProcess([], 1, '', 'Permission denied\n')
        with patch.object(mac.time, 'sleep'), patch.object(mac.sys, 'stdout', io.StringIO()), patch.object(mac.sys, 'stderr', io.StringIO()):
            with patch.object(mac.subprocess, 'run', side_effect=[busy, ok]) as execute:
                mac.disk_image(['create', 'path with spaces.dmg'])
                self.assertEqual(execute.call_count, 2)
                self.assertEqual(execute.call_args.args[0][-1], 'path with spaces.dmg')
            with patch.object(mac.subprocess, 'run', return_value=denied) as execute:
                with self.assertRaises(subprocess.CalledProcessError):
                    mac.disk_image(['attach', 'package.dmg'])
                self.assertEqual(execute.call_count, 1)
            with patch.object(mac.subprocess, 'run', return_value=busy) as execute:
                with self.assertRaises(subprocess.CalledProcessError):
                    mac.disk_image(['detach', '/Volumes/test'])
                self.assertEqual(execute.call_count, 5)
            with patch.object(mac.time, 'monotonic', side_effect=[0, 2]), patch.object(mac.subprocess, 'run') as execute:
                with self.assertRaises(subprocess.TimeoutExpired):
                    mac.disk_image(['create', 'package.dmg'], timeout=1)
                execute.assert_not_called()

    def test_dmg_prefers_verified_ulmo_and_only_compares_fallbacks_when_needed(self):
        import macos_package as mac
        for smallest in ('ULMO', 'UDBZ', 'ULFO', 'UDZO'):
            with self.subTest(smallest=smallest), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                (root/'dist').mkdir()
                formats = {'ULMO', 'UDBZ', 'ULFO', 'UDZO'}
                commands = []
                verified = []
                def disk_image(arguments, **kwargs):
                    commands.append(arguments)
                    if arguments[0] == 'create':
                        folder = arguments[arguments.index('-srcfolder')+1]
                        command = folder/'Install and Open.command'
                        self.assertEqual(command.read_bytes(), mac.INSTALL_COMMAND.read_bytes())
                        self.assertTrue(command.stat().st_mode & stat.S_IXUSR)
                        image_format = arguments[arguments.index('-format')+1]
                        if image_format == 'ULMO' and smallest != 'ULMO':
                            raise subprocess.CalledProcessError(1, ['hdiutil', 'create'])
                        Path(arguments[-1]).write_bytes(image_format.encode()*(
                            1 if image_format == smallest else 10))
                    else:
                        self.assertEqual(arguments[0], 'verify')
                        verified.append(Path(arguments[1]).stem)
                with patch.object(mac, 'ROOT', root), patch.object(mac, 'build_app') as app, \
                        patch.object(mac, 'disk_image', side_effect=disk_image), \
                        patch.object(mac, 'run') as run, patch('sys.stdout', io.StringIO()), \
                        patch.dict(os.environ, {'MACOS_NOTARY_PROFILE': 'test-profile',
                                                'MACOS_SIGNING_IDENTITY': 'test-identity'}):
                    artifact = mac.build_dmg(root/'payload', '0.7.1', 'arm64')
                app.assert_called_once()
                self.assertEqual(artifact.read_bytes(), smallest.encode())
                self.assertEqual(set(verified), {'ULMO'} if smallest == 'ULMO' else formats-{'ULMO'})
                creates = [command for command in commands if command[0] == 'create']
                self.assertEqual({command[command.index('-format')+1] for command in creates},
                                 {'ULMO'} if smallest == 'ULMO' else formats)
                self.assertEqual(len({command[command.index('-srcfolder')+1] for command in creates}), 1)
                if smallest != 'ULMO':
                    udzo = next(command for command in creates if 'UDZO' in command)
                    self.assertEqual(udzo[udzo.index('-imagekey')+1], 'zlib-level=9')
                self.assertEqual(run.call_args_list, [
                    call(['/usr/bin/xcrun', 'notarytool', 'submit', artifact,
                          '--keychain-profile', 'test-profile', '--wait']),
                    call(['/usr/bin/xcrun', 'stapler', 'staple', artifact]),
                    call(['/usr/bin/xcrun', 'stapler', 'validate', artifact]),
                ])
                self.assertFalse(artifact.with_name(artifact.name+'.partial').exists())

    def test_dmg_rejects_failed_empty_and_corrupt_candidates_without_replacing_a_valid_package(self):
        import macos_package as mac
        for fallback in (True, False):
            with self.subTest(fallback=fallback), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                (root/'dist').mkdir()
                artifact = root/'dist/Clash-of-Rust-0.7.1-macos-x64.dmg'
                artifact.write_bytes(b'previous package')
                def disk_image(arguments, **kwargs):
                    if arguments[0] == 'verify':
                        if Path(arguments[1]).stem == 'ULFO':
                            raise subprocess.CalledProcessError(1, ['hdiutil', 'verify'])
                        return
                    image_format = arguments[arguments.index('-format')+1]
                    if image_format in ('ULMO', 'UDBZ'):
                        raise subprocess.TimeoutExpired('hdiutil', 300)
                    Path(arguments[-1]).write_bytes(
                        b'fallback' if image_format == 'UDZO' and fallback else b'')
                    if image_format == 'ULFO':
                        Path(arguments[-1]).write_bytes(b'corrupt')
                with patch.object(mac, 'ROOT', root), patch.object(mac, 'build_app'), \
                        patch.object(mac, 'disk_image', side_effect=disk_image), \
                        patch('sys.stdout', io.StringIO()), \
                        patch.dict(os.environ, {'MACOS_NOTARY_PROFILE': ''}):
                    if fallback:
                        self.assertEqual(mac.build_dmg(root/'payload', '0.7.1', 'x64'), artifact)
                        self.assertEqual(artifact.read_bytes(), b'fallback')
                    else:
                        with self.assertRaisesRegex(RuntimeError, 'No verified DMG'):
                            mac.build_dmg(root/'payload', '0.7.1', 'x64')
                        self.assertEqual(artifact.read_bytes(), b'previous package')
                self.assertFalse(artifact.with_name(artifact.name+'.partial').exists())

    def test_deb_strong_compression_keeps_the_previous_package_if_building_fails(self):
        spec = importlib.util.spec_from_file_location('build_installer', build.ROOT/'scripts/build-installer.py')
        installer = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(installer)
        for fail in (False, True):
            with self.subTest(fail=fail), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                (root/'dist').mkdir()
                payload = root/'payload'
                (payload/'resources').mkdir(parents=True)
                (payload/'resources/THIRD-PARTY-NOTICES.txt').write_text('notices')
                for name in ('linux/org.clashofrust.tun.policy', 'icons/app.png'):
                    source = root/'resources'/name
                    source.parent.mkdir(parents=True, exist_ok=True)
                    source.write_bytes(b'fixture')
                desktop_entry = 'linux/clash-of-rust.desktop'
                shutil.copyfile(build.ROOT/'resources'/desktop_entry, root/'resources'/desktop_entry)
                artifact = root/'dist/Clash-of-Rust-0.7.1-linux-amd64.deb'
                artifact.write_bytes(b'previous package')
                def package(command):
                    self.assertEqual(command[:7], [
                        'dpkg-deb', '--build', '--root-owner-group',
                        '--uniform-compression', '-Zxz', '-z9', '-Sextreme'])
                    preinst = Path(command[-2])/'DEBIAN/preinst'
                    self.assertTrue(preinst.stat().st_mode & stat.S_IXUSR)
                    self.assertIn('gui-session.lock', preinst.read_text())
                    postinst = Path(command[-2])/'DEBIAN/postinst'
                    self.assertTrue(postinst.stat().st_mode & stat.S_IXUSR)
                    self.assertIn('systemd-run --user', postinst.read_text())
                    menu = Path(command[-2])/'usr/share/applications/clash-of-rust.desktop'
                    self.assertEqual(menu.read_bytes(), (root/'resources'/desktop_entry).read_bytes())
                    self.assertIn('Comment[zh_CN]=', menu.read_text(encoding='utf-8'))
                    Path(command[-1]).write_bytes(b'new package')
                    if fail:
                        raise subprocess.CalledProcessError(2, command)
                with patch.object(installer, 'ROOT', root), \
                        patch.object(installer.subprocess, 'check_output',
                                     return_value='shlibs:Depends=libc6 (>= 2.31)\n'), \
                        patch.object(installer, 'run', side_effect=package):
                    if fail:
                        with self.assertRaises(subprocess.CalledProcessError):
                            installer._build_deb(payload, '0.7.1', 'x64', root/'work')
                        self.assertEqual(artifact.read_bytes(), b'previous package')
                    else:
                        self.assertEqual(
                            installer._build_deb(payload, '0.7.1', 'x64', root/'work'), artifact)
                        self.assertEqual(artifact.read_bytes(), b'new package')
                self.assertFalse(artifact.with_name(artifact.name+'.partial').exists())

    def test_defender_update_waits_for_busy_installation_and_refreshes_binary(self):
        busy = subprocess.CompletedProcess([], 2, 'ERROR: hr=0x80070652\n')
        ok = subprocess.CompletedProcess([], 0, 'Signature update finished\n')
        old, new = Path('old/MpCmdRun.exe'), Path('new/MpCmdRun.exe')
        with patch.object(windows, 'defender_command', side_effect=[old, new, new]), \
             patch.object(windows.time, 'monotonic', return_value=0), \
             patch.object(windows.time, 'sleep') as sleep, \
             patch.object(windows.subprocess, 'run', side_effect=[busy, ok]) as execute, \
             patch('sys.stdout', io.StringIO()):
            self.assertEqual(windows.update_signatures(), new)
            sleep.assert_called_once_with(15)
            self.assertEqual([call.args[0] for call in execute.call_args_list], [
                [str(old), '-SignatureUpdate', '-MMPC'],
                [str(new), '-SignatureUpdate', '-MMPC'],
            ])

    def test_defender_update_retries_only_exact_busy_error_and_bounds_waits(self):
        with patch.object(windows, 'defender_command', return_value=Path('MpCmdRun.exe')), \
             patch.object(windows.time, 'monotonic', return_value=0), \
             patch.object(windows.time, 'sleep') as sleep, \
             patch('sys.stdout', io.StringIO()):
            for message in ('ERROR: hr=0x80070005', 'ERROR: hr=0x800706520', ''):
                with self.subTest(message=message), \
                     patch.object(windows.subprocess, 'run', return_value=subprocess.CompletedProcess([], 2, message)) as execute:
                    with self.assertRaises(subprocess.CalledProcessError):
                        windows.update_signatures()
                    execute.assert_called_once()
            sleep.assert_not_called()
            # Some native tools redirect UTF-16 text; the HRESULT must remain recognizable.
            busy = subprocess.CompletedProcess([], 2, '\0'.join('ERROR: 0X80070652'))
            with patch.object(windows.subprocess, 'run', return_value=busy) as execute:
                with self.assertRaises(subprocess.CalledProcessError):
                    windows.update_signatures()
                self.assertEqual(execute.call_count, 5)
                self.assertEqual([call.args[0] for call in sleep.call_args_list], [15, 30, 45, 60])

    def test_defender_update_preserves_total_timeout(self):
        with patch.object(windows, 'defender_command', return_value=Path('MpCmdRun.exe')), \
             patch.object(windows.time, 'monotonic', side_effect=[0, 2]), \
             patch.object(windows.subprocess, 'run') as execute:
            with self.assertRaises(subprocess.TimeoutExpired):
                windows.update_signatures(timeout=1)
            execute.assert_not_called()
        busy = subprocess.CompletedProcess([], 2, 'ERROR: hr=0x80070652')
        with patch.object(windows, 'defender_command', return_value=Path('MpCmdRun.exe')), \
             patch.object(windows.time, 'monotonic', side_effect=[0, 0, 295]), \
             patch.object(windows.time, 'sleep') as sleep, \
             patch.object(windows.subprocess, 'run', return_value=busy) as execute, \
             patch('sys.stdout', io.StringIO()):
            with self.assertRaises(subprocess.TimeoutExpired):
                windows.update_signatures()
            self.assertEqual(execute.call_args.kwargs['timeout'], 300)
            sleep.assert_not_called()

    def test_defender_failed_update_cannot_proceed_to_scan(self):
        with tempfile.TemporaryDirectory() as directory:
            installer = Path(directory)/'installer.exe'
            installer.write_bytes(b'installer fixture')
            with patch.object(windows, 'update_signatures', side_effect=subprocess.CalledProcessError(2, ['update'])), \
                 patch.object(windows.subprocess, 'run') as execute:
                with self.assertRaises(subprocess.CalledProcessError):
                    windows.scan_windows_files([installer])
                execute.assert_not_called()

    def test_defender_scan_blocks_threats_and_changed_files(self):
        with tempfile.TemporaryDirectory() as directory:
            installer = Path(directory)/'installer.exe'
            original = b'installer fixture'
            installer.write_bytes(original)
            versions = {'AMEngineVersion': '1.1.1', 'AMProductVersion': '4.18.1',
                        'AntivirusSignatureVersion': '1.2.3'}
            status = subprocess.CompletedProcess([], 0, json.dumps(versions))
            with patch.object(windows, 'update_signatures', return_value=Path('new/MpCmdRun.exe')), \
                 patch('sys.stdout', io.StringIO()):
                with patch.object(windows.subprocess, 'run', side_effect=[
                    status, subprocess.CalledProcessError(2, ['scan']),
                ]) as execute:
                    with self.assertRaises(subprocess.CalledProcessError):
                        windows.scan_windows_files([installer])
                    self.assertEqual(execute.call_args.args[0][0], str(Path('new/MpCmdRun.exe')))
                    self.assertIn('-DisableRemediation', execute.call_args.args[0])
                    self.assertTrue(execute.call_args.kwargs['check'])
                def changed(*args, **kwargs):
                    if args[0][0] == 'powershell.exe':
                        return status
                    installer.write_bytes(b'changed fixture')
                    return subprocess.CompletedProcess(args[0], 0)
                with patch.object(windows.subprocess, 'run', side_effect=changed):
                    with self.assertRaisesRegex(RuntimeError, 'File changed'):
                        windows.scan_windows_files([installer])

    def test_defender_scan_records_unpacked_executables_and_libraries(self):
        with tempfile.TemporaryDirectory() as directory:
            files = [Path(directory)/name for name in ('setup.exe', 'clash-of-rust.exe', 'wintun.dll')]
            for path in files:
                path.write_bytes(path.name.encode('ascii'))
            versions = {'AMEngineVersion': '1.1.1', 'AMProductVersion': '4.18.1',
                        'AntivirusSignatureVersion': '1.2.3'}
            with patch.object(windows, 'update_signatures', return_value=Path('MpCmdRun.exe')), \
                 patch('sys.stdout', io.StringIO()), \
                 patch.object(windows.subprocess, 'run', side_effect=[
                     subprocess.CompletedProcess([], 0, json.dumps(versions)),
                     *[subprocess.CompletedProcess([], 0) for _ in files],
                 ]) as execute:
                report = windows.scan_windows_files(files)
            self.assertEqual(report['versions'], versions)
            self.assertEqual(report['files'], [
                {'file': path.name, 'sha256': build.sha256(path)} for path in files
            ])
            self.assertEqual(execute.call_count, 4)
            scanned = [Path(call.args[0][call.args[0].index('-File')+1])
                       for call in execute.call_args_list[1:]]
            self.assertEqual(scanned, [path.resolve() for path in files])

    def test_defender_scan_requires_version_evidence_before_scanning(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)/'program.exe'
            path.write_bytes(b'fixture')
            with patch.object(windows, 'update_signatures', return_value=Path('MpCmdRun.exe')), \
                 patch('sys.stdout', io.StringIO()), \
                 patch.object(windows.subprocess, 'run', return_value=subprocess.CompletedProcess([], 0, '{}')) as execute:
                with self.assertRaisesRegex(RuntimeError, 'version information'):
                    windows.scan_windows_files([path])
                self.assertEqual(execute.call_count, 1)

    def test_defender_status_timeout_retries_but_never_skips_the_scan(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)/'program.exe'
            path.write_bytes(b'fixture')
            versions = {'AMEngineVersion': '1.1.1', 'AMProductVersion': '4.18.1',
                        'AntivirusSignatureVersion': '1.2.3'}
            timeout = subprocess.TimeoutExpired(['powershell.exe'], 120)
            with patch.object(windows, 'update_signatures', return_value=Path('MpCmdRun.exe')), \
                 patch.object(windows.time, 'sleep') as delay, \
                 patch.object(windows.subprocess, 'run', side_effect=[
                     timeout, subprocess.CompletedProcess([], 0, json.dumps(versions)),
                     subprocess.CompletedProcess([], 0),
                 ]) as execute:
                report = windows.scan_windows_files([path])
                self.assertEqual(report['versions'], versions)
                self.assertEqual(execute.call_count, 3)
                self.assertIn('-Scan', execute.call_args.args[0])
                delay.assert_called_once_with(5)
            with patch.object(windows, 'update_signatures', return_value=Path('MpCmdRun.exe')), \
                 patch.object(windows.time, 'sleep'), \
                 patch.object(windows.subprocess, 'run', side_effect=timeout) as execute:
                with self.assertRaises(subprocess.TimeoutExpired):
                    windows.scan_windows_files([path])
                self.assertEqual(execute.call_count, 2)

    def test_windows_package_scans_payload_before_installing(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            payload = root/'build/payload'
            (payload/'resources').mkdir(parents=True)
            names = ['clash-of-rust.exe', 'clash-desktop-ui.exe', 'cor.exe',
                     'clash-tun-launcher.exe', 'resources/mihomo.exe', 'resources/wintun.dll']
            for name in [*names, 'resources/manifest.json']:
                (payload/name).write_bytes(b'fixture')
            package, smoke = root/'setup.exe', root/'build/tests/core_integration.exe'
            evidence = {'versions': {}, 'files': []}
            with patch.object(windows, 'os') as platform, \
                 patch.object(windows, 'ROOT', root), \
                 patch.object(windows, 'scan_windows_files', return_value=evidence) as scan, \
                 patch.object(windows, '_verify_installed_package') as verify:
                platform.name = 'nt'
                platform.environ = {'ProgramFiles': str(root)}
                manifest = {'tests': {'core_integration': 'tests/core_integration.exe'}}
                package.write_bytes(b'installer')
                smoke.parent.mkdir(parents=True)
                smoke.write_bytes(b'test fixture')
                self.assertEqual(windows.package_tests(package, manifest, root/'build'), evidence)
                self.assertEqual(scan.call_args.args[0], [package, *sorted(payload/name for name in names)])
                verify.assert_called_once()
                verify.reset_mock()
                scan.side_effect = subprocess.CalledProcessError(2, ['scan'])
                with self.assertRaises(subprocess.CalledProcessError):
                    windows.package_tests(package, manifest, root/'build')
                verify.assert_not_called()

    def test_linux_helpers_are_distinct_inactive_native_copies(self):
        spec = importlib.util.spec_from_file_location('build_installer',build.ROOT/'scripts/build-installer.py')
        installer = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(installer)
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root/'clash-tun-launcher'
            header = bytearray(64)
            header[:6] = b'\x7fELF\x02\x01'
            struct.pack_into('<H',header,18,62)
            source.write_bytes(header)
            stage = root/'stage'
            stage.mkdir()
            installer.stage_linux_helpers(root/'clash-of-rust',stage,'x64')
            for path in (stage/'clash-tun-launcher',stage/'libexec/resolvectl'):
                self.assertEqual(path.read_bytes(),source.read_bytes())
                self.assertFalse(path.samefile(source))
                if __import__('os').name != 'nt':
                    self.assertEqual(path.stat().st_mode & 0o7777,0o755)
            self.assertFalse((stage/'clash-tun-launcher').samefile(stage/'libexec/resolvectl'))

    def test_linux_tun_authorization_requires_an_admin_in_every_session(self):
        import xml.etree.ElementTree as xml
        policy = xml.parse(build.ROOT/'resources/linux/org.clashofrust.tun.policy')
        actions = policy.findall('action')
        self.assertEqual(len(actions), 1)
        action = actions[0]
        for session in ('allow_any', 'allow_inactive', 'allow_active'):
            self.assertEqual(action.findtext('defaults/'+session), 'auth_admin')
        annotations = {item.attrib['key']: item.text for item in action.findall('annotate')}
        self.assertEqual(annotations['org.freedesktop.policykit.exec.path'], '/opt/clash-of-rust/clash-of-rust')
        self.assertEqual(annotations['org.freedesktop.policykit.exec.argv1'], '--authorize-tun')
        self.assertNotIn('org.freedesktop.policykit.exec.allow_gui', annotations)

    def test_linux_package_validation_requires_the_terminal_agent_and_pkexec(self):
        for missing in (None, 'pkexec', 'pkttyagent'):
            with self.subTest(missing=missing), \
                    patch.object(release_package.shutil, 'which',
                                 side_effect=lambda name: None if name == missing else '/usr/bin/' + name):
                if missing:
                    with self.assertRaisesRegex(RuntimeError, missing):
                        release_package.require_linux_polkit_tools()
                else:
                    release_package.require_linux_polkit_tools()

    def test_arm64_bundles_are_separate_and_native_architecture_is_detected(self):
        self.assertEqual(build.bundle_directory('windows','x64'),build.ROOT/'bundle')
        self.assertEqual(build.bundle_directory('windows','arm64'),build.ROOT/'bundle/windows-arm64')
        self.assertEqual(build.bundle_directory('linux','arm64'),build.ROOT/'bundle/linux-arm64')
        for machine, expected in [('AMD64','x64'),('x86_64','x64'),('ARM64','arm64'),('aarch64','arm64')]:
            with patch.object(build.platform,'machine',return_value=machine):
                self.assertEqual(build.host_arch(),expected)
        with patch.object(build.platform,'machine',return_value='armv7l'):
            with self.assertRaises(ValueError):
                build.host_arch()

    def test_package_rejects_wrong_binary_architecture(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder)/'binary'
            for system, arch, machine in [('windows','x64',0x8664),('windows','arm64',0xaa64),('linux','x64',62),('linux','arm64',183),('macos','x64',0x01000007),('macos','arm64',0x0100000c)]:
                header = bytearray(64)
                if system == 'windows':
                    header[:2] = b'MZ'
                    struct.pack_into('<I',header,0x3c,64)
                    header.extend(b'PE\0\0'+struct.pack('<H',machine))
                elif system == 'macos':
                    header[:4] = b'\xcf\xfa\xed\xfe'
                    struct.pack_into('<I',header,4,machine)
                else:
                    header[:6] = b'\x7fELF\x02\x01'
                    struct.pack_into('<H',header,18,machine)
                path.write_bytes(header)
                build.validate_binary_arch(path,system,arch)
                with self.assertRaises(ValueError):
                    build.validate_binary_arch(path,system,'arm64' if arch == 'x64' else 'x64')
            path.write_bytes(b'not an executable')
            with self.assertRaises(ValueError):
                build.validate_binary_arch(path,'windows','arm64')

    def test_version_validation(self):
        self.assertEqual(build.validate_version('0.4.4'),'0.4.4')
        for invalid in ('1.2','1.2.3.4','1.2.x','1.2.65536','../0.4.4','01.2.3','0.4.12-dev.01','0.4.12-','0.4.12-dev/1',
                        '0.6.5-dev:fake-ip-sources','0.6.5-fix:android-protection'):
            with self.assertRaises(ValueError):
                build.validate_version(invalid)

    def test_prerelease_installer_versions_preserve_semver_and_upgrade_order(self):
        self.assertEqual(build.deb_version('0.4.12'),'0.4.12')
        for version, stable, previous in [('0.4.12-dev.1','0.4.12','0.4.11'),
                                          ('0.6.5-dev.1.fake-ip-sources','0.6.5','0.6.4'),
                                          ('0.6.5-fix.1.android-protection','0.6.5','0.6.4')]:
            with self.subTest(version=version):
                self.assertEqual(build.validate_version(version),version)
                self.assertEqual(build.numeric_version(version),stable+'.0')
                self.assertEqual(build.deb_version(version),version.replace('-','~',1))
                if shutil.which('dpkg'):
                    subprocess.run(['dpkg','--compare-versions',build.deb_version(version),'lt',stable],check=True)
                    subprocess.run(['dpkg','--compare-versions',build.deb_version(version),'gt',previous],check=True)

    def test_build_token_is_sent_only_to_secure_github_api_and_removed_on_redirect(self):
        import io
        class Response(io.BytesIO):
            def __enter__(self): return self
            def __exit__(self,*_): self.close()
        class Opener:
            def open(self,request,**kwargs):
                self.request = request
                return Response(b'{"ok":true}')
        mocked = Opener()
        with patch.dict(build.os.environ, {'GH_TOKEN':'test-only-token'}), patch.object(build,'opener',return_value=mocked):
            for url, expected in [('https://api.github.com/repos/example/repo', 'Bearer test-only-token'),
                                  ('https://example.test/data', None), ('http://api.github.com/data', None)]:
                self.assertEqual(build.read_json(url), {'ok':True})
                self.assertEqual(mocked.request.get_header('Authorization'), expected)
        source = build.urllib.request.Request('https://api.github.com/data', headers={'Authorization':'Bearer test-only-token'})
        for destination in ('https://example.test/data', 'http://api.github.com/data'):
            redirected = build.SafeRedirect().redirect_request(source,None,302,'Found',{},destination)
            self.assertIsNone(redirected.get_header('Authorization'))

    def resources(self,source):
        source.mkdir()
        (source/'mihomo.exe').write_bytes(b'core')
        build.write_json(source/'core.json',{'version':'v1.20.1','exe_sha256':build.sha256(source/'mihomo.exe')})
        records = []
        for name in build.GEO_NAMES:
            path = source/name
            path.write_bytes(name.encode())
            records.append({'name':name,'size':path.stat().st_size,'sha256':build.sha256(path)})
        build.write_json(source/'geodata.json',{'files':records})

    def test_staging_excludes_old_runtime_and_checks_all_payload_hashes(self):
        with tempfile.TemporaryDirectory() as folder:
            base = Path(folder)
            source = base/'resources'
            self.resources(source)
            stale = source/'ip-check/runtime/usr/bin'
            stale.mkdir(parents=True)
            (stale/'bash.exe').write_bytes(b'stale tool')
            stage = base/'stage'
            build.stage_resources(source,stage,'windows')
            self.assertEqual({p.name for p in (stage/'resources/ip-check').iterdir()},{'LICENSE','SOURCE.md'})
            notice = (stage/'resources/THIRD-PARTY-NOTICES.txt').read_text()
            self.assertIn('Version: v1.20.1. Distributed under GPL-3.0.', notice)
            self.assertIn('https://github.com/MetaCubeX/mihomo/tree/v1.20.1', notice)
            (source/'GeoIP.dat').write_bytes(b'corruption')
            with self.assertRaises(ValueError):
                build.validate_resources(source,'windows')

    def test_android_notice_uses_resolved_go_version_and_pseudo_revision(self):
        with tempfile.TemporaryDirectory() as folder:
            module = Path(folder)/'go.mod'
            notice = Path(folder)/'notice.txt'
            module.write_text('module example.test\nrequire (\n github.com/metacubex/mihomo v1.2.4-0.20261029120000-123456789abc\n)\n')
            build.write_mihomo_notice(notice, build.mihomo_go_version(module))
            self.assertIn('Version: v1.2.4-0.20261029120000-123456789abc.', notice.read_text())
            self.assertIn('/mihomo/tree/123456789abc', notice.read_text())
            module.write_text('require github.com/metacubex/mihomo v1.2.3\nreplace github.com/metacubex/mihomo => ../local\n')
            with self.assertRaisesRegex(ValueError, 'explicit source notice'):
                build.mihomo_go_version(module)
            with self.assertRaisesRegex(ValueError, 'Invalid mihomo version'):
                build.write_mihomo_notice(notice, '../invalid')

    def test_manifest_rejects_unexpected_paths(self):
        with tempfile.TemporaryDirectory() as folder:
            source = Path(folder)/'resources'
            self.resources(source)
            value = json.loads((source/'geodata.json').read_text())
            value['files'][0]['name'] = '../outside'
            build.write_json(source/'geodata.json',value)
            with self.assertRaises(ValueError):
                build.validate_resources(source,'windows')

    def test_verified_download_rejects_corruption_without_replacing_good_file(self):
        import io
        class Response(io.BytesIO):
            def __enter__(self): return self
            def __exit__(self,*_): self.close()
        class Opener:
            def open(self,*args,**kwargs): return Response(b'bad')
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder)/'asset'
            path.write_bytes(b'previous')
            with patch.object(build,'opener',return_value=Opener()), patch.object(build.time,'sleep'):
                with self.assertRaises(ValueError):
                    build.download('https://example.test/asset',path,digest=hashlib.sha256(b'expected').hexdigest())
            self.assertEqual(path.read_bytes(),b'previous')
            self.assertFalse(path.with_name('asset.partial').exists())

    def test_windows_pe_version_is_read_without_executing_binary(self):
        import os
        if os.name != 'nt':
            self.skipTest('Windows version API')
        binary = build.ROOT/'target/release/clash-of-rust.exe'
        if not binary.is_file():
            self.skipTest('Application binary not prepared')
        version = build.file_version(binary)
        self.assertEqual(build.validate_version(version),version)


class CompatibilityTests(unittest.TestCase):
    source_commit = 'a' * 40
    repository = 'example/project'

    def test_release_scope_keeps_baseline_and_selects_linux_suites(self):
        self.assertEqual(compatibility.release_suites('supported'), ('android', 'ubuntu', 'debian', 'arch'))
        self.assertEqual(compatibility.release_suites('ubuntu'), ('android', 'ubuntu'))
        self.assertEqual(compatibility.release_suites('debian, linuxmint'),
                         ('android', 'ubuntu', 'debian', 'linuxmint'))
        for scope in ('', 'android', 'unknown', 'debian,', 'debian,debian', 'supported,linuxmint'):
            with self.subTest(scope=scope), self.assertRaisesRegex(ValueError, 'Linux release scope'):
                compatibility.release_suites(scope)

    def test_expanded_linux_suites_use_pinned_images_and_native_ci_inputs(self):
        expected = {'debian': (2, 2), 'linuxmint': (2, 0), 'pop': (2, 1), 'zorin': (2, 0),
                    'fedora': (2, 2), 'opensuse': (3, 3), 'arch': (1, 0)}
        for suite, (x64, arm64) in expected.items():
            with self.subTest(suite=suite):
                targets = linux_ci.TARGETS[suite]
                self.assertCountEqual([target.arch for target in targets], ['x64'] * x64 + ['arm64'] * arm64)
                self.assertTrue(all(not target.hosted for target in targets))
                inputs = compatibility.input_names(suite)
                self.assertEqual('linux-rpm-x64' in inputs, suite in ('fedora', 'opensuse'))
                self.assertEqual('linux-rpm-arm64' in inputs, suite in ('fedora', 'opensuse'))
                self.assertEqual('package-linux-arm64' in inputs, arm64 > 0)
                self.assertEqual('linux-tun-test-arm64' in inputs, arm64 > 0)
                for target in targets:
                    length = 128 if target.digest_algorithm == 'sha512' else 64
                    self.assertRegex(target.image_digest, rf'\A[0-9a-f]{{{length}}}\Z')
                    self.assertFalse(target.full_desktop)
                    entry = target.matrix_entry(published_update=True)
                    timeout = 15 if target.arch == 'arm64' else 75 if target.image_format == 'iso' else 45
                    self.assertEqual(entry['timeout'], timeout)
                    self.assertNotIn('xvfb', entry['qemu'].split())
                self.assertIn(suite, compatibility.release_suites(suite))
                client, source, receipt = self.client(suite)
                self.assertEqual(compatibility.verified_suite(client, source, suite), receipt)
                if suite != 'debian':
                    key = 'iso_targets' if targets[0].image_format == 'iso' else 'cloud_targets'
                    if key in receipt:
                        client, source, _ = self.client(suite, receipt_changes={key: receipt[key][1:]})
                        with self.assertRaisesRegex(ValueError, 'differs from the selected CI artifacts'):
                            compatibility.verified_suite(client, source, suite)
        self.assertEqual({(target.release, target.arch) for target in linux_ci.TARGETS['pop']},
                         {('22.04', 'x64'), ('24.04', 'x64'), ('24.04', 'arm64')})
        fedora_runners = {(target.release, target.arch): target.matrix_entry()['os']
                          for target in linux_ci.TARGETS['fedora']}
        self.assertEqual(fedora_runners, {
            ('44', 'x64'): 'ubuntu-24.04', ('45', 'x64'): 'ubuntu-24.04',
            ('44', 'arm64'): 'ubuntu-24.04-arm', ('45', 'arm64'): 'ubuntu-26.04-arm',
        })

    def test_basic_native_guest_installs_network_dependencies_without_a_desktop(self):
        import linux_native_guest

        for distro, network_tools in (
                ('fedora', {'dbus-daemon', 'openssl', 'systemd-resolved'}),
                ('opensuse-leap', {'dbus-1-daemon', 'openssl-3', 'systemd-resolved'}),
                ('opensuse-tumbleweed', {'dbus-1-daemon', 'openssl-3', 'systemd-resolved'}),
                ('arch', {'dbus', 'openssl', 'systemd-resolvconf', 'binutils', 'fakeroot', 'libarchive'})):
            with self.subTest(distro=distro), \
                    patch.dict(os.environ, {'COR_CI_EXTENDED_TESTS': 'false'}), \
                    patch.object(linux_native_guest, 'distribution', return_value=distro), \
                    patch.object(linux_native_guest, 'install_dependencies') as install, \
                    patch.object(linux_native_guest, 'install_appindicator') as appindicator, \
                    patch.object(linux_native_guest, 'privileged') as privileged:
                linux_native_guest.prepare()
                install.assert_called_once()
                packages = set(install.call_args.args[0])
                self.assertLessEqual(network_tools, packages)
                self.assertTrue({'gdm', 'gnome-shell', 'xdotool', 'openbox'}.isdisjoint(packages))
                appindicator.assert_not_called()
                privileged.assert_not_called()

    def test_arch_archive_mirror_uses_the_same_snapshot_as_the_primary(self):
        import linux_native_guest

        target = SimpleNamespace(release='20261115.625457')
        with patch.object(linux_native_guest, 'distribution', return_value='arch'), \
                patch.dict(linux_native_guest.TARGETS, {'arch': (target,)}), \
                patch.object(linux_native_guest, 'run') as write, \
                patch.object(linux_native_guest, 'privileged') as pacman, \
                patch.object(linux_native_guest, 'arch_transaction') as sync:
            linux_native_guest.refresh()
        write.assert_called_once_with(
            ['sudo', 'tee', '/etc/pacman.d/mirrorlist'],
            input=('Server = https://archive.archlinux.org/repos/2026/11/15/$repo/os/$arch\n'
                   'Server = https://umea.archive.pkgbuild.com/repos/2026/11/15/$repo/os/$arch\n'),
            text=True, stdout=subprocess.DEVNULL)
        pacman.assert_called_once_with('-Syy')
        sync.assert_called_once_with('-Su')

    def test_arch_uses_direct_archive_for_packages_missing_from_snapshot_downloads(self):
        import linux_native_guest

        digest = 'a'*64
        filename = 'fakeroot-2:1.37.2-1-x86_64.pkg.tar.zst'
        arguments = ('-S', '--needed', 'fakeroot')
        output = subprocess.CompletedProcess([], 0, stdout=f'core\tfakeroot\t{filename}\t{digest}\n')
        with patch.object(linux_native_guest, 'distribution', return_value='arch'), \
                patch.object(Path, 'is_file', return_value=False), \
                patch.object(linux_native_guest, 'privileged', side_effect=[
                    subprocess.CalledProcessError(1, ['pacman']), None]) as pacman, \
                patch.object(linux_native_guest, 'run', side_effect=[output, None, None]) as command, \
                patch.object(linux_native_guest, 'download') as download:
            linux_native_guest.install_dependencies(('fakeroot',))

        self.assertEqual(pacman.call_args_list, [
            call(*arguments, '--downloadonly'), call(*arguments),
        ])
        staged_signature = download.call_args_list[0].args[1]
        staged = download.call_args_list[1].args[1]
        self.assertEqual(staged.name, filename)
        self.assertEqual(staged_signature, staged.with_suffix('.zst.sig'))
        url = 'https://umea.archive.pkgbuild.com/packages/f/fakeroot/fakeroot-2%3A1.37.2-1-x86_64.pkg.tar.zst'
        self.assertEqual(download.call_args_list, [
            call(url + '.sig', staged_signature),
            call(url, staged, digest=digest),
        ])
        cached = Path('/var/cache/pacman/pkg')/filename
        self.assertEqual(command.call_args_list, [
            call(['pacman', '--noconfirm', *arguments, '--print', '--print-format', '%r\t%n\t%f\t%h'],
                 capture_output=True, text=True, timeout=60),
            call(['sudo', 'install', '-m', '0644', staged, cached], timeout=60),
            call(['sudo', 'install', '-m', '0644', staged_signature, cached.with_suffix('.zst.sig')],
                 timeout=60),
        ])

    def test_arch_fallback_repairs_a_missing_signature_without_redownloading_the_package(self):
        import linux_native_guest

        digest = 'a'*64
        filename = 'polkit-128-1-x86_64.pkg.tar.zst'
        cached = Path('/var/cache/pacman/pkg')/filename
        signature = cached.with_suffix('.zst.sig')
        transaction = subprocess.CompletedProcess([], 0, stdout=f'extra\tpolkit\t{filename}\t{digest}\n')
        with patch.object(linux_native_guest, 'distribution', return_value='arch'), \
                patch.object(Path, 'is_file', autospec=True, side_effect=lambda path: path == cached), \
                patch.object(linux_native_guest, 'sha256', return_value=digest), \
                patch.object(linux_native_guest, 'privileged', side_effect=[
                    subprocess.CalledProcessError(1, ['pacman']), None]), \
                patch.object(linux_native_guest, 'run', side_effect=[transaction, None]) as command, \
                patch.object(linux_native_guest, 'download') as download:
            linux_native_guest.install_dependencies(('polkit',))

        staged_signature = download.call_args.args[1]
        download.assert_called_once_with(
            f'https://umea.archive.pkgbuild.com/packages/p/polkit/{signature.name}', staged_signature)
        self.assertEqual(staged_signature.name, signature.name)
        self.assertEqual(command.call_args,
                         call(['sudo', 'install', '-m', '0644', staged_signature, signature], timeout=60))

    def test_arch_fallback_rejects_invalid_package_metadata(self):
        import linux_native_guest

        output = subprocess.CompletedProcess([], 0, stdout='core\tfakeroot\tfakeroot-../bad.pkg.tar.zst\t'+'a'*64+'\n')
        with patch.object(linux_native_guest, 'distribution', return_value='arch'), \
                patch.object(linux_native_guest, 'privileged',
                             side_effect=subprocess.CalledProcessError(1, ['pacman'])) as pacman, \
                patch.object(linux_native_guest, 'run', return_value=output) as command, \
                patch.object(linux_native_guest, 'download') as download:
            with self.assertRaisesRegex(ValueError, 'Invalid package metadata'):
                linux_native_guest.install_dependencies(('fakeroot',))
        pacman.assert_called_once_with('-S', '--needed', 'fakeroot', '--downloadonly')
        command.assert_called_once()
        download.assert_not_called()

    def test_arch_local_candidate_download_fallback_only_fetches_repository_dependencies(self):
        import linux_native_guest

        with tempfile.TemporaryDirectory() as temporary:
            candidate = Path(temporary)/'Clash-of-Rust-test.pkg.tar.zst'
            candidate.touch()
            filename = 'libx11-1.8.14-1-x86_64.pkg.tar.zst'
            digest = 'a'*64
            output = subprocess.CompletedProcess([], 0, stdout=(
                f'extra\tlibx11\t{filename}\t{digest}\n'
                f'local\tclash-of-rust\t{candidate}\t\n'
            ))
            arguments = ('-U', candidate)
            with patch.object(linux_native_guest, 'distribution', return_value='arch'), \
                    patch.object(linux_native_guest, 'privileged', side_effect=[
                        subprocess.CalledProcessError(1, ['pacman']), None]) as pacman, \
                    patch.object(linux_native_guest, 'run', side_effect=[output, None, None]) as command, \
                    patch.object(linux_native_guest, 'download') as download:
                linux_native_guest.install_package(candidate)

            self.assertEqual(pacman.call_args_list, [
                call(*arguments, '--downloadonly'), call(*arguments),
            ])
            self.assertEqual(command.call_args_list[0],
                             call(['pacman', '--noconfirm', *arguments, '--print', '--print-format', '%r\t%n\t%f\t%h'],
                                  capture_output=True, text=True, timeout=60))
            url = f'https://umea.archive.pkgbuild.com/packages/l/libx11/{filename}'
            self.assertEqual([request.args[0] for request in download.call_args_list], [url + '.sig', url])
            self.assertEqual(download.call_args.kwargs, {'digest': digest})

    def test_tumbleweed_only_enables_the_signed_repository_for_the_guest_snapshot(self):
        import linux_native_guest
        from linux_compatibility_targets import tumbleweed_target

        metadata = b'signed fixture metadata'
        digest = hashlib.sha256(metadata).hexdigest()
        arm_content = 'https://downloadcontent.opensuse.org/ports/aarch64/tumbleweed/repo/oss/'
        x64_content = 'https://downloadcontent.opensuse.org/tumbleweed/repo/oss/'
        archive = 'https://openqa.opensuse.org/assets/repo/openSUSE-Tumbleweed-oss-aarch64-Snapshot20261117/'
        for machine, arch, snapshot, published, cached_digest, source in (
            ('x86_64', 'x64', '20261118', metadata, digest, x64_content),
            ('x86_64', 'x64', '20261118', b'next snapshot', digest,
             'https://download.opensuse.org/history/20261118/tumbleweed/repo/oss/'),
            ('x86_64', 'x64', '20261118', metadata, 'wrong digest', x64_content),
            ('aarch64', 'arm64', '20261117', metadata, digest, arm_content),
            ('aarch64', 'arm64', '20261117', b'next snapshot', digest, archive),
            ('aarch64', 'arm64', '20261117', metadata, 'wrong digest', arm_content),
        ):
            with self.subTest(arch=arch, source=source, cached_digest=cached_digest):
                target = tumbleweed_target(snapshot, arch, digest)
                self.assertTrue(target.image_url.endswith(f'.{machine}-1.0.0-Cloud-Snapshot{snapshot}.qcow2'))
                with patch.object(linux_native_guest, 'distribution', return_value='opensuse-tumbleweed'), \
                        patch.object(platform, 'machine', return_value=machine), \
                        patch.object(platform, 'freedesktop_os_release', return_value={'VERSION_ID': snapshot}), \
                        patch.dict(linux_native_guest.TARGETS, {'opensuse': (target,)}), \
                        patch.dict(linux_native_guest.TUMBLEWEED_REPOMD, {machine: {snapshot: digest}}), \
                        patch.object(linux_native_guest, 'urlopen') as fetch, \
                        patch.object(Path, 'is_file', return_value=True), \
                        patch.object(linux_native_guest, 'sha256', return_value=cached_digest) as cached, \
                        patch.object(linux_native_guest, 'privileged') as zypper:
                    fetch.return_value.__enter__.return_value.read.return_value = published
                    if cached_digest == 'wrong digest':
                        with self.assertRaisesRegex(RuntimeError, 'does not match the pinned SHA256'):
                            linux_native_guest.refresh()
                    else:
                        linux_native_guest.refresh()
                content = arm_content if arch == 'arm64' else x64_content
                fetch.assert_called_once_with(content + 'repodata/repomd.xml', timeout=15)
                cached.assert_called_once_with(Path('/var/cache/zypp/raw/cor-tumbleweed-snapshot'
                                                    '/repodata/repomd.xml'))
                self.assertEqual(zypper.call_args_list, [
                    call('modifyrepo', '--all', '--disable', timeout=60),
                    call('addrepo', '--check', '--gpgcheck', '--no-refresh',
                         source, 'cor-tumbleweed-snapshot', timeout=90),
                    call('refresh', 'cor-tumbleweed-snapshot', timeout=300),
                ])

    def test_ci_rpm_assembly_uses_the_declared_python_shell(self):
        workflow = (build.ROOT/'.github/workflows/ci.yml').read_text()
        step = workflow.split('- name: Assemble the native RPM compatibility candidate\n', 1)[1]
        options, script = step.split('\n        run: |\n', 1)
        self.assertIn('\n        shell: python', options)
        self.assertIn("        if: matrix.system == 'linux'\n", options)
        script, upload = script.split('\n      - ', 1)
        ast.parse('\n'.join(line.removeprefix(' '*10) for line in script.splitlines()))
        self.assertIn('rpm_candidate()', script)
        upload = upload.split('\n      - ', 1)[0]
        self.assertIn("        if: matrix.system == 'linux'\n", upload)
        self.assertIn('          name: linux-rpm-${{ matrix.arch }}\n', upload)

    def test_zorin_selects_the_pinned_zstd_initramfs(self):
        boot = '\tlinux\t/casper/vmlinuz maybe-ubiquity quiet splash ---\n'
        config = linux_mint_install.automatic_grub(boot, '/casper/initrd.zstd')
        self.assertIn('initrd /casper/initrd.zstd', config)
        self.assertIn('boot=casper automatic-ubiquity only-ubiquity', config)
        self.assertNotIn('maybe-ubiquity', config)
        with self.assertRaisesRegex(ValueError, 'Unsupported Ubiquity initramfs'):
            linux_mint_install.automatic_grub(boot, '/tmp/elsewhere')

    def test_installed_iso_ssh_bootstrap_retries_signed_indexes_before_install(self):
        script = linux_mint_install.INSTALL_SSH
        subprocess.run(['sh', '-n'], input=script, text=True, check=True)
        retry = script[script.index('for delay in '):script.index('apt-get -o Acquire::Retries=3')]
        tools = """\
set -eu
attempt=0
timeout() {
    shift 3
    printf 'apt: %s\\n' "$*"
    attempt=$((attempt+1))
    test "$attempt" -eq "$success"
}
sleep() { printf 'wait: %s\\n' "$1"; }
success="$1"
"""
        for success, status in (('3', 0), ('4', 1)):
            with self.subTest(success=success):
                result = subprocess.run(['sh', '-c', tools + retry, 'apt-bootstrap', success],
                                        capture_output=True, text=True)
                for delay in linux_apt.INDEX_RETRY_DELAYS:
                    self.assertIn(f'wait: {delay}\n', result.stdout)
                self.assertEqual(result.stdout.count('APT::Update::Error-Mode=any update'), 3)
                self.assertEqual(result.returncode, status)

    def test_pop_uses_a_disk_serial_that_virtio_blk_can_report(self):
        from pop_live_install import DISK_DEVICE, DISK_SERIAL, INSTALL

        self.assertLessEqual(len(DISK_SERIAL.encode('ascii')), 20)
        self.assertEqual(DISK_DEVICE.split('serial=', 1)[1], DISK_SERIAL)
        self.assertIn('lsblk --raw --noheadings --nodeps --output RO "$disk"', INSTALL)
        subprocess.run(['sh', '-n'], input=INSTALL, text=True, check=True)

    def test_pop_install_extracts_kernel_and_initrd_from_the_same_live_media(self):
        from pop_live_install import extract_casper_boot

        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            for suite in ('22.04', '24.04'):
                media = f'casper_pop-os_{suite}_amd64_intel_debug'
                members = f'./{media}/vmlinuz.efi\n./{media}/initrd.gz\nother/initrd.gz\n'

                def extract(command, *, stdout, check):
                    self.assertTrue(check)
                    self.assertTrue(command[-1].startswith(f'./{media}/'))
                    stdout.write(command[-1].encode())

                with patch.object(subprocess, 'check_output', return_value=members), \
                        patch.object(subprocess, 'run', side_effect=extract):
                    kernel, initrd, path = extract_casper_boot(directory/'pop.iso', directory)
                self.assertEqual(path, f'/{media}')
                self.assertTrue(kernel.read_bytes().endswith(b'/vmlinuz.efi'))
                self.assertTrue(initrd.read_bytes().endswith(b'/initrd.gz'))

    def test_pop_installer_uses_casper_media_and_the_native_serial_device(self):
        import pop_live_install

        for arch, terminal, variant in (
                ('x86_64', 'ttyS0', 'amd64_intel_debug_377'),
                ('aarch64', 'ttyAMA0', 'arm64_generic_debug_217')):
            with self.subTest(arch=arch), tempfile.TemporaryDirectory() as temporary:
                directory = Path(temporary)
                media = f'/casper_pop-os_24.04_{variant}'
                boot = (directory/'vmlinuz', directory/'initrd', media, directory/'share')
                command = ['qemu-system-'+arch, '-serial', 'stdio', '-device', pop_live_install.DISK_DEVICE]
                with patch.object(pop_live_install, 'installer_media', return_value=boot) as stage, \
                        patch.object(Path, 'is_socket', return_value=True), \
                        patch.object(pop_live_install, 'Console') as console, \
                        patch.object(subprocess, 'Popen') as launch:
                    console.return_value.command.return_value = 'cor-pop-install-complete'
                    launch.return_value.wait.return_value = 0
                    launch.return_value.poll.return_value = 0
                    pop_live_install.install(directory/'pop.iso', directory, 'public-key', command,
                                             directory/'installer.log', linux_mint_install.SSH_UNIT, 'install-ssh',
                                             architecture=arch)
                arguments = launch.call_args.args[0]
                kernel_args = arguments[arguments.index('-append')+1].split()
                self.assertIn(f'live-media-path={media}', kernel_args)
                self.assertIn(f'systemd.debug_shell={terminal}', kernel_args)
                self.assertIn(f'systemd.mask=serial-getty@{terminal}.service', kernel_args)
                self.assertIn(f'TTYPath=/dev/{terminal}', stage.call_args.args[3].splitlines())
                if arch == 'aarch64':
                    self.assertIn(f'console={terminal},115200', kernel_args)
                    self.assertIn('systemd.mask=distinst-v2.service', kernel_args)
                    self.assertIn('scsi-cd,drive=compat-iso,bus=compat-scsi.0', arguments)
                    self.assertIn(f'file={directory/"pop.iso"},if=none,media=cdrom,readonly=on,id=compat-iso',
                                  arguments)
                    self.assertNotIn('-cdrom', arguments)
                    self.assertEqual(console.return_value.command.call_args_list[0],
                                     call('systemctl start --no-block dbus.service systemd-logind.service && '
                                          'until systemctl is-active --quiet dbus.service && '
                                          'systemctl is-active --quiet systemd-logind.service && '
                                          'test -S /run/dbus/system_bus_socket; do sleep 5; done && '
                                          'udevadm wait --timeout=45 /dev/vda',
                                          timeout=pop_live_install.ARM_LIVE_SERVICES_TIMEOUT))
                else:
                    self.assertEqual(arguments[arguments.index('-cdrom')+1], directory/'pop.iso')
                    self.assertNotIn('systemd.mask=distinst-v2.service', kernel_args)
                console.return_value.command.assert_any_call(
                    f'sh /mnt/cor-test/install.sh {pop_live_install.DISK_SERIAL} {media}',
                    timeout=5400 if arch == 'aarch64' else 2100)

    def test_arm_vm_targets_install_the_virtio_net_rom(self):
        target = replace(linux_ci.target_for('ubuntu', '20.04', 'x64'), arch='arm64', full_desktop=True)
        self.assertIn('ipxe-qemu', target.matrix_entry(published_update=True)['qemu'].split())

    def test_cosmic_desktop_vm_installs_qemu_opengl_modules(self):
        for arch in ('x64', 'arm64'):
            with self.subTest(arch=arch):
                target = replace(linux_ci.target_for('pop', '24.04', arch), full_desktop=True)
                tools = target.matrix_entry()['qemu'].split()
                self.assertIn('qemu-system-modules-opengl', tools)
                self.assertIn('qemu-system-gui', tools)

    def test_versioned_native_packages_and_receipt_never_accept_other_bytes(self):
        from linux_native_package import native_version, verify_rpm

        self.assertEqual(native_version('0.7.3-fix.2.install', '~'), '0.7.3~fix.2.install')
        self.assertEqual(native_version('0.7.3-fix.2.install', 'pre.'), '0.7.3pre.fix.2.install')
        self.assertEqual(native_version('0.7.3-dev.1.tui-and-lists', '~'), '0.7.3~dev.1.tui+and+lists')
        self.assertEqual(native_version('0.7.3-1', 'pre.'), '0.7.3pre.1')
        self.assertEqual(native_version('0.7.3', '~'), '0.7.3')
        with self.assertRaises(ValueError):
            native_version('0.7.3-../injected', '~')
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            name = 'Clash-of-Rust-0.7.3-linux-x86_64.rpm'
            binary = root/name
            binary.write_bytes(b'verified')
            source = {'version': '0.7.3', 'arch': 'x64', 'commit': self.source_commit,
                      'ci_run_id': 123, 'sha256': 'a'*64}
            build.write_json(root/'rpm-receipt.json', {
                'schema': 1, 'commit': self.source_commit, 'ci_run_id': 123,
                'source_sha256': source['sha256'], 'package': name, 'sha256': build.sha256(binary),
            })
            self.assertEqual(verify_rpm(root, source), binary)
            with self.assertRaisesRegex(ValueError, 'differs'):
                verify_rpm(root, source | {'ci_run_id': 124})
            binary.write_bytes(b'not the tested RPM')
            with self.assertRaisesRegex(ValueError, 'differs'):
                verify_rpm(root, source)

    def test_arch_build_runs_makepkg_from_the_staged_recipe_directory(self):
        from linux_native_package import build_arch

        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            deb = root/'verified.deb'
            deb.write_bytes(b'candidate')
            digest = build.sha256(deb)
            package_name = 'clash-of-rust-0.7.3pre.dev.1.tui+and+lists-1-x86_64.pkg.tar.zst'

            def makepkg(command, *, cwd, check, stdout=None):
                self.assertNotEqual(cwd, build.ROOT)
                self.assertTrue(check)
                self.assertIn('AbortOnFail', (cwd/'PKGBUILD').read_text())
                self.assertEqual((cwd/'linux-before-replace.sh').read_bytes(),
                                 (build.ROOT/'installer/linux-before-replace.sh').read_bytes())
                self.assertIn('install=clash-of-rust.install', (cwd/'PKGBUILD').read_text())
                self.assertIn('post_install()', (cwd/'clash-of-rust.install').read_text())
                self.assertEqual(build.sha256(cwd/'candidate.deb'), digest)
                self.assertIn('pkgver=0.7.3pre.dev.1.tui+and+lists', (cwd/'PKGBUILD').read_text())
                if command == ['makepkg', '--printsrcinfo']:
                    stdout.write('pkgname = clash-of-rust\narch = x86_64\nsource = candidate.deb\n'
                                 f'pkgver = 0.7.3pre.dev.1.tui+and+lists\nsha256sums = {digest}\n')
                else:
                    self.assertEqual(command, ['makepkg', '--cleanbuild', '--noconfirm', '--nodeps'])
                    (cwd/package_name).write_bytes(b'arch package')

            with patch.object(subprocess, 'run', side_effect=makepkg) as commands:
                result = build_arch(deb, '0.7.3-dev.1.tui-and-lists', root/'output', digest)
            self.assertEqual(commands.call_count, 2)
            self.assertEqual(result, root/'output'/'Clash-of-Rust-0.7.3-dev.1.tui-and-lists-linux-x86_64.pkg.tar.zst')
            self.assertEqual(result.read_bytes(), b'arch package')

    def client(self, suite, run_changes=None, jobs=None, receipt_changes=None,
               bad_digest=False, expired=False, missing_input=False, published_update=False):
        source = {'id': 123, 'path': '.github/workflows/ci.yml', 'head_sha': self.source_commit,
                  'repository': {'full_name': self.repository},
                  'head_repository': {'full_name': self.repository},
                  'status': 'completed', 'conclusion': 'success', 'event': 'push',
                  'head_branch': 'main'}
        run = source | {'id': 456, 'event': 'workflow_dispatch', 'run_attempt': 2,
                        'head_branch': 'different-ref',
                        'path': '.github/workflows/' + compatibility.WORKFLOWS[suite]}
        run.update(run_changes or {})
        inputs = [{'id': number, 'name': name, 'digest': 'sha256:' + 'b' * 64,
                   'expired': False, 'workflow_run': {'id': 123, 'head_sha': self.source_commit}}
                  for number, name in enumerate(compatibility.input_names(suite), 1)]
        receipt = {'schema': 1, 'suite': suite, 'commit': self.source_commit,
                   'ci_run_id': 123, 'run_id': 456, 'run_attempt': 2,
                   'checks': compatibility.CHECKS[suite],
                   'inputs': [{key: item[key] for key in ('id', 'name', 'digest')} for item in inputs],
                   **compatibility.desktop_targets(suite)}
        receipt.update(compatibility.container_targets(suite, published_update=published_update))
        if published_update:
            receipt['published_update'] = True
        if suite in ('linuxmint', 'pop', 'zorin', 'fedora', 'opensuse', 'arch'):
            source_kind = 'iso' if suite in ('linuxmint', 'pop', 'zorin') else 'cloud'
            images = [
                {'release': target.release, 'arch': target.arch, 'url': target.image_url,
                 'sha256': target.image_digest} for target in linux_ci.TARGETS[suite]
                if not target.basic_container_image(published_update)]
            if images:
                receipt[source_kind+'_targets'] = images
        candidate = {'id': 321, 'name': 'linux-arch-x64-attempt-1', 'digest': 'sha256:' + 'a' * 64}
        if suite == 'arch':
            receipt['arch_package'] = candidate.copy()
        receipt.update(receipt_changes or {})
        stream = io.BytesIO()
        with zipfile.ZipFile(stream, 'w') as archive:
            archive.writestr('compatibility.json', json.dumps(receipt))
        blob = stream.getvalue()
        artifact = {'id': 789, 'name': compatibility.report_name(suite, 2), 'expired': expired,
                    'size_in_bytes': len(blob),
                    'digest': 'sha256:' + ('0' * 64 if bad_digest else hashlib.sha256(blob).hexdigest()),
                    'workflow_run': {'id': 456, 'head_sha': self.source_commit}}
        records = jobs if jobs is not None else [
            {'name': name, 'status': 'completed', 'conclusion': 'success', 'run_attempt': 1}
            for name in compatibility.required_jobs(suite) | {compatibility.REPORT_JOBS[suite]}]

        def request(path, raw=False):
            if path.startswith('/actions/workflows/'):
                return {'workflow_runs': [run]}
            if path == '/actions/runs/123':
                return source
            if path == '/actions/runs/456':
                return run
            if path.startswith('/actions/runs/123/artifacts?'):
                return {'artifacts': inputs[:-1] if missing_input else inputs}
            if path.startswith('/actions/runs/456/artifacts?'):
                return {'artifacts': [artifact, candidate | {
                    'expired': False, 'size_in_bytes': 42,
                    'workflow_run': {'id': 456, 'head_sha': self.source_commit},
                }] if suite == 'arch' else [artifact]}
            if '/jobs?' in path:
                return {'jobs': records, 'total_count': len(records)}
            if path == '/actions/artifacts/789/zip' and raw:
                return blob
            self.fail('Unexpected compatibility request: ' + path)
        request.repo = self.repository
        return request, source, receipt

    def test_release_accepts_only_complete_same_source_compatibility_receipts(self):
        for suite in compatibility.WORKFLOWS:
            client, source, receipt = self.client(suite)
            self.assertEqual(compatibility.verified_suite(client, source, suite), receipt)
            for change in ({'status': 'in_progress'}, {'conclusion': 'failure'},
                           {'head_sha': 'b' * 40}, {'event': 'pull_request'},
                           {'head_repository': {'full_name': 'external/fork'}}):
                with self.subTest(suite=suite, change=change), self.assertRaises(ValueError):
                    selected, source, _ = self.client(suite, run_changes=change)
                    compatibility.verified_suite(selected, source, suite, 456)

    def test_receipt_rejects_expiry_corruption_missing_inputs_and_stale_identity(self):
        for suite in compatibility.WORKFLOWS:
            for changes in ({'bad_digest': True}, {'expired': True}, {'missing_input': True},
                            {'receipt_changes': {'ci_run_id': 122}},
                            {'receipt_changes': {'run_attempt': 1}},
                            {'receipt_changes': {'schema': True}},
                            {'receipt_changes': {'checks': ['system_proxy']}},
                            {'receipt_changes': {'inputs': []}},
                            {'receipt_changes': {'commit': 'b' * 40}}):
                with self.subTest(suite=suite, changes=changes), self.assertRaises(ValueError):
                    client, source, _ = self.client(suite, **changes)
                    compatibility.verified_suite(client, source, suite)

    def test_compatibility_never_accepts_missing_skipped_or_failed_jobs(self):
        for suite in compatibility.WORKFLOWS:
            jobs = [{'name': name, 'status': 'completed', 'conclusion': 'success'}
                    for name in sorted(compatibility.required_jobs(suite)
                                       | {compatibility.REPORT_JOBS[suite]})]
            for selected in (jobs[:-1],
                             [jobs[0] | {'conclusion': 'skipped'}, *jobs[1:]],
                             [jobs[0] | {'conclusion': 'failure'}, *jobs[1:]]):
                with self.subTest(suite=suite, jobs=selected), self.assertRaises(ValueError):
                    client, source, _ = self.client(suite, jobs=selected)
                    compatibility.verified_suite(client, source, suite)

    def test_linux_release_receipts_attest_exactly_the_basic_checks(self):
        for suite in linux_ci.TARGETS:
            with self.subTest(suite=suite):
                client, source, receipt = self.client(suite)
                self.assertEqual(receipt['checks'], ['system_proxy', 'tun', 'terminal_update']
                                 if suite == 'arch' else ['system_proxy', 'tun'])
                self.assertEqual(compatibility.verified_suite(client, source, suite), receipt)
                for checks in (['system_proxy'], ['system_proxy', 'tun', 'desktop_login']):
                    client, source, _ = self.client(suite, receipt_changes={'checks': checks})
                    with self.assertRaisesRegex(ValueError, 'differs from the selected CI artifacts or checks'):
                        compatibility.verified_suite(client, source, suite)

    def test_debian_container_receipt_requires_every_pinned_image_or_explicit_update_mode(self):
        suite = 'debian'
        images = compatibility.container_targets(suite)['container_targets']
        self.assertEqual({(item['release'], item['arch']) for item in images},
                         {(version, arch) for version in ('12', '13') for arch in ('x64', 'arm64')})
        for item in images:
            self.assertRegex(item['image'], r'\Adocker\.io/library/debian@sha256:[0-9a-f]{64}\Z')
        for entry in compatibility.suite_matrix(suite)['include']:
            self.assertEqual((entry['timeout'], entry['qemu'], entry['vm_cache_prefix']), (15, '', ''))
        self.assertTrue(all(bool(entry['qemu']) == (entry['arch'] == 'x64') for entry in
                            compatibility.suite_matrix(suite, published_update=True)['include']))
        client, source, _ = self.client(suite, receipt_changes={'container_targets': images[1:]})
        with self.assertRaisesRegex(ValueError, 'differs from the selected CI artifacts or checks'):
            compatibility.verified_suite(client, source, suite)
        client, source, receipt = self.client(suite, published_update=True)
        self.assertEqual(compatibility.verified_suite(client, source, suite), receipt)

    def test_fedora_receipt_binds_each_architecture_to_its_official_archive(self):
        suite = 'fedora'
        entries = compatibility.container_targets(suite)['container_targets']
        self.assertEqual({(entry['release'], entry['arch']) for entry in entries},
                         {(release, arch) for release in ('44', '45') for arch in ('x64', 'arm64')})
        for entry in entries:
            archive = entry['image_archive']
            architecture = {'x64': 'x86_64', 'arm64': 'aarch64'}[entry['arch']]
            self.assertTrue(archive['url'].endswith(f'.{architecture}.oci.tar.xz'))
            self.assertRegex(archive['sha256'], r'\A[a-f0-9]{64}\Z')
        client, source, receipt = self.client(suite)
        self.assertEqual(compatibility.verified_suite(client, source, suite), receipt)
        changed = {**entries[0], 'image_archive': {**entries[0]['image_archive'], 'sha256': '0'*64}}
        client, source, _ = self.client(suite, receipt_changes={'container_targets': [changed, *entries[1:]]})
        with self.assertRaisesRegex(ValueError, 'differs from the selected CI artifacts or checks'):
            compatibility.verified_suite(client, source, suite)
        self.assertEqual(compatibility.container_targets(suite, published_update=True)['container_targets'],
                         [entry for entry in entries if entry['arch'] == 'arm64'])

    def test_opensuse_basic_uses_containers_and_published_updates_keep_cloud_images(self):
        suite = 'opensuse'
        basic = compatibility.suite_matrix(suite)['include']
        update = compatibility.suite_matrix(suite, published_update=True)['include']
        self.assertEqual(len(basic), 6)
        self.assertTrue(all(not entry['qemu'] and not entry['vm_cache_prefix'] for entry in basic))
        self.assertTrue(all(bool(entry['qemu']) == (entry['arch'] == 'x64') for entry in update))
        for published_update in (False, True):
            with self.subTest(published_update=published_update):
                client, source, receipt = self.client(suite, published_update=published_update)
                self.assertEqual('cloud_targets' in receipt, published_update)
                self.assertIn('container_targets', receipt)
                if published_update:
                    self.assertTrue(all(target['arch'] == 'arm64' for target in receipt['container_targets']))
                self.assertEqual(compatibility.verified_suite(client, source, suite), receipt)

        entries = compatibility.container_targets(suite)['container_targets']
        self.assertTrue(all('image_rootfs' not in entry for entry in entries))
        self.assertTrue(all(re.search(r'@sha256:[a-f0-9]{64}\Z', entry['image']) for entry in entries))
        stale = [{**entry, 'image': entry['image'].replace(entry['image'][-8:], '0'*8)}
                 if index == 0 else entry for index, entry in enumerate(entries)]
        client, source, _ = self.client(suite, receipt_changes={'container_targets': stale})
        with self.assertRaisesRegex(ValueError, 'differs from the selected CI artifacts or checks'):
            compatibility.verified_suite(client, source, suite)

    def test_arch_uses_the_container_for_basics_and_keeps_the_tested_artifact(self):
        for published_update in (False, True):
            with self.subTest(published_update=published_update):
                target, = compatibility.suite_matrix('arch', published_update=published_update)['include']
                self.assertEqual(bool(target['qemu']), published_update)
                client, source, receipt = self.client('arch', published_update=published_update)
                self.assertEqual('container_targets' in receipt, not published_update)
                self.assertEqual('cloud_targets' in receipt, published_update)
                self.assertIn('arch_package', receipt)
                self.assertIn('terminal_update', receipt['checks'])
                self.assertEqual(compatibility.verified_suite(client, source, 'arch'), receipt)

    def test_basic_receipts_do_not_claim_desktop_checks(self):
        for suite in linux_ci.TARGETS:
            with self.subTest(suite=suite):
                for entry in compatibility.suite_matrix(suite)['include']:
                    self.assertFalse(entry['qemu'])
                    self.assertFalse(entry['vm_cache_prefix'])
                client, source, receipt = self.client(suite)
                self.assertNotIn('full_desktop_targets', receipt)
                self.assertEqual(compatibility.verified_suite(client, source, suite), receipt)
                target = linux_ci.TARGETS[suite][0]
                client, source, _ = self.client(suite, receipt_changes={
                    'full_desktop_targets': [{'release': target.release, 'arch': target.arch}],
                })
                with self.assertRaisesRegex(ValueError, 'differs from the selected CI artifacts or checks'):
                    compatibility.verified_suite(client, source, suite)

    def test_ubuntu_derived_containers_bind_distribution_inputs_and_preserve_update_vms(self):
        for suite, filenames, releases in (
                ('linuxmint', {'release-keyring.deb', 'base-files.deb'}, {'21.3', '22.3'}),
                ('pop', {'release-keyring.deb'}, {'22.04', '24.04'}),
                ('zorin', {'patches.asc', 'base-files.deb'}, {'17.3', '18.2'})):
            with self.subTest(suite=suite):
                basic = compatibility.suite_matrix(suite)['include']
                pairs = {(version, 'x64') for version in releases}
                if suite == 'pop':
                    pairs.add(('24.04', 'arm64'))
                self.assertEqual({(entry['release'], entry['arch']) for entry in basic}, pairs)
                self.assertTrue(all(not entry['qemu'] for entry in basic))
                self.assertTrue(all(bool(entry['qemu']) == (entry['arch'] == 'x64') for entry in
                                    compatibility.suite_matrix(suite, published_update=True)['include']))
                client, source, receipt = self.client(suite)
                self.assertEqual(compatibility.verified_suite(client, source, suite), receipt)
                targets = receipt['container_targets']
                for target in targets:
                    self.assertEqual(set(target['distribution_inputs']), filenames)
                    for record in target['distribution_inputs'].values():
                        self.assertTrue(record['url'].startswith('https://'))
                        self.assertRegex(record['sha256'], r'\A[0-9a-f]{64}\Z')
                missing = {key: value for key, value in targets[0].items() if key != 'distribution_inputs'}
                client, source, _ = self.client(suite, receipt_changes={
                    'container_targets': [missing, *targets[1:]],
                })
                with self.assertRaisesRegex(ValueError, 'differs from the selected CI artifacts or checks'):
                    compatibility.verified_suite(client, source, suite)

    def test_arch_artifact_binds_the_actual_producing_attempt_and_identity(self):
        target, = linux_ci.TARGETS['arch']
        run = {'id': 456, 'run_attempt': 2, 'head_sha': self.source_commit}
        jobs = [{'name': f'Linux / {target.distribution} verified package', 'run_attempt': 1}]
        artifact = {'id': 321, 'name': 'linux-arch-x64-attempt-1', 'digest': 'sha256:' + 'a' * 64,
                    'expired': False, 'size_in_bytes': 42,
                    'workflow_run': {'id': 456, 'head_sha': self.source_commit}}
        expected = {key: artifact[key] for key in ('id', 'name', 'digest')}
        self.assertEqual(compatibility.arch_package_artifact(run, jobs, [artifact]), expected)
        for change in (
                {'name': 'linux-arch-x64-attempt-2'},
                {'id': True},
                {'digest': 'sha256:' + 'z' * 64},
                {'expired': True},
                {'size_in_bytes': 0},
                {'size_in_bytes': compatibility.ARCH_PACKAGE_LIMIT + 128 * 1024 + 1},
                {'workflow_run': {'id': 999, 'head_sha': self.source_commit}},
                {'workflow_run': {'id': 456, 'head_sha': 'b' * 40}},
        ):
            with self.subTest(change=change), self.assertRaises(ValueError):
                compatibility.arch_package_artifact(run, jobs, [artifact | change])
        with self.assertRaises(ValueError):
            compatibility.arch_package_artifact(run, jobs, [artifact, artifact])
        for attempt in (None, 0, 3, True):
            with self.subTest(attempt=attempt), self.assertRaises(ValueError):
                compatibility.arch_package_artifact(run, [jobs[0] | {'run_attempt': attempt}], [artifact])

    def test_mint_receipt_requires_both_pinned_iso_digests(self):
        _, _, receipt = self.client('linuxmint', published_update=True)
        targets = receipt['iso_targets']
        self.assertEqual({target['release'] for target in targets}, {'21.3', '22.3'})
        self.assertEqual(compatibility.input_names('linuxmint'),
                         ('package-linux-x64', 'linux-tun-test-x64', 'dependency-snapshot'))
        for changed in ([targets[0]], [targets[0], targets[1] | {'sha256': 'f' * 64}]):
            with self.subTest(changed=changed):
                client, source, _ = self.client('linuxmint', receipt_changes={'iso_targets': changed},
                                                published_update=True)
                with self.assertRaisesRegex(ValueError, 'differs from the selected CI artifacts or checks'):
                    compatibility.verified_suite(client, source, 'linuxmint')

    def test_record_accepts_its_own_running_job_and_binds_exact_ci_inputs(self):
        for suite in compatibility.WORKFLOWS:
            jobs = [{'name': name, 'status': 'completed', 'conclusion': 'success', 'run_attempt': 1}
                    for name in compatibility.required_jobs(suite)]
            jobs.append({'name': compatibility.REPORT_JOBS[suite],
                         'status': 'in_progress', 'conclusion': None})
            client, _, receipt = self.client(suite, jobs=jobs)
            with tempfile.TemporaryDirectory() as temporary, \
                    patch.object(compatibility, 'commit', return_value=self.source_commit), \
                    patch.dict(os.environ, {'GITHUB_RUN_ID': '456', 'GITHUB_RUN_ATTEMPT': '2',
                                            'GITHUB_STEP_SUMMARY': ''}):
                output = Path(temporary) / 'compatibility.json'
                compatibility.record(client, suite, 123, output)
                self.assertEqual(json.loads(output.read_text()), receipt)

    def test_workflow_jobs_and_inputs_cover_all_fixed_linux_targets(self):
        self.assertEqual(len(compatibility.required_jobs('android')), 12)
        self.assertEqual(compatibility.RELEASE_SUITES, ('android', 'ubuntu'))
        workflows = build.ROOT / '.github/workflows'
        shared = (workflows / 'linux-compatibility.yml').read_text()
        for suite, pairs in (
                ('ubuntu', {(version, arch) for version in ('20.04', '22.04', '24.04', '26.04')
                            for arch in ('x64', 'arm64')}),
                ('debian', {(version, arch) for version in ('12', '13') for arch in ('x64', 'arm64')})):
            wrapper = (workflows / compatibility.WORKFLOWS[suite]).read_text()
            matrix = compatibility.suite_matrix(suite)['include']
            self.assertEqual({(entry['release'], entry['arch']) for entry in matrix}, pairs)
            self.assertEqual(len(matrix), len(pairs))
            self.assertEqual(len(compatibility.required_jobs(suite)), len(pairs) + 1)
            self.assertTrue(all('latest' not in entry['os'] for entry in matrix))
            for entry in matrix:
                direct = suite == 'ubuntu' and entry['release'] != '20.04'
                runner_release = entry['release'] if direct else '24.04'
                suffix = '-arm' if entry['arch'] == 'arm64' else ''
                self.assertEqual(entry['os'], f'ubuntu-{runner_release}{suffix}')
                self.assertFalse(entry['qemu'])
            self.assertIn('workflow_dispatch:', wrapper)
            self.assertIn('name: Linux\n', wrapper)
            self.assertIn('uses: ./.github/workflows/linux-compatibility.yml', wrapper)
            self.assertIn(f'suite: {suite}\n', wrapper)
            self.assertIn('name: ' + compatibility.REPORT_JOBS[suite].removeprefix('Linux / '), shared)
        self.assertEqual(compatibility.input_names('debian'),
                         ('package-linux-x64', 'package-linux-arm64',
                          'linux-tun-test-x64', 'linux-tun-test-arm64', 'dependency-snapshot'))
        self.assertEqual(len(release.CI_JOBS), 13)
        self.assertIn('Prepare Android Maven dependencies', release.CI_JOBS)

    def test_compatibility_identity_accepts_arch_rolling_version_without_weakening_other_checks(self):
        matches = release_package.compatibility_identity_matches
        self.assertTrue(matches(('arch', '', 'x64'), ('arch', '', 'x64')))
        self.assertTrue(matches(('arch', '20261108.0.623074', 'x64'), ('arch', '', 'x64')))
        self.assertFalse(matches(('arch', '20261108.0.623074', 'arm64'), ('arch', '', 'x64')))
        self.assertFalse(matches(('debian', '13', 'x64'), ('arch', '', 'x64')))
        self.assertFalse(matches(('ubuntu', '24.04', 'x64'), ('ubuntu', '22.04', 'x64')))
        self.assertFalse(matches(('ubuntu', '24.04', 'x64'), ('ubuntu', '', 'x64')))

    def test_installed_candidate_receipt_binds_runtime_and_inputs_only_after_success(self):
        source = 'a' * 40
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            package = root/'dist/candidate.deb'
            package.parent.mkdir()
            package.write_bytes(b'candidate')
            binary = root/'target/linux-tun-test'
            binary.parent.mkdir()
            binary.write_bytes(b'probe')
            report = root/'target/linux-report/installed-candidate.json'
            receipt = {'commit': source, 'ci_run_id': 123, 'system': 'linux', 'arch': 'arm64',
                       'package': package.name, 'sha256': build.sha256(package),
                       'linux_tun_test_sha256': build.sha256(binary), 'tests_passed': True}
            build.write_json(package.with_name('package-receipt.json'), receipt)
            build.write_json(report, {'stale': True})
            with patch.object(release_package, 'ROOT', root), \
                    patch.object(release_package, 'is_disposable_test_environment', return_value=True), \
                    patch.object(release_package, 'host_arch', return_value='arm64'), \
                    patch.object(release_package, 'commit', return_value=source), \
                    patch.object(platform, 'freedesktop_os_release',
                                 return_value={'ID': 'ubuntu', 'VERSION_ID': '22.04'}), \
                    patch.object(platform, 'release', return_value='fixture-kernel'), \
                    patch.object(ci_test_policy, 'extended_tests', return_value=False), \
                    patch.object(release_package, 'prepare_compatibility_environment'), \
                    patch.object(release_package, 'linux_package_tests',
                                 side_effect=RuntimeError('installed probe failed')) as installed:
                with self.assertRaisesRegex(RuntimeError, 'installed probe failed'):
                    release_package.run_compatibility('ubuntu', '22.04', 'arm64')
                self.assertFalse(report.exists())
                installed.side_effect = None
                release_package.run_compatibility('ubuntu', '22.04', 'arm64')
            self.assertEqual(json.loads(report.read_text()), {
                'schema': 1, 'distribution': 'ubuntu', 'version_id': '22.04', 'arch': 'arm64',
                'kernel': 'fixture-kernel', 'commit': source, 'ci_run_id': 123, 'package': package.name,
                'package_sha256': receipt['sha256'], 'linux_tun_test_sha256': receipt['linux_tun_test_sha256'],
                'extended_tests': False, 'tests_passed': True,
            })

    def test_hosted_compatibility_uses_verified_ci_package_and_no_guest(self):
        with tempfile.TemporaryDirectory() as temporary, \
                patch.dict(os.environ, {'GITHUB_ACTIONS': 'true', 'GH_TOKEN': 'fixture-token',
                                        'ImageVersion': 'fixture-image'}, clear=True), \
                patch.object(sys, 'argv', ['linux_ci.py', 'verify', '--package-run-id', '123',
                                          '--suite', 'ubuntu', '--release', '26.04',
                                          '--expect-arch', 'x64']), \
                patch.object(linux_ci, 'require_actions'), \
                patch.object(linux_ci, 'host_arch', return_value='x64'), \
                patch.object(linux_ci, 'REPORT', Path(temporary)), \
                patch.object(linux_ci, 'fetch_compatibility_package') as fetch, \
                patch.object(linux_ci, 'vm_test') as guest, \
                patch.object(linux_ci.subprocess, 'run') as execute:
            linux_ci.main()
            report = json.loads((Path(temporary)/'linux-runner.json').read_text())
        fetch.assert_called_once_with(123, 'x64')
        guest.assert_not_called()
        execute.assert_called_once()
        self.assertEqual(execute.call_args.args[0], [sys.executable, 'scripts/test-release-package.py',
                                                    '--linux-compat', '--expect-linux', 'ubuntu', '26.04',
                                                    '--expect-arch', 'x64'])
        self.assertNotIn('GH_TOKEN', execute.call_args.kwargs['env'])
        self.assertEqual(report['kernel'], os.uname().release)
        self.assertEqual(report['runner'], 'ubuntu-26.04')
        self.assertEqual(report['runner_image'], 'fixture-image')
        self.assertTrue(report['success'])

    def test_ubuntu_arm64_runs_native_checks_and_published_update_without_a_guest(self):
        target = linux_ci.target_for('ubuntu', '26.04', 'arm64')
        with tempfile.TemporaryDirectory() as temporary, \
                patch.dict(os.environ, {'GH_TOKEN': 'fixture-token', 'GITHUB_TOKEN': 'fixture-token'},
                           clear=True), \
                patch.object(linux_ci, 'REPORT', Path(temporary)), \
                patch.object(linux_ci, 'fetch_compatibility_package') as fetch, \
                patch.object(linux_ci, 'run') as execute, \
                patch.object(linux_ci, 'vm_test') as guest:
            linux_ci.hosted_test(123, target, Path('/update-fixture'))
            report = json.loads((Path(temporary)/'linux-runner.json').read_text())
        fetch.assert_called_once_with(123, 'arm64')
        native, update = execute.call_args_list
        self.assertNotIn('--prepare-desktop-login', native.args[0])
        self.assertIn(Path('/update-fixture'), update.args[0])
        for invocation in (native, update):
            self.assertNotIn('COR_CI_EXTENDED_TESTS', invocation.kwargs['env'])
        guest.assert_not_called()
        self.assertTrue(report['success'])

    def test_every_arm64_workflow_target_uses_a_native_container_even_in_x64_update_mode(self):
        for suite, targets in linux_ci.TARGETS.items():
            for target in targets:
                if target.arch != 'arm64':
                    continue
                with self.subTest(suite=suite, release=target.release):
                    matrix = target.matrix_entry()
                    self.assertFalse(target.full_desktop)
                    self.assertTrue(matrix['os'].endswith('-arm'))
                    self.assertEqual((matrix['qemu'], matrix['vm_cache_prefix']), ('', ''))
                    self.assertEqual(matrix, target.matrix_entry(published_update=True))
                    if archive := target.container_image_archive():
                        self.assertRegex(archive['sha256'], r'\A[a-f0-9]{64}\Z')
                    else:
                        self.assertRegex(target.basic_container_image(), r'@sha256:[a-f0-9]{64}\Z')
                    self.assertEqual(target.basic_container_image(), target.basic_container_image(True))


class ReleaseTests(unittest.TestCase):
    commit = 'a' * 40
    version = '0.4.11'
    tag = 'v0.4.11'
    notes = 'Reviewed release notes\n'

    def setUp(self):
        printing = patch('builtins.print')
        printing.start()
        self.addCleanup(printing.stop)

    def test_optional_rpm_is_bound_to_the_tested_deb_and_never_changes_baseline(self):
        name = f'Clash-of-Rust-{self.version}-linux-aarch64.rpm'
        self.assertNotIn(name, release.filenames(self.version))
        self.assertEqual(release.filenames(self.version, rpm_arches=('arm64',)) - release.filenames(self.version),
                         {name, name+'.sha256'})
        self.assertEqual(compatibility.rpm_architectures(('fedora',)), ('x64', 'arm64'))
        self.assertEqual(compatibility.rpm_architectures(('fedora', 'opensuse')), ('x64', 'arm64'))
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            deb = directory/f'Clash-of-Rust-{self.version}-linux-arm64.deb'
            deb.write_bytes(b'tested DEB bytes')
            (directory/f'Clash-of-Rust-{self.version}-linux-amd64.deb').write_bytes(b'other architecture')
            binary = b'identical payload packaged as RPM'
            receipt = {'schema': 1, 'commit': self.commit, 'ci_run_id': 77,
                       'source_sha256': build.sha256(deb), 'package': name,
                       'sha256': hashlib.sha256(binary).hexdigest()}
            stream = io.BytesIO()
            with zipfile.ZipFile(stream, 'w') as archive:
                archive.writestr(name, binary)
                archive.writestr('rpm-receipt.json', json.dumps(receipt))
            payload = stream.getvalue()
            record = {'id': 55, 'name': 'linux-rpm-arm64', 'expired': False,
                      'workflow_run': {'id': 77, 'head_sha': self.commit},
                      'digest': 'sha256:' + hashlib.sha256(payload).hexdigest()}

            def client(path, raw=False):
                if path == '/actions/runs/77':
                    return {'path': '.github/workflows/ci.yml'}
                if path == '/actions/runs/77/artifacts?per_page=100':
                    return {'artifacts': [record]}
                if path == '/actions/artifacts/55/zip' and raw:
                    return payload
                self.fail(path)

            release.download_release_rpm(client, 77, self.commit, self.version, directory, 'arm64')
            self.assertEqual((directory/name).read_bytes(), binary)
            self.assertEqual((directory/(name+'.sha256')).read_text(), receipt['sha256']+'\n')
            deb.write_bytes(b'wrong DEB')
            with self.assertRaisesRegex(ValueError, 'RPM receipt differs'):
                release.download_release_rpm(client, 77, self.commit, self.version, directory, 'arm64')

    def test_arch_release_requires_the_tested_package_and_source_deb(self):
        name = f'Clash-of-Rust-{self.version}-linux-x86_64.pkg.tar.zst'
        self.assertEqual(release.filenames(self.version, include_arch=True) - release.filenames(self.version),
                         {name, name+'.sha256'})
        self.assertIn(name, release.release_notes_with_downloads(
            self.notes, 'example/project', self.version, self.tag, commit=self.commit, include_arch=True))
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            deb = directory/f'Clash-of-Rust-{self.version}-linux-amd64.deb'
            deb.write_bytes(b'tested DEB bytes')
            binary = b'arch candidate'
            receipt = {'schema': 1, 'commit': self.commit, 'ci_run_id': 77,
                       'source_sha256': build.sha256(deb), 'package': name,
                       'sha256': hashlib.sha256(binary).hexdigest()}
            stream = io.BytesIO()
            with zipfile.ZipFile(stream, 'w') as archive:
                archive.writestr(name, binary)
                archive.writestr('arch-receipt.json', json.dumps(receipt))
            payload = stream.getvalue()
            record = {'id': 55, 'digest': 'sha256:' + hashlib.sha256(payload).hexdigest()}

            def client(path, raw=False):
                self.assertEqual(path, '/actions/artifacts/55/zip')
                self.assertTrue(raw)
                return payload

            release.download_release_arch(client, record, 77, self.commit, self.version, directory)
            self.assertEqual((directory/name).read_bytes(), binary)
            self.assertEqual((directory/(name+'.sha256')).read_text(), receipt['sha256']+'\n')
            with self.assertRaisesRegex(ValueError, 'archive checksum mismatch'):
                release.download_release_arch(client, record | {'digest': 'sha256:' + '0'*64},
                                              77, self.commit, self.version, directory)
            deb.write_bytes(b'wrong DEB')
            with self.assertRaisesRegex(ValueError, 'Arch receipt differs'):
                release.download_release_arch(client, record, 77, self.commit, self.version, directory)

    def client(self, run_changes=None, jobs=None, main=None):
        run = {'id':77, 'path':'.github/workflows/ci.yml@main', 'event':'push', 'head_branch':'main',
               'head_repository':{'full_name':'example/project'}, 'head_sha':self.commit,
               'status':'completed', 'conclusion':'success'}
        run.update(run_changes or {})
        jobs = jobs if jobs is not None else [{'name':name,'status':'completed','conclusion':'success'} for name in release.CI_JOBS]
        def request(path, *args, **kwargs):
            if path.startswith('/actions/workflows/ci.yml/runs?'):return {'workflow_runs':[run]}
            if path == '/actions/runs/77':return run
            if path.startswith('/actions/runs/77/attempts/') and '/jobs?' in path:return {'jobs':jobs,'total_count':len(jobs)}
            if path.startswith('/branches/'):return {'commit':{'sha':main or self.commit}}
            self.fail('Unexpected CI request: '+path)
        request.repo = 'example/project'
        return request

    def files(self, directory):
        for suffix in release.PACKAGES.values():
            path = directory/f'Clash-of-Rust-{self.version}-{suffix}'
            path.write_bytes(('installer '+suffix).encode())
            path.with_name(path.name+'.sha256').write_text(build.sha256(path)+'\n')
        return release.validate_files(list(directory.iterdir()), self.version)

    def test_release_environment_tokens_do_not_require_git_credential_helper(self):
        for key in ('GH_TOKEN','GITHUB_TOKEN'):
            with patch.dict(build.os.environ,{key:'test-only-token'},clear=True), patch.object(release.subprocess,'run') as git:
                self.assertEqual(release.credential('example/project'),'test-only-token')
                git.assert_not_called()
        with self.assertRaises(ValueError):
            release.GitHub('example/project','test-only-token')('https://example.test/upload','POST',b'installer')

    def test_release_artifact_get_recovers_from_dns_and_interrupted_download(self):
        reply = MagicMock()
        reply.read.side_effect = release.http.client.IncompleteRead(b'partial')
        transport = MagicMock()
        transport.open.side_effect = [
            urllib.error.URLError('temporary DNS failure'),
            nullcontext(reply),
            nullcontext(io.BytesIO(b'complete verified archive')),
        ]
        with patch.object(release, 'opener', return_value=transport), patch.object(release.time, 'sleep') as sleep:
            data = release.GitHub('example/project','test-only-token')('/actions/artifacts/1/zip',raw=True)
        self.assertEqual(data,b'complete verified archive')
        self.assertEqual(transport.open.call_count,3)
        self.assertEqual([call.args[0] for call in sleep.call_args_list],[1,2])

    def test_release_metadata_does_not_reuse_a_stale_jobs_snapshot(self):
        current = {'jobs':[{'status':'in_progress','conclusion':None}]}
        cached = {}
        queries = []
        def response(request, **kwargs):
            queries.append(urllib.parse.parse_qs(urllib.parse.urlparse(request.full_url).query))
            body = cached.setdefault(request.full_url,json.dumps(current).encode())
            return nullcontext(io.BytesIO(body))
        transport = MagicMock()
        transport.open.side_effect = response
        with patch.object(release,'opener',return_value=transport), patch.object(release.time,'time_ns',side_effect=[1,2]):
            client = release.GitHub('example/project','test-only-token')
            path = '/actions/runs/77/jobs?filter=latest&per_page=100'
            self.assertEqual(client(path)['jobs'][0]['status'],'in_progress')
            current['jobs'][0].update(status='completed',conclusion='success')
            self.assertEqual(client(path)['jobs'][0]['conclusion'],'success')
        self.assertEqual(len(cached),2)
        for query in queries:
            self.assertEqual(query['filter'],['latest'])
            self.assertEqual(query['per_page'],['100'])

    def test_release_reads_attempt_jobs_and_keeps_the_newest_result_after_partial_reruns(self):
        previous = [{'name':name,'status':'completed','conclusion':'success'} for name in release.CI_JOBS]
        attempts = {1:previous, 2:[{'name':'macos-arm64','status':'completed','conclusion':'failure'}]}
        def client(path):
            match = re.fullmatch(r'/actions/runs/77/attempts/([12])/jobs\?per_page=100&page=1',path)
            self.assertIsNotNone(match, 'Must not depend on the incomplete generic jobs index')
            jobs = attempts[int(match.group(1))]
            return {'jobs':jobs,'total_count':len(jobs)}
        jobs = {j['name']:j for j in release.workflow_jobs(client,{'id':77,'run_attempt':2})}
        self.assertEqual(set(jobs),release.CI_JOBS)
        self.assertEqual(jobs['macos-arm64']['conclusion'],'failure')
        self.assertEqual(jobs['linux-x64']['conclusion'],'success')
        attempts[2][0]['conclusion']='success'
        self.assertTrue(all(j['conclusion']=='success' for j in release.workflow_jobs(client,{'id':77,'run_attempt':2})))

    def test_release_attempt_job_pages_must_be_complete_and_unique(self):
        records = [{'name':f'job-{index}'} for index in range(101)]
        def client(path):
            page = int(urllib.parse.parse_qs(urllib.parse.urlparse(path).query)['page'][0])
            return {'jobs':records[(page-1)*100:page*100],'total_count':len(records)}
        self.assertEqual(len(release.workflow_jobs(client,{'id':77})),101)
        records[-1]['name']=records[0]['name']
        with self.assertRaisesRegex(ValueError,'Duplicate'):
            release.workflow_jobs(client,{'id':77})
        with self.assertRaisesRegex(ValueError,'incomplete'):
            release.workflow_jobs(lambda _: {'jobs':[],'total_count':1},{'id':77})

    def test_release_partial_rerun_uses_current_producers_without_deleting_old_artifacts(self):
        run = {'id': 77, 'run_attempt': 2, 'path': '.github/workflows/ci.yml',
               'head_sha': self.commit}
        jobs = [
            {'name': name.removeprefix('package-'),
             'started_at': '2026-11-13T16:00:00Z' if name == 'package-macos-x64'
             else '2026-11-13T15:00:00Z',
             'completed_at': '2026-11-13T16:30:00Z'}
            for name in release.PACKAGES
        ]
        records = [
            {'id': index, 'name': prefix + name.removeprefix('package-'),
             'created_at': '2026-11-13T16:20:00Z', 'expired': False,
             'workflow_run': {'id': 77, 'head_sha': self.commit},
             'digest': 'sha256:' + 'b'*64}
            for index, (prefix, name) in enumerate(
                ((prefix, name) for prefix in ('build-', 'package-')
                 for name in release.PACKAGES), 1)
        ]
        old = next(record for record in records if record['name'] == 'build-macos-x64')
        records.append(old | {'id': 99, 'created_at': '2026-11-13T15:20:00Z',
                              'expired': True})
        def client(path):
            if path == '/actions/runs/77':
                return run
            if path == '/actions/runs/77/artifacts?per_page=100':
                return {'artifacts': records}
            self.fail('Unexpected artifact selection request: ' + path)
        with patch.object(workflow_artifacts, 'release_module', return_value=release), \
                patch.object(release, 'workflow_jobs', return_value=jobs):
            builds = release.build_artifacts(client, 77)
            self.assertEqual(builds['build-macos-x64']['id'], old['id'])
            self.assertEqual(len(builds), 9)
            self.assertEqual(len(release.candidate_artifacts(client, 77)), 9)
            self.assertEqual(len(records), 19)
            for invalid in ('duplicate', 'missing', 'expired'):
                saved = list(records)
                if invalid == 'duplicate':
                    records.append(old | {'id': 100})
                elif invalid == 'missing':
                    records.remove(old)
                else:
                    records[records.index(old)] = old | {'expired': True}
                with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                    release.build_artifacts(client, 77)
                records[:] = saved

    def test_release_partial_rerun_stops_before_obsolete_skipped_matrix_placeholders(self):
        records = {
            2:[{'name':name,'status':'completed','conclusion':'success'} for name in release.CI_JOBS],
            3:[{'name':'macos-arm64','status':'completed','conclusion':'success'}],
        }
        queried = []
        def client(path):
            number = int(path.split('/attempts/',1)[1].split('/',1)[0])
            queried.append(number)
            self.assertIn(number,records, 'Older failed-input attempts must not reintroduce matrix placeholders')
            jobs = records[number]
            return {'jobs':jobs,'total_count':len(jobs)}
        jobs = release.workflow_jobs(client,{'id':77,'run_attempt':3},release.CI_JOBS)
        self.assertEqual({job['name'] for job in jobs},release.CI_JOBS)
        self.assertEqual(queried,[3,2])

    def test_release_refresh_preserves_artifact_and_mutation_urls(self):
        for path,method,data,raw in [
            ('/actions/artifacts/1/zip?archive=verified','GET',None,True),
            ('https://uploads.github.com/repos/example/project/releases/1/assets?name=package','POST',b'package',False),
            ('/releases/1','PATCH',{'draft':False},False),
        ]:
            with self.subTest(path=path):
                transport = MagicMock()
                transport.open.return_value = nullcontext(io.BytesIO(b'archive' if raw else b'{}'))
                with patch.object(release,'opener',return_value=transport):
                    release.GitHub('example/project','test-only-token')(path,method,data,raw=raw)
                request = transport.open.call_args.args[0]
                expected = 'https://api.github.com/repos/example/project'+path if path.startswith('/') else path
                self.assertEqual(request.full_url,expected)
                self.assertEqual(request.get_method(),method)

    def test_update_metadata_reads_exact_public_client_endpoints_without_credentials(self):
        client_source = (release.ROOT/'crates/client-core/src/update/metadata.rs').read_text()
        self.assertIn('pub const RESPONSE_LIMIT: usize = 2 * 1024 * 1024;', client_source)
        self.assertEqual(release.UPDATE_METADATA_LIMIT, 2 * 1024 * 1024)
        transport = MagicMock()
        for path in (release.UPDATE_LATEST, release.UPDATE_FIRST_PAGE):
            endpoint = 'https://api.github.com/repos/Fu021/Clash-of-Rust' + path
            self.assertIn(f'"{endpoint}"', client_source)
            oversized = io.BytesIO(b'x' * (release.UPDATE_METADATA_LIMIT + 2))
            oversized.status = 200
            oversized.headers = {}
            transport.open.return_value = oversized
            with patch.object(release, 'opener', return_value=transport):
                client = release.GitHub('Fu021/Clash-of-Rust', 'test-only-token')
                body = client(path, public=True)
            request = transport.open.call_args.args[0]
            self.assertEqual(request.full_url, endpoint)
            self.assertEqual(request.get_header('Cache-control'), 'no-cache')
            self.assertFalse(request.has_header('Authorization'))
            self.assertEqual(len(body), release.UPDATE_METADATA_LIMIT + 1)

    def test_update_metadata_rejects_partial_http_bodies(self):
        transport = MagicMock()
        for status, headers in ((206, {}), (200, {'Content-Range': 'bytes 0-1/4'}),
                                (200, {'Content-Length': '4'}), (200, {'Content-Length': 'invalid'})):
            with self.subTest(status=status, headers=headers):
                response = io.BytesIO(b'{}')
                response.status = status
                response.headers = headers
                transport.open.return_value = response
                with patch.object(release, 'opener', return_value=transport):
                    client = release.GitHub('example/project', 'test-only-token')
                    with self.assertRaisesRegex(ValueError, 'Incomplete update metadata'):
                        client(release.UPDATE_LATEST, public=True)

    def test_release_get_retries_only_temporary_http_errors(self):
        for status in (403,404,429,503):
            with self.subTest(status=status):
                error = urllib.error.HTTPError('https://api.github.com/test',status,'HTTP failure',{},None)
                transport = MagicMock()
                transport.open.side_effect = [error,nullcontext(io.BytesIO(b'{"ok":true}'))]
                with patch.object(release, 'opener', return_value=transport), patch.object(release.time, 'sleep') as sleep:
                    client = release.GitHub('example/project','test-only-token')
                    if status in (403,404):
                        with self.assertRaises(urllib.error.HTTPError): client('/test')
                        self.assertEqual(transport.open.call_count,1)
                        sleep.assert_not_called()
                    else:
                        self.assertEqual(client('/test'),{'ok':True})
                        self.assertEqual(transport.open.call_count,2)
                        sleep.assert_called_once_with(1)

    def test_release_network_retries_are_bounded_and_never_replay_mutations(self):
        for method, attempts in [('GET',3),('POST',1),('PATCH',1),('DELETE',1)]:
            with self.subTest(method=method):
                transport = MagicMock()
                transport.open.side_effect = urllib.error.URLError('offline')
                with patch.object(release, 'opener', return_value=transport), patch.object(release.time, 'sleep'):
                    with self.assertRaises(urllib.error.URLError):
                        release.GitHub('example/project','test-only-token')('/test',method=method)
                self.assertEqual(transport.open.call_count,attempts)

    def test_release_check_mode_never_calls_publisher(self):
        with patch.object(release.sys, 'argv', ['publish-release.py', '--check', '--run-id', '77',
                                               '--package-run-id', '88', '--linux-scope', 'linuxmint']), \
             patch.object(release,'repository',return_value='example/project'), \
             patch.object(release,'credential',return_value='test-only-token'), \
             patch.object(release,'GitHub'), patch.object(release,'git',return_value=self.commit), \
             patch.object(release,'verified_run',return_value={'id':77,'head_branch':'main','html_url':'https://example.test/ci'}), \
             patch.object(compatibility, 'verified_suite') as verify_compatibility, \
             patch.object(release,'release_metadata',return_value=(self.version,self.tag,self.notes)), \
             patch.object(release,'verified_package_run'), patch.object(release,'download_package_files',return_value={}), patch.object(release,'publish') as publishing:
            release.main()
            publishing.assert_not_called()
            self.assertEqual([call.args[2] for call in verify_compatibility.call_args_list],
                             ['android', 'ubuntu', 'linuxmint'])

    def test_release_requires_current_main_push_ci_and_every_job(self):
        self.assertEqual(release.verified_run(self.client(),self.commit)['id'],77)
        for changes in ({'event':'pull_request'}, {'event':'workflow_dispatch'}, {'path':'.github/workflows/release.yml'}, {'head_branch':'other'},
                        {'head_sha':'b'*40}, {'head_repository':{'full_name':'other/project'}},
                        {'status':'in_progress'}, {'conclusion':'failure'}):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                release.verified_run(self.client(changes),self.commit,77)
        jobs = [{'name':name,'status':'completed','conclusion':'success'} for name in release.CI_JOBS]
        with self.assertRaises(ValueError):release.verified_run(self.client(jobs=jobs[:-1]),self.commit,77)
        jobs[0]['conclusion']='skipped'
        with self.assertRaises(ValueError):release.verified_run(self.client(jobs=jobs),self.commit,77)
        with self.assertRaises(ValueError):release.verified_run(self.client(main='b'*40),self.commit,77)

    def test_release_allows_skipped_optional_matrix_without_omitting_required_jobs(self):
        required = [{'name':name,'status':'completed','conclusion':'success'} for name in release.CI_JOBS]
        optional = {'name':'Android 16 IME','status':'completed','conclusion':'skipped'}
        changes = {'event':'pull_request','head_branch':'codex/fix-android'}
        for mode in ({'check_only':True}, {'prerelease':True}):
            with self.subTest(mode=mode):
                self.assertEqual(release.verified_run(self.client(changes,jobs=required+[optional]),
                                                     self.commit,77,**mode)['id'],77)
                with self.assertRaisesRegex(ValueError,'does not cover'):
                    release.verified_run(self.client(changes,jobs=required[:-1]+[optional]),
                                         self.commit,77,**mode)
                skipped = [dict(job) for job in required]
                skipped[0]['conclusion'] = 'skipped'
                with self.assertRaisesRegex(ValueError,'did not pass'):
                    release.verified_run(self.client(changes,jobs=skipped+[optional]),
                                         self.commit,77,**mode)
        for conclusion in ['failure','cancelled','success']:
            with self.subTest(conclusion=conclusion), self.assertRaises(ValueError):
                release.verified_run(self.client(jobs=required+[optional|{'conclusion':conclusion}]),
                                     self.commit,77)

    def test_preview_packaging_accepts_current_same_repository_pr_ci_only_in_check_mode(self):
        changes = {'event':'pull_request', 'head_branch':'codex/dev-0.5.2'}
        with self.assertRaises(ValueError):
            release.verified_run(self.client(changes),self.commit,77)
        self.assertEqual(release.verified_run(self.client(changes),self.commit,77,check_only=True)['id'],77)
        for invalid in ({'head_repository':{'full_name':'fork/project'}}, {'head_sha':'b'*40},
                        {'status':'in_progress'}, {'conclusion':'failure'}, {'event':'workflow_dispatch'}):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                release.verified_run(self.client(changes | invalid),self.commit,77,check_only=True)
        with self.assertRaises(ValueError):
            release.verified_run(self.client(changes, main='b'*40),self.commit,77,check_only=True)
        with self.assertRaises(ValueError):
            release.verified_run(self.client(changes,jobs=[]),self.commit,77,check_only=True)

    def test_check_mode_accepts_current_manual_main_ci_with_all_required_jobs(self):
        changes = {'event':'workflow_dispatch'}
        self.assertEqual(release.verified_run(self.client(changes), self.commit, 77, check_only=True)['id'], 77)
        for invalid in ({'head_branch':'other'}, {'head_repository':{'full_name':'fork/project'}},
                        {'head_sha':'b'*40}, {'status':'in_progress'}, {'conclusion':'failure'},
                        {'path':'.github/workflows/release.yml'}):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                release.verified_run(self.client(changes | invalid), self.commit, 77, check_only=True)
        with self.assertRaises(ValueError):
            release.verified_run(self.client(changes, main='b'*40), self.commit, 77, check_only=True)
        jobs = [{'name':name,'status':'completed','conclusion':'success'} for name in release.CI_JOBS]
        for invalid_jobs in ([], jobs[:-1], [jobs[0] | {'conclusion':'skipped'}] + jobs[1:]):
            with self.subTest(jobs=invalid_jobs), self.assertRaises(ValueError):
                release.verified_run(self.client(changes, jobs=invalid_jobs), self.commit, 77, check_only=True)
        for mode in ({}, {'prerelease':True}):
            with self.subTest(mode=mode), self.assertRaises(ValueError):
                release.verified_run(self.client(changes), self.commit, 77, **mode)

    def test_release_version_and_notes_are_read_from_tested_commit(self):
        with patch.object(release,'git',return_value='[package]\nversion="0.4.11"'), patch.object(release.subprocess,'check_output',return_value=self.notes):
            self.assertEqual(release.release_metadata(self.commit),(self.version,self.tag,self.notes))
            with self.assertRaises(ValueError):release.release_metadata(self.commit,'v0.4.12')
            with tempfile.TemporaryDirectory() as folder:
                path=Path(folder)/'notes.md';path.write_text('Uncommitted notes')
                with self.assertRaises(ValueError):release.release_metadata(self.commit,notes_path=path)

    def test_download_badges_target_each_asset_for_stable_and_prerelease(self):
        for version, expanded in [('0.6.6', False), ('0.6.7-fix.1.example', True)]:
            with self.subTest(version=version):
                tag = 'v' + version
                rpm_arches = ('x64', 'arm64') if expanded else ()
                notes = release.release_notes_with_downloads(
                    self.notes, 'example/project', version, tag, commit=self.commit,
                    rpm_arches=rpm_arches, include_arch=expanded)
                expected_badges = {
                    f'Clash-of-Rust-{version}-{suffix}': key.removeprefix('package-')
                    for key, suffix in release.PACKAGES.items()
                }
                if expanded:
                    expected_badges.update({
                        f'Clash-of-Rust-{version}-linux-x86_64.rpm': 'linux-rpm-x64',
                        f'Clash-of-Rust-{version}-linux-aarch64.rpm': 'linux-rpm-arm64',
                        f'Clash-of-Rust-{version}-linux-x86_64.pkg.tar.zst': 'linux-arch-x64',
                    })
                self.assertTrue(notes.startswith(self.notes.rstrip()))
                rows = [line.split('|')[1].strip() for line in notes.splitlines()
                        if line.startswith('| ')][2:]
                self.assertEqual(rows, ['Windows', 'Linux', 'macOS', 'Android'])
                self.assertEqual(notes.count('（多数手机和平板）'), 1)
                self.assertRegex(notes, r'\[!\[Android ARM64 downloads\]\([^)]+\)\]'
                                        r'\([^)]+\) （多数手机和平板）<br>')
                self.assertEqual(notes.count('https://raw.githubusercontent.com/'), len(expected_badges))
                self.assertEqual(notes.count('https://img.shields.io/github/downloads/'), len(expected_badges))
                self.assertEqual(notes.count('displayAssetName=false'), len(expected_badges))
                buttons = re.findall(r'\[!\[([^]]+)\]\(([^)]+)\)\]\(([^)]+)\)', notes)
                self.assertEqual(len(buttons), 2 * len(expected_badges))
                downloads = []
                for label, image_url, download_url in buttons:
                    image = urllib.parse.urlparse(image_url)
                    download = urllib.parse.urlparse(download_url)
                    self.assertEqual(download.netloc, 'github.com')
                    self.assertEqual(urllib.parse.unquote(download.path).split('/')[-2], tag)
                    filename = urllib.parse.unquote(download.path).split('/')[-1]
                    if label.endswith(' downloads'):
                        self.assertEqual(image.netloc, 'img.shields.io')
                        self.assertEqual(urllib.parse.parse_qs(image.query),
                                         {'label': ['downloads'], 'displayAssetName': ['false']})
                        self.assertEqual(urllib.parse.unquote(image.path).split('/')[-2], tag)
                        self.assertEqual(image.path.split('/')[-1], download.path.split('/')[-1])
                    else:
                        badge_path = f'docs/releases/badges/{expected_badges[filename]}.svg'
                        self.assertEqual(image_url,
                                         f'https://raw.githubusercontent.com/example/project/{self.commit}/{badge_path}')
                        svg = ET.parse(build.ROOT/badge_path).getroot()
                        self.assertEqual(svg.tag, '{http://www.w3.org/2000/svg}svg')
                        self.assertEqual(svg.attrib['aria-label'].replace(': ', ' ', 1), label.split(' ', 1)[1])
                    downloads.append(filename)
                self.assertEqual(set(downloads), set(expected_badges))
                for filename in expected_badges:
                    self.assertEqual(downloads.count(filename), 2)
                self.assertNotIn('/downloads-pre/', notes)
                self.assertNotIn('/latest/', notes)
                self.assertNotIn('下载次数包含重复下载', notes)
                self.assertNotIn('SHA256 校验文件位于下方 Assets', notes)
        with self.assertRaises(ValueError):
            release.release_notes_with_downloads(self.notes, 'example/project', '0.6.6', 'v0.6.5', commit=self.commit)
        with self.assertRaisesRegex(ValueError, 'Invalid release commit'):
            release.release_notes_with_downloads(self.notes, 'example/project', '0.6.6', 'v0.6.6', commit='main')

    def test_download_table_precedes_long_release_details(self):
        version = '0.6.7-fix.7.settings-storage'
        details = '## 更新\n\n' + '完整保留更新说明。\n' * 2000
        notes = '# ' + version + '\n\n' + details
        result = release.release_notes_with_downloads(notes, 'example/project', version, 'v' + version,
                                                      commit=self.commit)
        self.assertTrue(result.startswith('# ' + version + '\n\n## 下载\n'))
        self.assertTrue(result.endswith(details.rstrip() + '\n'))
        downloads = result.split('## 更新', 1)[0]
        self.assertEqual(downloads.count(' downloads]('), len(release.PACKAGES))
        buttons = re.findall(r'\[!\[[^]]+\]\([^)]+\)\]\([^)]+\)', downloads)
        self.assertEqual(len(buttons), 2 * len(release.PACKAGES))
        self.assertLess(len(downloads), 9000)

    def test_prerelease_requires_explicit_current_same_repository_ci(self):
        changes = {'event':'pull_request', 'head_branch':'codex/fix-android'}
        self.assertEqual(release.verified_run(self.client(changes), self.commit, 77, prerelease=True)['id'], 77)
        for invalid in ({'head_repository':{'full_name':'fork/project'}},
                        {'event':'push'}, {'head_sha':'b'*40}, {'conclusion':'failure'}):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                release.verified_run(self.client(changes | invalid), self.commit, 77, prerelease=True)
        with self.assertRaises(ValueError):
            release.verified_run(self.client(changes), self.commit, prerelease=True)
        with self.assertRaises(ValueError):
            release.verified_run(self.client(changes), self.commit, 77, check_only=True, prerelease=True)
        with self.assertRaises(ValueError):
            release.verified_run(self.client(changes, main='b'*40), self.commit, 77, prerelease=True)
        with patch.object(release, 'git', return_value='[package]\nversion=\"0.6.5\"'):
            with self.assertRaises(ValueError):
                release.release_metadata(self.commit, prerelease=True)
        with patch.object(release, 'git', return_value='[package]\nversion=\"0.6.5-fix.2.android-parity\"'), \
             patch.object(release.subprocess, 'check_output', return_value=self.notes):
            self.assertEqual(release.release_metadata(self.commit, prerelease=True)[1], 'v0.6.5-fix.2.android-parity')

    def test_preview_packaging_requires_no_release_notes_and_still_checks_version(self):
        with patch.object(release,'git',return_value='[package]\nversion="0.5.2-dev.1"'), \
             patch.object(release.subprocess,'check_output') as notes:
            self.assertEqual(release.release_metadata(self.commit,check_only=True),
                             ('0.5.2-dev.1','v0.5.2-dev.1',''))
            notes.assert_not_called()
            with self.assertRaises(ValueError):
                release.release_metadata(self.commit,'v0.5.1',check_only=True)
        with patch.object(release,'git',return_value='[package]\nversion="invalid"'):
            with self.assertRaises(ValueError):
                release.release_metadata(self.commit,check_only=True)

    def test_release_rejects_missing_assets_and_bad_or_misnamed_checksums(self):
        with tempfile.TemporaryDirectory() as folder:
            directory=Path(folder);files=self.files(directory)
            with self.assertRaises(ValueError):release.validate_files(list(files.values())[:-1],self.version)
            checksum=next(p for p in files.values() if p.suffix=='.sha256')
            digest=checksum.read_text().strip()
            checksum.write_text(digest+'  unrelated.exe\n')
            with self.assertRaises(ValueError):release.validate_files(list(files.values()),self.version)
            checksum.write_text('0'*64+'\n')
            with self.assertRaises(ValueError):release.validate_files(list(files.values()),self.version)

    def artifact_client(self, bad_name=False, expired=False, bad_digest=False, duplicate=False, bad_receipt=False, bad_build=False,
                        bad_signing=False, missing_candidate=False):
        artifacts=[];candidates=[];archives={};builds=[]
        for number,(package,suffix) in enumerate(release.PACKAGES.items()):
            name=f'Clash-of-Rust-{self.version}-{suffix}'
            data=('installer '+suffix).encode();stream=io.BytesIO()
            system,arch=package.removeprefix('package-').split('-')
            source={'id':100+number,'name':f'build-{system}-{arch}','digest':'sha256:'+hashlib.sha256(('build '+suffix).encode()).hexdigest(),'expired':False}
            builds.append(source)
            receipt={'schema':1,'commit':self.commit,'version':self.version,'ci_run_id':77,
                     'system':system,'arch':arch,'package':name,'tests_passed':True,
                     'sha256':hashlib.sha256(data).hexdigest(),
                     'build_artifact':{key:source[key] for key in ('id','name','digest')}}
            if system == 'android':
                receipt['distribution_signed'] = not bad_signing
            if bad_receipt:receipt['commit']='b'*40
            if bad_build:receipt['build_artifact']['id']=999
            with zipfile.ZipFile(stream,'w') as zipped:
                zipped.writestr('../outside' if bad_name and number==0 else name,data)
                zipped.writestr(name+'.sha256',hashlib.sha256(data).hexdigest()+'\n')
                zipped.writestr('package-receipt.json',json.dumps(receipt))
            blob=stream.getvalue();archives[number]=blob
            artifacts.append({'id':number,'name':package,'expired':expired,
                              'digest':'sha256:'+('0'*64 if bad_digest else hashlib.sha256(blob).hexdigest())})
            candidate = copy.deepcopy(receipt)
            if system == 'android':
                candidate['distribution_signed'] = False
            candidate_stream = io.BytesIO()
            with zipfile.ZipFile(candidate_stream, 'w') as zipped:
                zipped.writestr('../outside' if bad_name and number==0 else name, data)
                zipped.writestr(name+'.sha256', hashlib.sha256(data).hexdigest()+'\n')
                zipped.writestr('package-receipt.json', json.dumps(candidate))
            candidate_blob = candidate_stream.getvalue()
            archives[1000+number] = candidate_blob
            candidates.append({'id': 1000+number, 'name': package, 'expired': expired,
                               'digest': 'sha256:'+hashlib.sha256(candidate_blob).hexdigest()})
        artifacts = [artifact for artifact in artifacts if artifact['name'] in release.PACKAGE_JOBS]
        if duplicate:artifacts.append(artifacts[0])
        if missing_candidate:candidates.pop()
        def request(path, raw=False):
            if path == '/actions/runs/77':
                return {'id': 77, 'path': '.github/workflows/ci.yml',
                        'head_sha': self.commit, 'run_attempt': 1}
            if path.startswith('/actions/runs/77/artifacts?'):return {'artifacts':builds+candidates}
            if path.startswith('/actions/runs/88/artifacts?'):return {'artifacts':artifacts}
            return archives[int(path.split('/')[3])]
        return request

    def test_release_artifact_download_enforces_archive_hash_and_safe_complete_contents(self):
        with tempfile.TemporaryDirectory() as folder:
            directory=Path(folder)
            self.assertEqual(len(release.download_package_files(self.artifact_client(),88,77,self.commit,self.version,directory/'good')),len(release.PACKAGES)*2)
            for key in ('bad_name','expired','bad_digest','duplicate','bad_receipt','bad_build','bad_signing','missing_candidate'):
                with self.subTest(key=key), self.assertRaises(ValueError):
                    release.download_package_files(self.artifact_client(**{key:True}),88,77,self.commit,self.version,directory/key)
            self.assertFalse((directory/'outside').exists())

    def test_check_mode_reads_only_ci_candidates_and_rejects_them_for_distribution(self):
        selected = self.artifact_client()
        queries = []

        def client(path, raw=False):
            queries.append(path)
            self.assertNotIn('/actions/runs/88/', path)
            return selected(path, raw=raw)

        with tempfile.TemporaryDirectory() as directory:
            files = release.download_package_files(client, 88, 77, self.commit, self.version,
                                                    Path(directory)/'check', check_only=True)
            self.assertEqual(len(files), 18)
            self.assertTrue(queries)
            with self.assertRaisesRegex(ValueError, 'separate release'):
                release.download_package_files(client, 77, 77, self.commit, self.version,
                                               Path(directory)/'signed')

    def test_release_requires_every_package_and_compatibility_job(self):
        def client(changes=None,jobs=None):
            run={'id':88,'path':'.github/workflows/release.yml@main','event':'workflow_dispatch',
                 'head_branch':'main','head_sha':self.commit,'head_repository':{'full_name':'example/project'},
                 'status':'completed','conclusion':'success'}
            run.update(changes or {})
            records=jobs if jobs is not None else [{'name':name,'status':'completed','conclusion':'success'}
                for name in release.PACKAGE_JOBS | {'Resolve verified CI'}]
            def request(path):
                return {'jobs':records,'total_count':len(records)} if '/jobs?' in path else run
            request.repo='example/project'
            return request
        with patch.dict(build.os.environ,{},clear=True):
            self.assertEqual(release.verified_package_run(client(),88,self.commit)['id'],88)
            for change in ({'event':'push'},{'head_sha':'b'*40},{'path':'.github/workflows/ci.yml'},
                           {'status':'in_progress'},{'conclusion':'failure'},{'head_branch':'codex/dev-0.5.2'}):
                with self.subTest(change=change),self.assertRaises(ValueError):
                    release.verified_package_run(client(change),88,self.commit)
            jobs=[{'name':name,'status':'completed','conclusion':'success'}
                  for name in sorted(release.PACKAGE_JOBS | {'Resolve verified CI'})]
            with self.assertRaises(ValueError):release.verified_package_run(client(jobs=jobs[:-1]),88,self.commit)
            jobs[0]['conclusion']='skipped'
            with self.assertRaises(ValueError):release.verified_package_run(client(jobs=jobs),88,self.commit)
            self.assertEqual(release.verified_package_run(client({'head_branch':'codex/dev-0.5.2'}),
                                                         88,self.commit,check_only=True)['id'],88)
            self.assertEqual(release.verified_package_run(client({'head_branch':'codex/fix-android'}),
                             88,self.commit,prerelease=True,source_branch='codex/fix-android')['id'],88)
            with self.assertRaises(ValueError):
                release.verified_package_run(client({'head_branch':'other'}),
                    88,self.commit,prerelease=True,source_branch='codex/fix-android')
            with self.assertRaises(ValueError):
                release.verified_package_run(client({'head_branch':'codex/dev-0.5.2'},jobs=jobs),
                                             88,self.commit,check_only=True)
        with patch.dict(build.os.environ,{'GITHUB_RUN_ID':'88'},clear=True):
            release.verified_package_run(client({'status':'in_progress','conclusion':None}),88,self.commit)

    def test_resolve_emits_ci_identity_without_downloading_packages(self):
        with tempfile.TemporaryDirectory() as directory:
            output=Path(directory)/'outputs'
            with patch.object(release.sys,'argv',['publish-release.py','--resolve','--run-id','77']), \
                 patch.object(release,'repository',return_value='example/project'), \
                 patch.object(release,'credential',return_value='test-only-token'), \
                 patch.object(release,'GitHub'),patch.object(release,'git',return_value=self.commit), \
                 patch.object(release,'verified_run',return_value={'id':77}), \
                 patch.object(release,'release_metadata',return_value=(self.version,self.tag,self.notes)), \
                 patch.object(release,'build_artifacts'),patch.object(release,'candidate_artifacts'), \
                 patch.object(compatibility,'verified_suite', return_value={
                     'run_id': 456, 'arch_package': {'id': 321}}) as verify_compatibility, \
                 patch.object(release,'download_package_files') as download, \
                 patch.object(release,'publish') as publishing,patch.dict(build.os.environ,{'GITHUB_OUTPUT':str(output)}):
                release.main()
                download.assert_not_called();publishing.assert_not_called()
                self.assertEqual([call.args[2] for call in verify_compatibility.call_args_list],
                                 ['android', 'ubuntu', 'debian', 'arch'])
            self.assertIn('commit='+self.commit,output.read_text())
            self.assertIn('ci_run_id=77',output.read_text())

    class PublisherClient:
        def __init__(self, owner, published=False, bad_upload=False, main_changed=False, wrong_tag=False, starter=False, branch='main'):
            self.owner=owner;self.bad_upload=bad_upload;self.main_changed=main_changed;self.writes=[]
            self.branch=branch
            self.public_metadata = {release.UPDATE_LATEST: b'{}', release.UPDATE_FIRST_PAGE: b'[]'}
            self.tag_commit='b'*40 if wrong_tag else owner.commit if published else None
            self.release=None
            if published or starter:
                self.release={'id':1,'tag_name':owner.tag,'target_commitish':owner.commit,'body':owner.notes,
                    'draft':not published,'prerelease':False,'upload_url':'https://uploads.github.com/repos/example/project/releases/1{?name}',
                    'assets':[],'html_url':'https://github.com/example/project/releases/tag/'+owner.tag}
            if starter:
                self.release['assets']=[{'id':42,'name':sorted(release.filenames(owner.version))[0],'state':'starter','size':0}]

        def __call__(self,path,method='GET',data=None,**kwargs):
            owner=self.owner
            if kwargs.get('public'):
                return self.public_metadata[path]
            if method!='GET':self.writes.append((path,method,data))
            if path.startswith('/releases?'):return [copy.deepcopy(self.release)] if self.release else []
            if path=='/git/ref/tags/'+owner.tag:
                if self.tag_commit is None:raise urllib.error.HTTPError(path,404,'Not Found',{},None)
                return {'object':{'type':'commit','sha':self.tag_commit}}
            if path=='/branches/'+urllib.parse.quote(self.branch,safe=''):return {'commit':{'sha':'b'*40 if self.main_changed else owner.commit}}
            if path=='/releases' and method=='POST':
                self.release={**data,'id':1,'assets':[],
                    'upload_url':'https://uploads.github.com/repos/example/project/releases/1{?name}',
                    'html_url':'https://github.com/example/project/releases/tag/'+owner.tag}
            elif path=='/releases/1' and method=='PATCH':
                self.release.update(data)
                if not self.release['draft']:self.tag_commit=owner.commit
            elif method=='POST' and path.startswith('https://uploads.github.com/'):
                name=urllib.parse.parse_qs(urllib.parse.urlparse(path).query)['name'][0]
                asset={'id':100+len(self.release['assets']),'name':name,'size':len(data),'state':'uploaded',
                    'digest':'sha256:'+('0'*64 if self.bad_upload else hashlib.sha256(data).hexdigest())}
                self.release['assets'].append(asset);return copy.deepcopy(asset)
            elif path=='/releases/assets/42' and method=='DELETE':
                self.release['assets']=[];return None
            elif path not in ('/releases/1','/releases/tags/'+owner.tag):
                owner.fail('Unexpected publication request: '+path)
            return copy.deepcopy(self.release)

    def test_release_publishes_only_after_all_verified_uploads_and_can_resume_empty_starter(self):
        with tempfile.TemporaryDirectory() as folder:
            files=self.files(Path(folder))
            for starter in (False,True):
                client=self.PublisherClient(self,starter=starter)
                release.publish(client,self.commit,self.tag,self.notes,files)
                self.assertFalse(client.release['draft'])
                self.assertEqual(len(client.release['assets']),len(release.PACKAGES)*2)
                if starter:self.assertTrue(any(method=='DELETE' for _,method,_ in client.writes))

    def test_development_version_is_published_as_a_preview(self):
        self.version='0.4.13-dev.1';self.tag='v'+self.version
        with tempfile.TemporaryDirectory() as folder:
            files=self.files(Path(folder));client=self.PublisherClient(self)
            release.publish(client,self.commit,self.tag,self.notes,files)
            self.assertTrue(client.release['prerelease'])
            self.assertEqual(client.release['make_latest'],'false')

    def test_release_gate_blocks_oversized_current_and_projected_update_metadata(self):
        for preview in (False, True):
            with tempfile.TemporaryDirectory() as folder:
                self.version = '0.4.12-fix.1' if preview else '0.4.12'
                self.tag = 'v' + self.version
                files = self.files(Path(folder))
                for path, size in (
                    (release.UPDATE_LATEST, release.UPDATE_METADATA_LIMIT + 1),
                    (release.UPDATE_FIRST_PAGE, release.UPDATE_METADATA_LIMIT + 1),
                    (release.UPDATE_FIRST_PAGE, release.UPDATE_METADATA_LIMIT),
                ):
                    with self.subTest(preview=preview, path=path, size=size):
                        client = self.PublisherClient(self)
                        client.public_metadata[path] = client.public_metadata[path].ljust(size, b' ')
                        with self.assertRaisesRegex(ValueError, 'maintainer review'):
                            release.publish(client, self.commit, self.tag, self.notes, files, prerelease=preview)
                        self.assertTrue(client.release['draft'])
                        self.assertFalse(any(isinstance(data, dict) and data.get('draft') is False
                                             for _, _, data in client.writes))

    def test_release_gate_rejects_invalid_json_and_preserves_candidate_metadata_size(self):
        draft = {'body': '更新\n"quoted"', 'draft': True, 'published_at': None,
                 'assets': [{'name': 'sample.apk', 'size': 123}]}
        encoded = len(json.dumps(draft)) + release.UPDATE_METADATA_RESERVE
        for preview in (False, True):
            bodies = {release.UPDATE_LATEST: b'{}', release.UPDATE_FIRST_PAGE: b'[]'}
            with patch('builtins.print') as printed:
                release.verify_update_capacity(lambda path, public: bodies[path], draft, preview)
            latest_line, page_line = [call.args[0] for call in printed.call_args_list]
            self.assertIn(f'projected {2 if preview else encoded} bytes', latest_line)
            self.assertIn(f'projected {encoded + 4} bytes', page_line)
            for path, invalid in ((release.UPDATE_LATEST, b'[]'), (release.UPDATE_FIRST_PAGE, b'{}')):
                invalid_bodies = dict(bodies, **{path: invalid})
                with self.assertRaisesRegex(ValueError, 'Invalid public update metadata'):
                    release.verify_update_capacity(lambda request, public: invalid_bodies[request], draft, preview)

    def test_release_refuses_existing_public_release_or_wrong_tag_without_writes(self):
        with tempfile.TemporaryDirectory() as folder:
            files=self.files(Path(folder))
            for kwargs in ({'published':True},{'wrong_tag':True}):
                client=self.PublisherClient(self,**kwargs)
                with self.assertRaises(ValueError):release.publish(client,self.commit,self.tag,self.notes,files)
                self.assertFalse(client.writes)

    def test_fix_branch_prerelease_does_not_change_latest_and_checks_source_after_upload(self):
        self.version='0.6.5-fix.2.android-parity';self.tag='v'+self.version
        with tempfile.TemporaryDirectory() as folder:
            files=self.files(Path(folder))
            branch='codex/fix-android'
            refused=self.PublisherClient(self,branch=branch)
            with self.assertRaises(ValueError):
                release.publish(refused,self.commit,self.tag,self.notes,files,source_branch=branch)
            self.assertFalse(refused.writes)
            for changed in (False, True):
                client=self.PublisherClient(self,branch=branch,main_changed=changed)
                if changed:
                    with self.assertRaises(ValueError):
                        release.publish(client,self.commit,self.tag,self.notes,files,source_branch=branch,prerelease=True)
                    self.assertTrue(client.release['draft'])
                else:
                    release.publish(client,self.commit,self.tag,self.notes,files,source_branch=branch,prerelease=True)
                    self.assertFalse(client.release['draft'])
                    self.assertTrue(client.release['prerelease'])
                    self.assertEqual(client.release['make_latest'],'false')

    def test_release_leaves_draft_unpublished_after_bad_upload_or_main_change(self):
        with tempfile.TemporaryDirectory() as folder:
            files=self.files(Path(folder))
            for kwargs in ({'bad_upload':True},{'main_changed':True}):
                client=self.PublisherClient(self,**kwargs)
                with self.assertRaises(ValueError):release.publish(client,self.commit,self.tag,self.notes,files)
                self.assertTrue(client.release['draft'])
                self.assertFalse(any(isinstance(data,dict) and data.get('draft') is False for _,_,data in client.writes))


class CacheRetentionTests(unittest.TestCase):
    def test_desktop_ci_compiler_and_image_caches_are_retired(self):
        self.assertEqual(storage.BUDGET, 10 * 1024**3)
        for key in (
            'native-main-v4-windows-x64--v1-fingerprint',
            'native-main-v4-windows-arm64--v1-fingerprint',
            'native-main-v4-macos-x64--v1-fingerprint',
            'native-main-v4-macos-arm64--v1-fingerprint',
            'native-main-v4-linux-x64--v1-fingerprint',
            'native-main-v4-linux-arm64--v1-fingerprint',
            'native-release-ubuntu20-v1-ubuntu-22.04-check-Linux-x64',
            'linux-build-linux-image-ubuntu20-v1-x64-'+'a'*64,
            'linux-build-linux-image-ubuntu20-v1-arm64-'+'b'*64,
        ):
            with self.subTest(key=key):
                self.assertTrue(storage.retired(key))

    def test_main_rust_platforms_survive_budget_pressure(self):
        def entry(number, key):
            return {'id': number, 'key': key, 'ref': 'refs/heads/main', 'size_in_bytes': 100,
                    'last_accessed_at': str(number), 'created_at': str(number)}
        android = entry(1, 'android-main-v4-arm64-android-Linux-x64-aabbccdd-11223344')
        desktop = entry(2, 'native-main-v4-macos-x64-check-aabbccdd-11223344')
        linux = entry(3, 'native-release-ubuntu20-v1-ubuntu-24.04-check-aabbccdd-11223344')
        memory = entry(4, 'memory-ubuntu22-v2-release-aabbccdd-11223344')
        tool = entry(5, 'runtime-v1-java-linux-x64')
        removed = storage.eviction_plan([android, desktop, linux, memory, tool], 200)
        self.assertEqual(removed, [tool, linux, desktop])

    def test_main_targets_survive_even_when_budget_is_too_small(self):
        keys = [
            'android-v2-arm64',
            'android-v2-armv7',
            'android-v2-x64',
            'android-go-build-v1-arm64-'+'a'*64,
            'android-maven-v1-ubuntu-24.04-x64-'+'a'*64,
            'memory-ubuntu22-v2-release',
        ]
        entries = [{'id':index,'key':key+'-13131313-11223344','ref':'refs/heads/main',
                    'size_in_bytes':100,'last_accessed_at':f'{index:02d}','created_at':f'{index:02d}'}
                   for index,key in enumerate(keys)]
        self.assertEqual(storage.eviction_plan(entries, 100), [])


class AptCacheTests(unittest.TestCase):
    def test_records_require_strong_hashes_and_safe_names(self):
        checksum = 'a'*64
        valid = f"'https://example.invalid/pkg.deb' pkg_1_amd64.deb 3 SHA256:{checksum}\n"
        self.assertEqual(linux_apt.archive_records(valid), {
            'pkg_1_amd64.deb': {'size': 3, 'sha256': checksum, 'url': 'https://example.invalid/pkg.deb'}})
        self.assertEqual(linux_apt.archive_records(valid.replace('SHA256:', 'MD5Sum:')), {})
        self.assertEqual(linux_apt.archive_records(valid.replace('https:', 'file:')), {})
        for name in ('../pkg.deb', '/pkg.deb', 'pkg.txt', 'pkg;cmd.deb'):
            with self.subTest(name=name), self.assertRaises(ValueError):
                linux_apt.archive_records(valid.replace('pkg_1_amd64.deb', name))
        with self.assertRaises(ValueError):
            linux_apt.archive_records(valid + valid.replace(checksum, 'b'*64))

    def test_local_application_records_without_hash_do_not_disable_dependency_cache(self):
        remote = "'https://example.invalid/pkg.deb' pkg_1_amd64.deb 3 SHA256:" + 'a'*64 + '\n'
        for uri in ('file:/tmp/application.deb', '/tmp/application.deb'):
            with self.subTest(uri=uri):
                local = f"'{uri}' application.deb 100\n"
                self.assertEqual(linux_apt.archive_records(local + remote), {
                    'pkg_1_amd64.deb': {'size': 3, 'sha256': 'a'*64, 'url': 'https://example.invalid/pkg.deb'}})
        with self.assertRaises(ValueError):
            linux_apt.archive_records("'https://example.invalid/pkg.deb' pkg_1_amd64.deb 3\n")

    def test_install_reuses_verified_bytes_and_replaces_same_size_corruption(self):
        content = b'verified package'
        name = 'pkg_1_amd64.deb'
        query = f"'https://example.invalid/pkg.deb' {name} {len(content)} SHA256:{hashlib.sha256(content).hexdigest()}\n"
        for initial in (None, content, b'x'*len(content)):
            with self.subTest(initial=initial), tempfile.TemporaryDirectory() as temporary:
                cache = Path(temporary)/'cache'
                cache.mkdir()
                if initial is not None:
                    (cache/name).write_bytes(initial)
                directories = []

                def execute(command, timeout, **kwargs):
                    if command[0] == 'rm':
                        shutil.rmtree(command[-1])
                        return
                    directory = Path(next(item.split('=', 1)[1] for item in command
                                          if item.startswith('Dir::Cache::archives=')))
                    directories.append(directory)
                    if '--print-uris' in command:
                        self.assertFalse((directory/name).exists())
                        return subprocess.CompletedProcess(command, 0, stdout=query)
                    self.assertEqual((directory/name).exists(), initial == content)
                    (directory/name).write_bytes(content)
                    return subprocess.CompletedProcess(command, 0)

                with patch.dict(os.environ, {'GITHUB_ACTIONS': 'true',
                                            'COR_LINUX_APT_CACHE': str(cache)}), \
                     patch.object(linux_apt, 'privileged', side_effect=execute):
                    linux_apt.install(['pkg'])
                self.assertEqual((cache/name).read_bytes(), content)
                self.assertTrue(directories)
                self.assertTrue(all(not item.exists() for item in directories))

    def test_symlinks_are_never_trusted(self):
        if not hasattr(os, 'symlink'):
            self.skipTest('No symlink support')
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root/'real').write_bytes(b'valid')
            try:
                (root/'alias').symlink_to(root/'real')
            except OSError:
                self.skipTest('Symlinks unavailable')
            record = {'size': 5, 'sha256': hashlib.sha256(b'valid').hexdigest()}
            self.assertTrue(linux_apt.matches(root/'real', record))
            self.assertFalse(linux_apt.matches(root/'alias', record))

    def test_metadata_and_cleanup_failure_do_not_hide_install_failure(self):
        with tempfile.TemporaryDirectory() as temporary:
            archives = Path(temporary)/'archives'
            archives.mkdir()
            with patch.dict(os.environ, {'GITHUB_ACTIONS': 'true',
                                        'COR_LINUX_APT_CACHE': temporary}), \
                 patch.object(linux_apt.tempfile, 'mkdtemp', return_value=str(archives)), \
                 patch.object(linux_apt, 'privileged', side_effect=[
                     subprocess.CalledProcessError(100, 'metadata'),
                     subprocess.CalledProcessError(101, 'install'),
                     subprocess.CalledProcessError(102, 'cleanup')]):
                with self.assertRaises(subprocess.CalledProcessError) as failure:
                    linux_apt.install(['pkg'])
                self.assertEqual(failure.exception.returncode, 101)


class CosmicDesktopCompatibilityTests(unittest.TestCase):
    def test_compatibility_authorization_retries_ocr_timeout_without_clicking(self):
        import linux_cosmic_authorization

        with tempfile.TemporaryDirectory() as temporary:
            screenshot = Path(temporary)/'dialog.png'
            screenshot.write_bytes(b'\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR'
                                   b'\x00\x00\x05\x00\x00\x00\x03\x20')
            header = 'left\ttop\twidth\theight\tconf\ttext\n'
            recognized = header + ''.join(
                f'20\t10\t10\t10\t90\t{word}\n'
                for word in ('Authentication', 'TUN', 'Clash', 'Rust', 'Cancel'))
            monitor = MagicMock()
            with patch.object(linux_cosmic_authorization, 'capture_screen', return_value='qmp') as capture, \
                    patch.object(linux_cosmic_authorization.subprocess, 'check_output', side_effect=[
                        subprocess.TimeoutExpired('tesseract', 10), recognized.encode(),
                    ]) as ocr, patch.object(linux_cosmic_authorization.time, 'sleep'), \
                    patch.object(linux_cosmic_authorization, 'click') as click:
                linux_cosmic_authorization.answer_dialog(monitor, screenshot, {})
            self.assertEqual(capture.call_count, 2)
            self.assertEqual(ocr.call_args.kwargs['env']['OMP_THREAD_LIMIT'], '1')
            click.assert_called_once_with(monitor, (640, 615))

    def test_cosmic_accept_ocr_fallback_maps_enlarged_pixels_back_to_the_display(self):
        import linux_cosmic_authorization

        with tempfile.TemporaryDirectory() as temporary:
            screenshot = Path(temporary)/'dialog.png'
            screenshot.write_bytes(b'\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR'
                                   b'\x00\x00\x05\x00\x00\x00\x03\x20')
            words = ('Authentication', 'TUN', 'Clash', 'Rust')
            header = 'left\ttop\twidth\theight\tconf\ttext\n'
            incomplete = (header+''.join(f'20\t10\t10\t10\t90\t{word}\n' for word in words)).encode()
            enlarged = (header+''.join(f'80\t40\t20\t20\t90\t{word}\n'
                                       for word in (*words, 'Password'))).encode()
            transform = (b'enlarged image', (0, 0, 1280, 800))
            monitor = MagicMock()
            with patch.object(linux_cosmic_authorization, 'capture_screen', return_value='x11'), \
                    patch.object(linux_cosmic_authorization, 'enlarged_grayscale',
                                 side_effect=[transform, transform, transform, transform,
                                              subprocess.TimeoutExpired('python3', 10)]) as scale, \
                    patch.object(linux_cosmic_authorization.subprocess, 'check_output',
                                 side_effect=[incomplete, incomplete, enlarged, incomplete, incomplete,
                                              incomplete, incomplete]) as ocr:
                self.assertEqual(linux_cosmic_authorization.capture_control(
                    monitor, screenshot, 'Password', {}), ((45, 25), 'x11'))
                self.assertIsNone(linux_cosmic_authorization.capture_control(monitor, screenshot, 'Password', {}))
                self.assertEqual(ocr.call_args.args[0][:5], ['tesseract', '-', 'stdout', '--psm', '6'])
                self.assertEqual(ocr.call_args.kwargs['input'], b'enlarged image')
                self.assertIsNone(linux_cosmic_authorization.capture_control(monitor, screenshot, 'Password', {}))
            self.assertEqual(scale.call_args_list, [call(screenshot, trim=True), call(screenshot, trim=False)]*2
                             + [call(screenshot, trim=True)])
            self.assertEqual(ocr.call_count, 7)

    def test_cosmic_cancel_ocr_fallback_restores_the_trimmed_origin(self):
        import linux_cosmic_authorization

        with tempfile.TemporaryDirectory() as temporary:
            screenshot = Path(temporary)/'dialog.png'
            screenshot.write_bytes(b'\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR'
                                   b'\x00\x00\x05\x00\x00\x00\x03\x20')
            with patch.object(linux_cosmic_authorization, 'capture_screen', return_value='x11'), \
                    patch.object(linux_cosmic_authorization, 'enlarged_grayscale',
                                 return_value=(b'cropped image', (100, 200, 800, 500))) as scale, \
                    patch.object(linux_cosmic_authorization, 'recognize_control',
                                 side_effect=[(None, True), ((80, 40), True)]) as recognize:
                self.assertEqual(linux_cosmic_authorization.capture_control(
                    MagicMock(), screenshot, 'Cancel', {}), ((140, 220), 'x11'))
            scale.assert_called_once_with(screenshot, trim=True)
            recognize.assert_called_with('-', 'Cancel', 1600, 1000, page_mode=11, image=b'cropped image')

    def test_cosmic_cancel_crops_the_confirmed_dialog_button_row(self):
        import linux_cosmic_authorization

        screenshot = Path('/fixture/dialog.png')

        def word(label, left, top, width, height):
            return {'text': label, 'left': left, 'top': top, 'width': width, 'height': height, 'conf': 90}

        dialog = [word(label, 1100, 715, 40, 16) for label in ('Authentication', 'TUN', 'Clash', 'Rust')]
        dialog.extend([word('Required', 1288, 674, 105, 24), word('required', 1213, 714, 55, 14),
                       word('Password', 1117, 773, 92, 20)])
        cancel = word('Cancel', 174, 32, 84, 36)
        authenticate = word('Authenticate', 340, 36, 165, 22)
        separated = word('Authenticate', 340, 70, 165, 12)
        crop = (1272, 848, 1544, 892)
        scaled = b'button row', (1272, 848, 272, 44)
        with patch.object(linux_cosmic_authorization, 'recognize_words', side_effect=[
                dialog, [cancel, authenticate], dialog, [cancel, separated],
                dialog[:-1]]) as recognize, \
                patch.object(linux_cosmic_authorization, 'enlarged_grayscale', return_value=scaled) as scale:
            self.assertEqual(linux_cosmic_authorization.recognize_cancel_row(
                screenshot, 1920, 1200), (1380, 873))
            self.assertIsNone(linux_cosmic_authorization.recognize_cancel_row(screenshot, 1920, 1200))
            self.assertIsNone(linux_cosmic_authorization.recognize_cancel_row(screenshot, 1920, 1200))
        self.assertEqual(scale.call_args_list, [call(screenshot, bounds=crop)]*2)
        self.assertEqual(recognize.call_args_list, [
            call(screenshot, page_mode=11), call('-', page_mode=7, image=b'button row'),
            call(screenshot, page_mode=11), call('-', page_mode=7, image=b'button row'),
            call(screenshot, page_mode=11),
        ])

    def test_cosmic_authorization_accepts_through_the_visible_password_field(self):
        import linux_cosmic_authorization

        monitor = MagicMock()
        screenshot = Path('/fixture/dialog.png')
        password = 'a'*48
        with patch.object(linux_cosmic_authorization, 'capture_control',
                          return_value=((120, 150), 'qmp')) as capture, \
                patch.object(linux_cosmic_authorization.time, 'sleep'):
            linux_cosmic_authorization.answer_dialog(monitor, screenshot, {}, password)
        capture.assert_called_once_with(monitor, screenshot, 'Password', {})
        commands = [command.args for command in monitor.execute.call_args_list]
        self.assertEqual([command[0] for command in commands[:3]], ['input-send-event']*3)
        self.assertEqual(len(commands), 52)
        self.assertTrue(all(command[1]['keys'][0]['data'] == 'a' for command in commands[3:-1]))
        self.assertEqual(commands[-1], ('send-key', {
            'keys': [{'type': 'qcode', 'data': 'ret'}], 'hold-time': 30,
        }))

    def test_compatibility_authorization_reads_quoted_guest_paths(self):
        import linux_cosmic_authorization
        import linux_desktop_login

        display = SimpleNamespace(environment={})
        unregistered = ('Unregistered Authentication Agent for unix-session:1 '
                        '(system bus name :1.47, object path /com/system76/CosmicOsd)')
        registered = ('Registered Authentication Agent for unix-session:1 '
                      '(system bus name :1.51 [/usr/bin/cosmic-osd], '
                      'object path /com/system76/CosmicOsd, locale en_US)')
        guest = SimpleNamespace(monitor_path=Path('/fixture/qmp.sock'), display=display,
                                remote=MagicMock(), output=MagicMock(side_effect=[
                                    '', 'login 1', unregistered, '', 'login 1', registered,
                                    '', 'cancel', '', 'accept', 'a'*48,
                                ]))
        report = Path('/fixture/reports')
        with patch.object(linux_cosmic_authorization, 'Monitor') as monitor, \
                patch.object(linux_cosmic_authorization, 'answer_dialog') as answer, \
                patch.object(linux_cosmic_authorization.time, 'sleep'), \
                patch.object(linux_desktop_login, 'HOME', Path('/home/test fixture')):
            linux_cosmic_authorization.verify_dialogs(guest, report)
        self.assertIn("'/home/test fixture/cosmic-authorization.json'", guest.output.call_args_list[0].args[0])
        journal_calls = [entry.args[0] for entry in guest.output.call_args_list if 'journalctl' in entry.args[0]]
        self.assertEqual(len(journal_calls), 2)
        self.assertTrue(all('unix-session:1' in command for command in journal_calls))
        self.assertIn("'/home/test fixture/.cor-cosmic-authorization'", guest.remote.call_args.args[0])
        guest.remote.assert_called_once()
        self.assertEqual(answer.call_args_list, [
            call(monitor.return_value, report/'cosmic-authorization-cancel.png', {}, None),
            call(monitor.return_value, report/'cosmic-authorization-accept.png', {}, 'a'*48),
        ])
        monitor.return_value.close.assert_called_once()

    def test_cosmic_probe_waits_for_the_active_display_login(self):
        import linux_cosmic_desktop

        with tempfile.TemporaryDirectory() as temporary:
            home = Path(temporary)
            password = home/linux_cosmic_desktop.AUTH_PASSWORD
            password.touch(mode=0o600)
            marker = home/linux_cosmic_desktop.AUTH_MARKER

            def acknowledge(_delay):
                if marker.is_file():
                    self.assertEqual(marker.read_text(), 'login 1')
                    marker.write_text('ready')

            timeout = subprocess.TimeoutExpired('loginctl', 15)
            replies = [timeout, '', '1', timeout, '1', 'no', '1', 'yes']
            with patch.object(linux_cosmic_desktop, 'output', side_effect=replies) as output, \
                    patch.object(linux_gui.time, 'sleep', side_effect=acknowledge), \
                    patch.object(linux_cosmic_desktop, 'tun_permissions', return_value=('', 0o755)), \
                    patch.object(linux_cosmic_desktop, 'verify_authorization', return_value={'fixture': True}):
                linux_cosmic_desktop.authorize(home)
            self.assertEqual(output.call_count, len(replies))
            self.assertEqual(json.loads((home/linux_cosmic_desktop.AUTH_RESULT).read_text()),
                             {'session': '1', 'fixture': True})
            self.assertFalse(password.exists())

    def test_cosmic_early_authorization_exit_preserves_the_guest_error(self):
        import linux_cosmic_authorization

        result = {'error': 'The COSMIC user has no real display login'}
        log = 'Error executing command as another user: Not authorized'
        guest = SimpleNamespace(monitor_path=Path('/fixture/qmp.sock'),
                                output=MagicMock(side_effect=[json.dumps(result), log]))
        with tempfile.TemporaryDirectory() as temporary:
            report = Path(temporary)
            with patch.object(linux_cosmic_authorization, 'Monitor') as monitor, \
                    patch.object(linux_cosmic_authorization, 'answer_dialog') as answer, \
                    self.assertRaisesRegex(RuntimeError, 'before agent registration'):
                linux_cosmic_authorization.verify_dialogs(guest, report)
            self.assertEqual(json.loads((report/'cosmic-authorization-early-result.json').read_text()),
                             {'expected_phase': 'agent registration', 'guest_result': result,
                              'authorization_log': log})
            answer.assert_not_called()
            monitor.return_value.close.assert_called_once()


class LinuxVmConsoleTests(unittest.TestCase):

    def test_monitor_negotiates_before_using_the_short_command_timeout(self):
        import linux_vm_monitor

        stream = io.BytesIO(b'{"QMP": {"version": {}, "capabilities": []}}\r\n'
                            b'{"return": {}}\r\n')
        connection = MagicMock()
        connection.makefile.return_value = stream
        with patch.object(linux_vm_monitor.socket, 'socket', return_value=connection):
            monitor = linux_vm_monitor.Monitor(Path('/fixture/qmp.sock'))
        self.assertEqual(connection.settimeout.call_args_list, [call(60), call(10)])
        request = json.loads(connection.sendall.call_args.args[0])
        self.assertEqual(request['execute'], 'qmp_capabilities')
        connection.close.assert_not_called()
        monitor.close()
        self.assertTrue(stream.closed)
        connection.close.assert_called_once()

    def test_monitor_startup_failure_closes_the_socket_and_stream(self):
        import linux_vm_monitor

        for greeting, failure in [
            (b'{"QMP": {}}\n', TimeoutError('capability negotiation timed out')),
            (b'{"return": {}}\n', None),
        ]:
            with self.subTest(failure=failure):
                connection = MagicMock()
                stream = MagicMock()
                connection.makefile.return_value = stream
                stream.readline.side_effect = [greeting, failure] if failure else [greeting]
                with patch.object(linux_vm_monitor.socket, 'socket', return_value=connection):
                    with self.assertRaises((TimeoutError, RuntimeError)):
                        linux_vm_monitor.Monitor(Path('/fixture/qmp.sock'))
                stream.close.assert_called_once()
                connection.close.assert_called_once()
                self.assertEqual(connection.settimeout.call_args_list, [call(60)])

    @unittest.skipUnless(sys.platform.startswith('linux'), 'Requires a Linux terminal')
    def test_serial_probe_recovers_from_an_incomplete_command_in_a_real_terminal(self):
        import linux_vm_console
        import pty
        import select
        import signal
        import time

        child, terminal = pty.fork()
        if child == 0:
            os.execve('/bin/bash', ['bash', '--noprofile', '--norc', '-i'], {
                **os.environ, 'PS1': 'fixture-ready> ', 'PS2': 'fixture-incomplete> ',
                'PROMPT_COMMAND': '', 'TERM': 'dumb',
            })
        try:
            def receive():
                return os.read(terminal, 65536) if select.select([terminal], [], [], .05)[0] else b''

            def expect(marker):
                output = b''
                deadline = time.monotonic() + 5
                while time.monotonic() < deadline:
                    output += receive()
                    if marker in output:
                        return
                self.fail('The terminal fixture did not reach its expected prompt')

            expect(b'fixture-ready> ')
            os.write(terminal, b"id() { printf '0\\n'; }\n")
            expect(b'fixture-ready> ')
            os.write(terminal, b"printf '\n")
            expect(b'fixture-incomplete> ')
            console = object.__new__(linux_vm_console.Console)
            console.connection = SimpleNamespace(sendall=lambda payload: os.write(terminal, payload))
            console.receive = receive
            real_clock = time.monotonic
            started = real_clock()
            with patch.object(linux_vm_console.time, 'monotonic',
                              side_effect=lambda: started + (real_clock() - started) * 200):
                console.wait_shell(SimpleNamespace(poll=lambda: None))
        finally:
            os.close(terminal)
            try:
                os.kill(child, signal.SIGKILL)
            except ProcessLookupError:
                pass
            os.waitpid(child, 0)


if __name__ == '__main__':
    unittest.main()
