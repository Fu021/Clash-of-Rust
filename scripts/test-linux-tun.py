"""Test installed TUN authorization in a disposable network namespace (root).

The installed CLI is checked as root without a display or a polkit authority;
the Rust integration test then runs as the specified ordinary user. No host
routes, desktop proxy settings, or existing capability attributes are left changed.
"""
import argparse
import base64
import contextlib
import errno
from http.client import HTTPConnection, HTTPResponse, RemoteDisconnected
import json
import os
from pathlib import Path
import platform
import re
import shutil
import signal
import socket
import ssl
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request


def run(command, **kwargs):
    return subprocess.run([str(item) for item in command], check=True, **kwargs)


@contextlib.contextmanager
def isolated_resolved():
    # Called only after unshare --mount --net. No sockets, DNS files, routes,
    # or daemons from the host namespace are used or changed.
    run(['mount', '--make-rprivate', '/'])
    run(['mount', '-t', 'tmpfs', '-o', 'mode=0755', 'tmpfs', '/run'])
    isolated_sysfs = Path('/run/cor-isolated-sysfs')
    isolated_sysfs.mkdir()
    run(['mount', '-t', 'sysfs', '-o', 'ro,nosuid,nodev,noexec', 'sysfs', isolated_sysfs])
    # Replace only the tagged network view. Overmounting all of /sys would hide
    # cgroup and other host mounts that systemd-resolved needs during startup.
    run(['mount', '--bind', isolated_sysfs/'class/net', '/sys/class/net'])
    run(['mount', '--bind', isolated_sysfs/'devices/virtual/net', '/sys/devices/virtual/net'])
    # resolved creates its own runtime directory with systemd-resolve ownership
    # before dropping root. A precreated root-owned directory makes it exit.
    for directory in ('/run/dbus', '/run/systemd/netif/links'):
        Path(directory).mkdir(parents=True, exist_ok=True)
    daemon = next((p for p in (Path('/usr/lib/systemd/systemd-resolved'),
                              Path('/lib/systemd/systemd-resolved')) if p.is_file()), None)
    assert daemon and Path('/usr/bin/resolvectl').is_file(), 'systemd-resolved is required'
    with tempfile.TemporaryDirectory(prefix='clash-tun-dns-test-') as folder:
        config = Path(folder)/'dbus.conf'
        # No service activation and no PolicyKit authority or authentication
        # agent: DNS writes must use the authorized native DNS bridge.
        config.write_text('<busconfig><type>system</type>'
                          '<listen>unix:path=/run/dbus/system_bus_socket</listen>'
                          '<policy context="default"><allow user="*"/><allow own="*"/>'
                          '<allow send_destination="*"/><allow receive_sender="*"/></policy>'
                          '</busconfig>')
        with contextlib.ExitStack() as stack:
            log = stack.enter_context((Path(folder)/'daemons.log').open('w+'))
            def print_log():
                log.flush()
                log.seek(0)
                print(log.read())
            # Dump diagnostics even if a daemon exits before reaching yield.
            stack.callback(print_log)
            processes = []
            def terminate():
                for process in reversed(processes):
                    if process.poll() is None:
                        process.terminate()
                    try:
                        process.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait()
            stack.callback(terminate)
            processes.append(subprocess.Popen(['dbus-daemon', '--nofork', '--config-file='+str(config)],
                                              stdout=log, stderr=log))
            for _ in range(100):
                if Path('/run/dbus/system_bus_socket').exists():
                    break
                assert processes[0].poll() is None, 'Isolated D-Bus exited'
                time.sleep(0.05)
            else:
                raise RuntimeError('Isolated D-Bus did not start')
            processes.append(subprocess.Popen([str(daemon)], stdout=log, stderr=log,
                                               env=dict(os.environ, SYSTEMD_LOG_TARGET='console')))
            for _ in range(100):
                ready = subprocess.run(['busctl', '--system', '--timeout=1', 'status',
                                        'org.freedesktop.resolve1'], capture_output=True)
                if ready.returncode == 0:
                    break
                assert processes[-1].poll() is None, 'Isolated systemd-resolved exited'
                time.sleep(0.05)
            else:
                raise RuntimeError('Isolated systemd-resolved did not start')
            denied = subprocess.run(['busctl', '--system', '--timeout=1', 'status',
                                     'org.freedesktop.PolicyKit1'], capture_output=True)
            assert denied.returncode != 0, 'A PolicyKit authority must not be available'
            yield


def create_uplink_certificates(directory, addresses):
    ca, key = directory/'root.crt', directory/'root.key'
    root_config = directory/'root.cnf'
    root_config.write_text(
        '[req]\ndistinguished_name=subject\nx509_extensions=ca\nprompt=no\n'
        '[subject]\nCN=Disposable TUN test root\n'
        '[ca]\nbasicConstraints=critical,CA:TRUE\n'
        'keyUsage=critical,keyCertSign,cRLSign\nsubjectKeyIdentifier=hash\n'
        'authorityKeyIdentifier=keyid:always\n')
    run(['openssl', 'req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '1',
         '-config', root_config,
         '-keyout', key, '-out', ca], stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    run(['openssl', 'req', '-new', '-newkey', 'rsa:2048', '-nodes', '-subj', '/CN=Disposable DNS',
         '-keyout', directory/'server.key', '-out', directory/'server.csr'],
        stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    extensions = directory/'server.ext'
    extensions.write_text(
        'basicConstraints=critical,CA:FALSE\nextendedKeyUsage=serverAuth\n'
        'keyUsage=critical,digitalSignature,keyEncipherment\n'
        'subjectKeyIdentifier=hash\nauthorityKeyIdentifier=keyid:always\n'
        'subjectAltName='+','.join('IP:'+ip for ip in addresses)+',DNS:resolver.fixture.test\n')
    run(['openssl', 'x509', '-req', '-in', directory/'server.csr', '-CA', ca, '-CAkey', key,
         '-CAcreateserial', '-days', '1', '-extfile', extensions, '-out', directory/'server.crt'],
        stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    return ca


def system_ca_bundle():
    for location in ('/etc/ssl/certs/ca-certificates.crt', '/etc/pki/tls/certs/ca-bundle.crt',
                     '/etc/ssl/ca-bundle.pem', '/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem'):
        path = Path(location)
        if path.is_file():
            return path
    raise RuntimeError('The disposable guest has no recognized system CA bundle')


@contextlib.contextmanager
def isolated_uplink():
    """Real dual-stack peer, encrypted DNS and node, outside the client's TUN.

    Already inside private mount/network namespaces. Resolver IPs and CA trust
    exist only here; neither the host nor the Internet is involved.
    """
    from tun_dns_fixture import BOOTSTRAP, PUBLIC, NODE, WEBSITE
    namespace = 'cor-upstream'
    with tempfile.TemporaryDirectory(prefix='cor-upstream-') as temporary:
        directory = Path(temporary)
        directory.chmod(0o755)
        addresses = (*BOOTSTRAP, *PUBLIC)
        ca = create_uplink_certificates(directory, (*addresses, '192.0.2.254'))
        certificate = ca.read_bytes()
        context = ssl.create_default_context(cafile=str(ca))
        root_der = ssl.PEM_cert_to_DER_cert(certificate.decode('ascii'))
        assert root_der in context.get_ca_certs(binary_form=True), 'The fixture root is not a valid CA'
        system_bundle = system_ca_bundle()
        trust = directory/'trust.pem'
        # Keep the isolated root before the distribution's certificate entries.
        trust.write_bytes(certificate+b'\n'+system_bundle.read_bytes())
        run(['mount', '--bind', trust, system_bundle])
        # The core uses the system bundle, while the readiness probe must trust
        # only the CA generated for this isolated peer.
        assert system_bundle.read_bytes() == trust.read_bytes(), 'The isolated CA bundle was not mounted'
        bundle = ssl.create_default_context(cafile=str(system_bundle))
        assert root_der in bundle.get_ca_certs(binary_form=True), (
            'The isolated system CA bundle does not contain the fixture CA')
        run(['openssl', 'verify', '-x509_strict', '-CAfile', system_bundle,
             '-purpose', 'sslserver', '-verify_ip', BOOTSTRAP[0], directory/'server.crt'])
        run(['ip', 'netns', 'add', namespace])
        process = None
        try:
            run(['ip', 'link', 'add', 'uplink', 'type', 'veth', 'peer', 'name', 'peer'])
            run(['ip', 'link', 'set', 'peer', 'netns', namespace])
            for prefix, interface, v4, v6 in [
                ([], 'uplink', '192.0.2.1/24', '2001:db8:1::1/64'),
                (['ip', 'netns', 'exec', namespace], 'peer', '192.0.2.254/24', '2001:db8:1::fe/64'),
            ]:
                run([*prefix, 'ip', 'link', 'set', 'lo', 'up'])
                run([*prefix, 'ip', 'addr', 'add', v4, 'dev', interface])
                run([*prefix, 'ip', '-6', 'addr', 'add', v6, 'dev', interface, 'nodad'])
                run([*prefix, 'ip', 'link', 'set', interface, 'up'])
            assert int(Path('/sys/class/net/uplink/ifindex').read_text()) == (
                socket.if_nametoindex('uplink')), 'sysfs must observe the isolated network namespace'
            for address in (*addresses, *NODE, *WEBSITE):
                family, length = ('-6', 128) if ':' in address else ('-4', 32)
                run(['ip', '-n', namespace, family, 'addr', 'add', f'{address}/{length}', 'dev', 'lo'])
            run(['ip', 'route', 'add', 'default', 'via', '192.0.2.254', 'dev', 'uplink'])
            run(['ip', '-6', 'route', 'add', 'default', 'via', '2001:db8:1::fe', 'dev', 'uplink'])
            with (directory/'server.log').open('w+') as log:
                process = subprocess.Popen(['ip', 'netns', 'exec', namespace, sys.executable,
                                            Path(__file__).with_name('tun_dns_fixture.py'), directory],
                                           stdout=log, stderr=log)
                try:
                    deadline = time.monotonic() + 30
                    while time.monotonic() < deadline:
                        assert process.poll() is None, 'Upstream fixture exited'
                        if (directory/'ready').exists():
                            break
                        time.sleep(0.05)
                    else:
                        raise RuntimeError('Upstream fixture did not become ready')
                    # Fail with a useful TLS/DNS error before starting the
                    # core; the peer is reachable only inside this namespace.
                    query = (b'\x49\x52\x01\x00\x00\x01\x00\x00\x00\x00\x00\x00'
                             b'\x04node\x07fixture\x04test\x00\x00\x01\x00\x01')
                    encoded = base64.urlsafe_b64encode(query).rstrip(b'=').decode('ascii')
                    opener = urllib.request.build_opener(
                        urllib.request.ProxyHandler({}), urllib.request.HTTPSHandler(context=context))
                    try:
                        with opener.open(f'https://{BOOTSTRAP[0]}/dns-query?dns={encoded}', timeout=5) as response:
                            answer = response.read()
                            assert response.status == 200 and len(answer) >= len(query)+16, 'Encrypted DNS fixture failed'
                    except urllib.error.URLError:
                        # Keep verification enabled when reporting which peer
                        # and certificate the isolated connection actually saw.
                        try:
                            diagnostic = subprocess.run(
                                ['openssl', 's_client', '-connect', f'{BOOTSTRAP[0]}:443',
                                 '-CAfile', ca, '-verify_ip', BOOTSTRAP[0],
                                 '-verify_return_error', '-brief'],
                                input=b'', stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=8)
                            print('Fixture TLS diagnostic:', diagnostic.stdout.decode(errors='replace'), flush=True)
                        except (OSError, subprocess.TimeoutExpired) as error:
                            print('Fixture TLS diagnostic failed:', error, flush=True)
                        raise
                    yield system_bundle
                finally:
                    process.terminate()
                    process.wait(timeout=5)
                    log.seek(0)
                    print(log.read())
        finally:
            # Print tables on failure too, so a route regression is actionable.
            for family in ('-4', '-6'):
                for args in (['rule'], ['route', 'show', 'table', 'all']):
                    subprocess.run(['ip', family, *args], check=False)
            if process is not None and process.poll() is None:
                process.kill()
                process.wait()
            subprocess.run(['ip', 'netns', 'delete', namespace], check=False)
            run(['umount', system_bundle])


def tun_device_counters(device):
    links = json.loads(subprocess.check_output(
        ['ip', '-j', '-s', 'link', 'show', 'dev', device], text=True))
    if len(links) != 1 or links[0].get('ifname') != device:
        raise RuntimeError(f'Could not identify TUN interface {device}: {links}')
    stats = links[0].get('stats64') or links[0].get('stats')
    if not stats:
        raise RuntimeError(f'TUN interface statistics unavailable: {links}')
    return int(stats['rx']['bytes']), int(stats['tx']['bytes'])


def socks_http(host, port, url):
    target = urllib.parse.urlsplit(url)
    if target.scheme != 'http' or not target.hostname or target.username or target.password:
        raise ValueError('The isolated SOCKS probe requires a public HTTP URL without credentials')
    hostname = target.hostname.encode('idna')
    if len(hostname) > 255:
        raise ValueError('SOCKS destination name is too long')
    with socket.create_connection((host, port), timeout=10) as connection:
        def receive(size):
            data = bytearray()
            while len(data) < size:
                chunk = connection.recv(size-len(data))
                if not chunk:
                    raise EOFError('Truncated SOCKS response')
                data.extend(chunk)
            return bytes(data)

        connection.sendall(b'\x05\x01\x00')
        if receive(2) != b'\x05\x00':
            raise RuntimeError('The managed DIRECT listener rejected SOCKS authentication')
        connection.sendall(b'\x05\x01\x00\x03'+bytes([len(hostname)])+hostname
                           +(target.port or 80).to_bytes(2, 'big'))
        reply = receive(4)
        if reply[:3] != b'\x05\x00\x00':
            raise RuntimeError(f'The managed DIRECT listener rejected the target: {reply!r}')
        address_size = {1: 4, 4: 16}.get(reply[3])
        if reply[3] == 3:
            address_size = receive(1)[0]
        if address_size is None:
            raise RuntimeError('The managed DIRECT listener returned an invalid address type')
        receive(address_size+2)
        path = urllib.parse.urlunsplit(('', '', target.path or '/', target.query, ''))
        connection.sendall(
            f'GET {path} HTTP/1.1\r\nHost: {target.netloc}\r\nConnection: close\r\n\r\n'.encode('ascii'))
        response = HTTPResponse(connection)
        response.begin()
        body = response.read()
        assert response.status == 200, f'Managed DIRECT HTTP {response.status}; response={body[:256]!r}'
        return body


def redact_root_smoke_output(text, secret, directory):
    if secret:
        text = text.replace(secret, '[redacted]')
    text = text.replace(str(directory), '[test-directory]')
    return re.sub(r"""(?i)\b[a-z][a-z0-9+.-]*://[^\s"'<>\\]+""", '[redacted-url]', text)


def subscription_update_stdout(stdout, secret, directory):
    if not stdout.strip():
        return '[empty]'
    try:
        envelope = json.loads(stdout)
        rows = envelope.get('data') if isinstance(envelope, dict) else None
        if not isinstance(rows, list) or not all(isinstance(row, dict) for row in rows):
            return '[unexpected stdout format; content omitted]'
    except ValueError:
        return '[unexpected stdout format; content omitted]'
    details = []
    for row in rows:
        detail = {}
        for field in ('id', 'name', 'updated', 'error'):
            value = row.get(field)
            if isinstance(value, str):
                detail[field] = redact_root_smoke_output(value, secret, directory)
            elif value is None or isinstance(value, bool):
                detail[field] = value
        details.append(detail)
    return json.dumps(details, ensure_ascii=False)[:4096]


def root_cli_smoke(downloaded=None):
    """Exercise the installed headless root path before granting user TUN access."""
    cli = '/opt/clash-of-rust/cor'
    launcher = '/opt/clash-of-rust/clash-tun-launcher'
    rejected = subprocess.run([launcher, '-v'], capture_output=True, text=True, timeout=10)
    assert rejected.returncode != 0 and '不能以 root 运行' in rejected.stderr
    env = dict(os.environ)
    for key in ('DISPLAY', 'WAYLAND_DISPLAY', 'WAYLAND_SOCKET', 'DBUS_SESSION_BUS_ADDRESS'):
        env.pop(key, None)
    env['GSETTINGS_BACKEND'] = 'memory'
    with tempfile.TemporaryDirectory(prefix='cor-root-cli-') as temporary:
        directory = Path(temporary)
        env['CLASH_OF_RUST_DATA_DIR'] = str(directory/'data')
        command = [cli, '--lang=zh-CN', '--json', '--timeout', '30']
        secret = ''
        proxy_mode = 'tun'
        smoke_failed = False

        def invoke(*arguments, success=True):
            subscription_update = arguments == ('profile', 'update', 'direct-fallback')
            started_ns = time.monotonic_ns() if subscription_update else None
            output = subprocess.run([*command, *map(str, arguments)], env=env,
                                    capture_output=True, text=True, timeout=45)
            if success:
                if output.returncode != 0 and subscription_update:
                    finished_ns = time.monotonic_ns()
                    detail = subscription_update_stdout(output.stdout, secret, directory)
                    error = redact_root_smoke_output(output.stderr, secret, directory)[:4096]
                    raise AssertionError(
                        f'root cor {arguments} exit={output.returncode} mode={proxy_mode} '
                        f'monotonic_ns={started_ns}..{finished_ns}\nstderr: {error}\nstdout: {detail}')
                assert output.returncode == 0, f'root cor {arguments}: {output.stderr}'
                if arguments[:1] == ('logs',):
                    return [json.loads(line)['data'] for line in output.stdout.splitlines() if line]
                return json.loads(output.stdout)['data']
            assert output.returncode != 0, f'Invalid configuration was accepted: {arguments}'
            return output.stderr

        def http(host, port, path, secret=None, headers=None, timeout=10):
            connection = HTTPConnection(host, port, timeout=timeout)
            try:
                request_headers = dict(headers or {})
                if secret:
                    request_headers['Authorization'] = 'Bearer '+secret
                connection.request('GET', path, headers=request_headers)
                response = connection.getresponse()
                body = response.read()
                assert response.status == 200, (
                    f'HTTP {host}:{port}: {response.status}; response={body[:256]!r}')
                return body
            finally:
                connection.close()

        try:
            invoke('config', 'check')
            assert invoke('start')['running']
            settings = json.loads((directory/'data/settings.json').read_text())
            mixed, controller = settings['mixed_port'], settings['controller_port']
            secret = settings['secret']

            def api(path):
                return json.loads(http('127.0.0.1', controller, '/'+path, secret))

            def verify_tun_http():
                device = 'CorRootTest'
                route = json.loads(subprocess.check_output(
                    ['ip', '-j', 'route', 'get', '203.0.113.20'], text=True))
                assert len(route) == 1 and route[0].get('dev') == device, (
                    f'Root traffic route does not use {device}: {route}')
                before_rx, before_tx = tun_device_counters(device)
                before_download = api('connections')['downloadTotal']
                assert http('203.0.113.20', 80, '/auto-check') == b'protected-ok'
                deadline = time.monotonic()+10
                while True:
                    rx, tx = tun_device_counters(device)
                    download = api('connections')['downloadTotal']
                    if rx > before_rx and tx > before_tx and download > before_download:
                        break
                    if time.monotonic() >= deadline:
                        raise AssertionError(
                            f'TUN traffic not accounted: route={route}, '
                            f'rx={before_rx}->{rx}, tx={before_tx}->{tx}, '
                            f'download={before_download}->{download}')
                    time.sleep(0.2)

            assert http('127.0.0.1', mixed, 'http://203.0.113.20/auto-check') == b'protected-ok'
            invalid = directory/'invalid.yaml'
            invalid.write_text('proxies: [{name: InvalidRootNode, type: COR_INVALID_PROXY_TYPE}]\n'
                               'rules: ["MATCH,DIRECT"]\n')
            error = invoke('profile', 'import', invalid, '--name', 'invalid', success=False)
            assert 'mihomo 配置校验失败' in error and 'COR_INVALID_PROXY_TYPE'.lower() in error.lower(), error
            assert secret not in error, 'Validation errors exposed the controller secret'

            # Use only the isolated upstream; this test never needs public DNS.
            profile = directory/'root.yaml'
            profile.write_text('proxies: []\nrules: ["MATCH,DIRECT"]\n'
                               'dns: {enable: true, enhanced-mode: fake-ip, '
                               'nameserver: ["https://192.0.2.254/dns-query#DIRECT"]}\n'
                               'tun: {device: CorRootTest, dns-hijack: []}\n')
            invoke('config', 'set', 'dns_override', 'false')
            invoke('profile', 'import', profile, '--name', 'root-network')
            invoke('profile', 'use', 'root-network')
            invoke('proxy', 'tun')
            assert api('configs')['tun']['enable']
            assert invoke('status')['host_routes']['holder_scope'] == 'current_user'
            assert invoke('status', '--all-users')['host_routes']['holder_scope'] == 'all_users'
            verify_tun_http()
            invoke('stop')
            # A fresh root daemon must also restore a persisted TUN mode.
            assert invoke('start')['running'] and api('configs')['tun']['enable']
            verify_tun_http()
            if downloaded:
                # Root runs the chosen core itself, without the ordinary user's launcher.
                # Pin the bundled core first: the automatic choice would already count the
                # copied version as selected, and selecting it again restarts nothing.
                bundled = invoke('core', 'use', 'bundled')['running']
                shutil.copytree(downloaded, directory/'data/cores/mihomo'/downloaded.name)
                for selection, version in ((downloaded.name, downloaded.name), ('bundled', bundled)):
                    assert invoke('core', 'use', selection)['running'] == version
                    assert api('configs')['tun']['enable'], 'Switching the core turned TUN off'
                    verify_tun_http()
                rows = invoke('core', 'remove', downloaded.name)['versions']
                assert [row['source'] for row in rows] == ['bundled'], rows
                assert not Path('/var/lib/clash-of-rust/core/mihomo').exists(), (
                    'Root replaced the TUN core of ordinary users')
                print('PASS: root cor switches a downloaded core and back with TUN active', flush=True)
            from tun_ipv6_lifecycle import verify
            verify(directory, invoke, api, http)
            invoke('stop')
            assert invoke('start')['running'] and api('configs')['tun']['enable']
            unavailable = directory/'unavailable.yaml'
            unavailable.write_text(
                'proxies: [{name: Unavailable, type: socks5, server: 203.0.113.10, port: 9}]\n'
                'rules: ["MATCH,Unavailable"]\n'
                'dns: {enable: true, enhanced-mode: fake-ip, '
                'nameserver: ["https://192.0.2.254/dns-query#DIRECT"], '
                'direct-nameserver: ["https://1.1.1.1/dns-query#DIRECT"], '
                'direct-nameserver-follow-policy: false}\n'
                'tun: {device: CorRootTest, dns-hijack: []}\n')
            invoke('profile', 'import', unavailable, '--name', 'unavailable-nodes')
            invoke('profile', 'use', 'unavailable-nodes')
            previous = invoke('status')
            subscription_url = 'http://updates.fixture.test/subscription.yaml'
            direct = json.loads((directory/'data/settings.json').read_text())['direct_download_port']
            assert direct > 0 and direct not in (mixed, controller), 'Managed DIRECT listener is missing'

            def verify_independent_direct():
                from tun_dns_fixture import UPDATES
                headers = {'Host': urllib.parse.urlsplit(subscription_url).netloc}
                for family, address in zip(('-4', '-6'), UPDATES):
                    routes = json.loads(subprocess.check_output(
                        ['ip', family, '-j', 'route', 'get', address], text=True))
                    assert len(routes) == 1 and routes[0].get('dev') == 'uplink', (
                        f'Update fixture must remain on the physical peer: {routes}')
                connection = HTTPConnection('127.0.0.1', mixed, timeout=15)
                try:
                    connection.request('GET', subscription_url, headers=headers)
                    rejected = connection.getresponse()
                    assert rejected.status != 200, 'The failed-node proxy unexpectedly recovered'
                    rejected.read()
                finally:
                    connection.close()
                deadline = time.monotonic() + 30
                while True:
                    try:
                        body = socks_http('127.0.0.1', direct, subscription_url)
                        break
                    except RemoteDisconnected:
                        if time.monotonic() >= deadline:
                            raise
                        time.sleep(0.5)
                assert body == (
                    b'proxies: []\nrules: ["MATCH,DIRECT"]\n'
                ), 'Managed DIRECT could not bypass the failed node or resolve the update domain'

            verify_independent_direct()
            invoke('profile', 'add', 'direct-fallback', subscription_url)
            invoke('profile', 'update', 'direct-fallback')
            after = invoke('status')
            assert (after['profile'] == previous['profile'] and after['mode'] == previous['mode']
                    and after['proxy'] == previous['proxy']), 'Download fallback changed the active network'
            print('PASS: subscription import/update bypass a failed rule through managed DIRECT with TUN active',
                  flush=True)
            invoke('proxy', 'off')
            invoke('stop')
            assert invoke('start')['running']
            assert not api('configs')['tun']['enable']
            assert api('configs')['mode'] == 'direct', 'Plain cor proxy off must keep the local port direct'
            assert invoke('status')['port_direct'] is True
            for proxy_args, label in ((('off', '--keep-ports'), 'off --keep-ports'), (('system',), 'system')):
                invoke('proxy', *proxy_args)
                assert not api('configs')['tun']['enable']
                before_update = invoke('status')
                assert before_update['port_direct'] is False
                verify_independent_direct()
                invoke('profile', 'update', 'direct-fallback')
                after = invoke('status')
                assert after['profile'] == previous['profile'], 'Update required changing subscriptions'
                assert after['mode'] == previous['mode'], 'Update changed the rule mode'
                assert after['proxy'] == before_update['proxy'], 'Update changed proxy ownership or mode'
                print(f'PASS: {label} mode keeps the failed-node profile and network state '
                      'while subscription updates use independent DIRECT', flush=True)
            invoke('proxy', 'off')
        except Exception:
            smoke_failed = True
            for path, label in (('/diagnostics', 'subscription timeline'), ('/metrics', 'metrics')):
                try:
                    data = http('192.0.2.254', 80, path, timeout=3).decode()
                    print(f'Isolated upstream {label}:', data, flush=True)
                except Exception as error:
                    print(f'Isolated upstream {label} unavailable:',
                          redact_root_smoke_output(str(error), secret, directory), flush=True)
            try:
                diagnostics = subprocess.run([*command, 'logs', '--limit', '500'], env=env,
                                             capture_output=True, text=True, timeout=45)
                print(redact_root_smoke_output(diagnostics.stdout+diagnostics.stderr, secret, directory),
                      flush=True)
            except Exception as error:
                print('Root CLI logs unavailable:',
                      redact_root_smoke_output(str(error), secret, directory), flush=True)
            raise
        finally:
            try:
                invoke('stop')
            except Exception as error:
                if not smoke_failed:
                    raise
                print('Root CLI stop failed:',
                      redact_root_smoke_output(str(error), secret, directory), flush=True)
        assert not (directory/'data/control.json').exists(), 'Root daemon survived cor stop'
        links = json.loads(subprocess.check_output(['ip', '-json', 'link', 'show'], text=True))
        assert not any(link['ifname'] == 'CorRootTest' for link in links), 'Root TUN was not removed'
    print('PASS: installed root CLI validation, startup, proxy traffic, TUN, restart and cleanup', flush=True)


@contextlib.contextmanager
def isolated_accounts():
    """Account/sudo policy changes exist only in this private mount namespace."""
    import pwd

    with tempfile.TemporaryDirectory(prefix='cor-account-matrix-') as temporary:
        root = Path(temporary)
        root.chmod(0o755)
        identities = []
        used = {entry.pw_uid for entry in pwd.getpwall()}
        for uid in range(60001, 60101):
            if uid in used:
                continue
            name = 'cor-matrix-'+str(len(identities))
            home = root/name
            home.mkdir(mode=0o700)
            os.chown(home, uid, uid)
            identities.append({'name': name, 'uid': uid, 'home': home})
            if len(identities) == 2:
                break
        assert len(identities) == 2
        mounts = []
        try:
            for name in ('passwd', 'group', 'shadow', 'gshadow'):
                source = Path('/etc')/name
                if name == 'gshadow' and not source.exists():
                    continue
                copy = root/name
                shutil.copy2(source, copy)
                with copy.open('a') as stream:
                    for user in identities:
                        username, uid, home = user['name'], user['uid'], user['home']
                        stream.write({
                            'passwd': f'{username}:x:{uid}:{uid}::{home}:/bin/sh\n',
                            'group': f'{username}:x:{uid}:\n',
                            'shadow': f'{username}:!:20000:0:99999:7:::\n',
                            'gshadow': f'{username}:!::\n',
                        }[name])
                run(['mount', '--bind', copy, source])
                mounts.append(source)
            sudoers = root/'sudoers.d'
            shutil.copytree('/etc/sudoers.d', sudoers)
            rule = sudoers/'cor-matrix'
            rule.write_text(''.join(f'{user["name"]} ALL=(root) NOPASSWD: /opt/clash-of-rust/cor\n'
                                    for user in identities))
            rule.chmod(0o440)
            run(['visudo', '-cf', rule], stdout=subprocess.DEVNULL)
            run(['mount', '--bind', sudoers, '/etc/sudoers.d'])
            mounts.append('/etc/sudoers.d')
            yield root, identities
        finally:
            # The enclosing namespace will disappear too; unmount now so getent
            # and sudo never retain paths in the removed temporary directory.
            for path in reversed(mounts):
                run(['umount', path])


def account_cli_matrix():
    """Exercise installed commands as a user, sudo caller, selected user and root."""
    cli = '/opt/clash-of-rust/cor'
    catalogue = set(re.findall(r'command!\(\s*"([^"]+)"',
                              (Path(__file__).resolve().parents[1]/'apps/cli/src/args.rs').read_text()))
    with isolated_accounts() as (temporary, users):
        root_home = temporary/'root'
        root_home.mkdir(mode=0o700)
        base_env = dict(os.environ, HOME=str(root_home), USER='root', LOGNAME='root')
        for key in ('DISPLAY', 'WAYLAND_DISPLAY', 'WAYLAND_SOCKET', 'DBUS_SESSION_BUS_ADDRESS',
                    'CLASH_OF_RUST_DATA_DIR', 'XDG_DATA_HOME', 'XDG_CONFIG_HOME',
                    'XDG_CACHE_HOME', 'XDG_STATE_HOME', 'XDG_RUNTIME_DIR',
                    'SUDO_UID', 'SUDO_GID', 'SUDO_USER', 'SUDO_COMMAND'):
            base_env.pop(key, None)

        def invoke(user, mode, *arguments, success=True, json_output=True, json_lines=False, text=None):
            env = dict(base_env)
            kwargs = {}
            prefix = []
            if user is not None:
                env.update(HOME=str(user['home']), USER=user['name'], LOGNAME=user['name'])
            if mode in ('user', 'sudo'):
                def drop():
                    os.setgroups([])
                    os.setgid(user['uid'])
                    os.setuid(user['uid'])
                kwargs['preexec_fn'] = drop
            if mode == 'sudo':
                prefix = ['/usr/bin/sudo', '-n', '--']
            command = [*prefix, cli, '--timeout', '15']
            if json_output:
                command += ['--jsonl' if json_lines else '--json']
            if mode == 'selected':
                command += ['--user', user['name']]
            output = subprocess.run([*command, *map(str, arguments)], env=env, input=text,
                                    capture_output=True, text=True, timeout=35, **kwargs)
            assert (output.returncode == 0) == success, (
                mode, user and user['name'], arguments, output.returncode, output.stdout, output.stderr)
            if success and json_output:
                try:
                    if json_lines:
                        return [json.loads(line)['data'] for line in output.stdout.splitlines()]
                    return json.loads(output.stdout)['data']
                except (ValueError, KeyError) as error:
                    raise AssertionError((mode, arguments, output.stdout, output.stderr)) from error
            return output

        def data(user):
            return user['home']/'.local/share/clashofrust'

        def snapshot(user):
            directory = data(user)
            return {str(p.relative_to(directory)): (p.read_bytes(), p.stat().st_uid)
                    for p in directory.rglob('*') if p.is_file() and p.name not in ('daemon.log', 'control.json')}

        try:
            for user in users:
                # Every catalogue entry has a usable help entry in both contexts;
                # help must not create a data directory or require a display.
                for path in sorted(catalogue):
                    for mode in ('root', 'user'):
                        output = invoke(user, mode, 'help', *path.split(), '--lang=zh-CN', json_output=False)
                        assert '用法：cor ' in output.stdout
                assert not data(user).exists()
                invoke(user, 'user', 'profile', 'list', '--all-users', success=False)
                invoke(user, 'user', 'status', '--all-users', success=False)
                invoke(user, 'user', '--user', users[1]['name'], 'status', success=False)
                raw = ('proxies: []\nproxy-groups: [{name: Route, type: select, proxies: [DIRECT, REJECT]}]\n'
                       'rules: ["MATCH,Route"]\n'
                       'dns: {enable: true, enhanced-mode: fake-ip, '
                       'nameserver: ["https://192.0.2.254/dns-query#DIRECT"]}\n'
                       f'tun: {{device: CorMatrix{user["uid"]}, dns-hijack: []}}\n')
                source = user['home']/'source.yaml'
                source.write_text(raw)
                source.chmod(0o600)
                os.chown(source, user['uid'], user['uid'])
                invoke(user, 'user', 'profile', 'import', source, '--name', 'Same name')
                invoke(user, 'user', 'profile', 'use', 'Same name')
                # Avoid contention between independent users' mixed listeners.
                import socket
                with socket.socket() as listener:
                    listener.bind(('127.0.0.1', 0))
                    port = listener.getsockname()[1]
                invoke(user, 'user', 'config', 'set', 'mixed_port', port)
                invoke(user, 'user', 'config', 'set', 'dns_override', 'false')
                invoke(user, 'user', 'config', 'set', 'subscription_update_interval_minutes', '0')

            alice, bob = users
            alice_before, bob_before = snapshot(alice), snapshot(bob)
            invoke(alice, 'user', '--data-dir', data(bob), 'profile', 'list', success=False)
            assert snapshot(bob) == bob_before
            invoke(None, 'root', 'profile', 'list', '--all-users', json_output=False)
            overview = invoke(None, 'root', 'profile', 'list', '--all-users')
            same_name = [p for p in overview if p['name'] == 'Same name']
            assert {p['owner'] for p in same_name} == {alice['name'], bob['name']}
            assert snapshot(alice) == alice_before and snapshot(bob) == bob_before
            assert not (root_home/'.local/share/clashofrust').exists(), 'Read-only inventory created a root backend'
            filtered = invoke(None, 'root', 'profile', 'list', '--all-users', '--filter', bob['name'])
            assert filtered and all(p['owner'] == bob['name'] for p in filtered)

            first_pid = json.loads((data(alice)/'control.json').read_text())['pid']
            for mode in ('user', 'sudo', 'selected'):
                entries = invoke(alice, mode, 'profile', 'list')
                assert any(p['name'] == 'Same name' and p['active'] for p in entries)
                assert json.loads((data(alice)/'control.json').read_text())['pid'] == first_pid
                assert invoke(alice, mode, 'profile', 'directory') == str(data(alice)/'profiles')
                invoke(alice, mode, 'config', 'get')
                invoke(alice, mode, 'config', 'set', 'text_scale', '100')
                invoke(alice, mode, 'config', 'set', 'text_scale', '1', success=False)
                assert invoke(alice, mode, 'config', 'get', 'text_scale')['text_scale'] == 100
                invoke(alice, mode, 'config', 'check')
                invoke(alice, mode, 'config', 'effective', json_output=False)
                invoke(alice, mode, 'env', '--shell', 'bash')
                invoke(alice, mode, 'geo', 'status')
                invoke(alice, mode, 'ip-check', 'list')
                invoke(alice, mode, 'claude', 'audit', '--offline')
                invoke(alice, mode, 'claude', 'protect')
                invoke(alice, mode, 'service', 'status')
                invoke(alice, mode, 'rule', 'add', 'DOMAIN,matrix.test,REJECT')
                rules = invoke(alice, mode, 'rule', 'list')['items']
                identifier = next(p['id'] for p in rules if p['rule'] == 'DOMAIN,matrix.test,REJECT')
                invoke(alice, mode, 'rule', 'edit', identifier, 'DOMAIN,matrix-edited.test,REJECT')
                invoke(alice, mode, 'rule', 'move', identifier, '2')
                invoke(alice, mode, 'rule', 'enable', identifier, 'off')
                invoke(alice, mode, 'rule', 'shortcut')
                invoke(alice, mode, 'rule', 'remove', identifier, '--yes')
                exported = alice['home']/f'{mode}-profile.yaml'
                invoke(alice, mode, 'profile', 'export', 'Same name', '--output', exported,
                       json_output=False)
                assert exported.stat().st_uid == alice['uid'] and exported.stat().st_mode & 0o777 == 0o600
                invoke(alice, mode, 'profile', 'update', 'Same name')
                invoke(alice, mode, 'profile', 'edit', 'Same name', '--name', 'Renamed')
                invoke(alice, mode, 'profile', 'edit', 'Renamed', '--name', 'Same name')
                invoke(alice, mode, 'version')
                invoke(alice, mode, 'completion', 'bash', json_output=False)
                # Admin network commands grant only the fixed helper. The core
                # and all persistent files must still belong to Alice.
                if mode != 'user':
                    invoke(alice, mode, 'start')
                    invoke(alice, mode, 'proxy', 'tun')
                    assert invoke(alice, mode, 'status')['proxy'] == 'tun'
                    pid = json.loads((data(alice)/'control.json').read_text())['pid']
                    uids = next(line for line in Path(f'/proc/{pid}/status').read_text().splitlines()
                                if line.startswith('Uid:')).split()[1:]
                    assert set(uids) == {str(alice['uid'])}, 'A user backend retained root'
                    invoke(alice, mode, 'node', 'list')
                    invoke(alice, mode, 'node', 'select', 'Route', 'DIRECT')
                    invoke(alice, mode, 'mode', 'global')
                    invoke(alice, mode, 'mode', 'rule')
                    invoke(alice, mode, 'connection', 'list')
                    invoke(alice, mode, 'connection', 'show', 'missing', success=False)
                    invoke(alice, mode, 'connection', 'close', '--all', '--yes')
                    invoke(alice, mode, 'logs', json_lines=True)
                    invoke(alice, mode, 'logs', 'export', '--output', alice['home']/f'{mode}-logs.txt',
                           json_output=False)
                    invoke(alice, mode, 'logs', 'clear', '--yes')
                    invoke(alice, mode, 'restart')
                    assert invoke(alice, mode, 'proxy')['proxy'] == 'tun'
                    invoke(alice, mode, 'proxy', 'off')
                for path in data(alice).rglob('*'):
                    assert path.stat().st_uid == alice['uid'], f'User data became root-owned: {path}'
            assert snapshot(bob) == bob_before, 'Other users were modified'
            bob_entries = invoke(bob, 'sudo', 'profile', 'list')
            assert any(p['name'] == 'Same name' and p['active'] for p in bob_entries)
            assert snapshot(bob) == bob_before, 'Sudo selected or modified the wrong user data'
            # stdin and option-like names survive privilege delegation unchanged.
            invoke(alice, 'sudo', 'profile', 'import', '-', '--name', '--user=literal',
                   text='proxies: []\nrules: ["MATCH,DIRECT"]\n')
            invoke(alice, 'sudo', 'profile', 'remove', '--yes', '--', '--user=literal')
            for user in users:
                invoke(user, 'user', 'stop')
                assert not (data(user)/'control.json').exists()
            # Foreground mode also retains the selected account and cleans up
            # after SIGTERM; no extra graphical session is involved.
            process = subprocess.Popen([cli, '--user', alice['name'], 'run', '--no-core', '--quiet'],
                                       env=dict(base_env, COR_MATRIX_ADMIN_TOKEN='synthetic-root-only',
                                                CLASH_OF_RUST_DATA_DIR=str(root_home/'forbidden')),
                                       stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
                                       text=True, start_new_session=True)
            try:
                deadline = time.monotonic()+15
                while True:
                    assert process.poll() is None, process.stderr.read()
                    assert time.monotonic() < deadline, 'Selected foreground owner did not start'
                    control = data(alice)/'control.json'
                    if control.exists():
                        pid = json.loads(control.read_text())['pid']
                        status = Path(f'/proc/{pid}/status').read_text()
                        caught = next(line for line in status.splitlines() if line.startswith('SigCgt:'))
                        if int(caught.split()[1], 16) & (1 << (signal.SIGTERM - 1)):
                            environment = Path(f'/proc/{pid}/environ').read_bytes().split(b'\0')
                            assert not any(v.startswith(b'COR_MATRIX_ADMIN_TOKEN=') for v in environment)
                            assert b'HOME='+os.fsencode(alice['home']) in environment
                            break
                    time.sleep(0.05)
            finally:
                if process.poll() is None:
                    os.killpg(process.pid, signal.SIGTERM)
                process.communicate(timeout=15)
            assert not (data(alice)/'control.json').exists()
            assert not (root_home/'forbidden').exists()
            print(json.dumps({'account_matrix': True, 'help_commands': len(catalogue),
                              'contexts': ['user', 'sudo', 'selected-user', 'direct-root'],
                              'read_only_inventory': True, 'cross_user_denied': True,
                              'owner_and_backend_reuse': True,
                              'admin_environment_filtered': True,
                              'not_exercised': ['public downloads/install', 'interactive polkit agent',
                                                'real login/autostart', 'public DNS/IP/Claude probes']}),
                  flush=True)
        finally:
            for user in users:
                invoke(user, 'user', 'stop')


def downloaded_core_checks(directory, native_checks):
    """Repeat the ordinary-user checks on an authorized, downloaded core."""
    from downloaded_core import identity
    client = '/opt/clash-of-rust/clash-of-rust'
    protected = Path('/var/lib/clash-of-rust/core/mihomo')
    core, digest, version = identity(directory)
    assert not protected.exists(), 'Another downloaded core is already authorized'
    try:
        run([client, '--sync-mihomo-core', core, digest, version])
        owner = protected.stat()
        assert owner.st_uid == 0 and not owner.st_mode & 0o022, 'TUN core is not administrator-owned'
        native_checks(MIHOMO_TEST_DOWNLOADED_CORE=str(directory))
    finally:
        run([client, '--reset-mihomo-core'])
    assert not protected.exists(), 'Restoring the bundled TUN core left the downloaded one'
    print(f'PASS: downloaded core {version} runs TUN for an ordinary user and is removed again', flush=True)


def main():
    import pwd

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--test-binary', type=Path, required=True)
    parser.add_argument('--uid', type=int, required=True)
    parser.add_argument('--inside-namespace', action='store_true')
    parser.add_argument('--with-user-tests', action='store_true')
    parser.add_argument('--tcg', action='store_true')
    parser.add_argument('--proxy-benchmark', action='store_true')
    parser.add_argument('--downloaded-core', type=Path)
    parser.add_argument('--test-case', default='basic_system_proxy_and_tun', choices=('basic_system_proxy_and_tun',))
    args = parser.parse_args()
    assert os.geteuid() == 0 and args.uid != 0
    binary = args.test_binary.resolve(strict=True)
    user = pwd.getpwuid(args.uid)
    arm_tcg = args.tcg and platform.machine() in ('aarch64', 'arm64')
    if args.tcg:
        tun_timeout = 1200
    else:
        tun_timeout = 360 if args.proxy_benchmark else 240

    def ordinary_user():
        os.setgroups([])
        os.setgid(user.pw_gid)
        os.setuid(user.pw_uid)

    if args.inside_namespace:
        signal.signal(signal.SIGTERM, signal.SIG_DFL)
        signal.signal(signal.SIGINT, signal.default_int_handler)
        with isolated_resolved(), isolated_uplink() as ca_bundle:
            if args.with_user_tests:
                print('Checking the installed root CLI in the isolated network', flush=True)
                root_cli_smoke(args.downloaded_core)
                print('Checking the installed CLI across local accounts', flush=True)
                account_cli_matrix()
            run(['/opt/clash-of-rust/clash-of-rust', '--authorize-tun'])
            benchmark = contextlib.nullcontext({})
            if args.proxy_benchmark:
                from proxy_benchmark import fixture
                benchmark = fixture(uid=user.pw_uid, gid=user.pw_gid)
            def native_checks(**environment):
                print(f'Checking native proxy and TUN traffic with a {tun_timeout}s deadline', flush=True)
                run([binary, args.test_case, '--exact',
                     '--ignored', '--test-threads=1', '--nocapture'],
                    env=dict(os.environ, CLASH_TUN_TEST_NAMESPACE='1', CLASH_PROXY_SMOKE='1',
                             MIHOMO_TEST_RESOURCES='/opt/clash-of-rust/resources', MIHOMO_TEST_CLI='/opt/clash-of-rust/cor',
                             GSETTINGS_BACKEND='memory', SSL_CERT_FILE=str(ca_bundle),
                             CLASH_TUN_TEST_ARM_TCG='1' if arm_tcg else '0',
                             SSL_CERT_DIR='/etc/ssl/certs', **environment),
                    preexec_fn=ordinary_user, timeout=tun_timeout)

            with benchmark as benchmark_environment:
                native_checks(**benchmark_environment)
            if args.downloaded_core:
                downloaded_core_checks(args.downloaded_core, native_checks)
        return

    core = '/opt/clash-of-rust/resources/mihomo'
    launcher = '/opt/clash-of-rust/clash-tun-launcher'
    dns_helper = '/opt/clash-of-rust/libexec/resolvectl'
    def attribute(path):
        try:
            return os.getxattr(path, 'security.capability')
        except OSError as error:
            if error.errno != errno.ENODATA:
                raise
            return None
    original = {path: attribute(path) for path in (core, launcher)}
    original_dns_mode = os.stat(dns_helper).st_mode & 0o7777
    try:
        user_tests = ['--with-user-tests'] if args.with_user_tests else []
        if args.tcg:
            user_tests += ['--tcg']
        if args.proxy_benchmark:
            user_tests += ['--proxy-benchmark']
        if args.downloaded_core:
            user_tests += ['--downloaded-core', args.downloaded_core]
        setup_and_cli_budget = 280
        if args.with_user_tests:
            if args.tcg:
                setup_and_cli_budget = 1800
            elif platform.machine() in ('aarch64', 'arm64'):
                setup_and_cli_budget = 560
        run(['unshare', '--net', '--pid', '--mount-proc', '--kill-child', '--',
             sys.executable, Path(__file__).resolve(),
             '--inside-namespace', '--test-binary', binary, '--uid', args.uid,
             '--test-case', args.test_case, *user_tests],
            timeout=setup_and_cli_budget + tun_timeout * (2 if args.downloaded_core else 1))
        print(json.dumps({'basic': True, 'native_authorization': True, 'root_cli': args.with_user_tests, 'ordinary_user': args.uid,
                          'tun_traffic_cleanup': True, 'network_namespace': True,
                          'resolved_without_polkit': True}))
    finally:
        os.chmod(dns_helper, original_dns_mode)
        for path, value in original.items():
            if value is None:
                if attribute(path) is not None:
                    os.removexattr(path, 'security.capability')
            else:
                os.setxattr(path, 'security.capability', value)


if __name__ == '__main__':
    main()
