"""Shared standard-library build helpers; never installed with the application."""
import contextlib
import ctypes
import hashlib
import http.client
import json
import os
import platform
from pathlib import Path
import re
import shutil
import subprocess
import struct
import time
import urllib.parse
import urllib.request
import zipfile

ROOT = Path(__file__).resolve().parent.parent
RESOURCE_NAMES = ('default.yaml', 'settings-defaults.json')
GEO_NAMES = ('GeoIP.dat', 'GeoSite.dat', 'Country.mmdb', 'ASN.mmdb')


def run(args, **kwargs):
    return subprocess.run([str(a) for a in args], check=True, cwd=ROOT, **kwargs)


def cargo_messages(args, *, cwd=ROOT, log=None, timeout=None, stderr=None):
    """Keep Cargo JSON diagnostics when compilation fails before artifact parsing."""
    result = subprocess.run([str(a) for a in args], cwd=cwd, text=True,
                            stdout=subprocess.PIPE, stderr=stderr, timeout=timeout)
    if log is not None:
        Path(log).parent.mkdir(parents=True, exist_ok=True)
        Path(log).write_text(result.stdout, encoding='utf-8')
    if result.returncode:
        for line in result.stdout.splitlines():
            try:
                entry = json.loads(line)
            except json.JSONDecodeError:
                print(line, flush=True)
                continue
            if entry.get('reason') == 'compiler-message':
                print(entry.get('message', {}).get('rendered', line), flush=True)
        raise subprocess.CalledProcessError(result.returncode, args, output=result.stdout)
    return result.stdout


def sha256(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def manifest_version(text):
    import tomllib

    manifest = tomllib.loads(text)
    return manifest.get('package', manifest.get('workspace', {}).get('package', {}))['version']


def package_version(source=None):
    return manifest_version(((Path(source) if source else ROOT)/'Cargo.toml').read_text(encoding='utf-8'))


def desktop_cargo_scope(source=ROOT):
    import tomllib

    source = Path(source)
    manifest = tomllib.loads((source/'Cargo.toml').read_text(encoding='utf-8'))
    members = manifest.get('workspace', {}).get('members', [])
    desktop_and_shared = {
        'crates/client-core', 'crates/client-runtime', 'apps/cli', 'crates/client-ui',
        'apps/desktop', 'apps/desktop-ui', 'crates/desktop-shell', 'crates/desktop-protocol',
    }
    scope = ['--workspace']
    for relative in members:
        if relative not in desktop_and_shared:
            package = tomllib.loads((source/relative/'Cargo.toml').read_text(encoding='utf-8'))
            scope.extend(['--exclude', package['package']['name']])
    return scope


def desktop_directory(source=None):
    source = Path(source) if source else ROOT
    return source/'apps/desktop' if (source/'apps/desktop/Cargo.toml').is_file() else source


def core_directory(source=None):
    source = Path(source) if source else ROOT
    return source/'crates/client-core' if (source/'crates/client-core/Cargo.toml').is_file() else source


def host_system():
    return {'Windows': 'windows', 'Linux': 'linux', 'Darwin': 'macos'}[platform.system()]


def host_arch():
    machine = platform.machine().lower()
    if machine in ('aarch64', 'arm64'):
        return 'arm64'
    if machine in ('amd64', 'x86_64', 'x64'):
        return 'x64'
    raise ValueError('Unsupported host architecture: '+machine)


def bundle_directory(system, arch):
    if system not in ('windows', 'linux', 'macos') or arch not in ('x64', 'arm64'):
        raise ValueError('Supported targets: windows/linux/macos, x64/arm64')
    return ROOT/'bundle' if (system, arch) == ('windows', 'x64') else ROOT/f'bundle/{system}-{arch}'


def validate_binary_arch(path, system, arch):
    with Path(path).open('rb') as stream:
        header = stream.read(64)
        if system == 'windows' and header[:2] == b'MZ' and len(header) == 64:
            stream.seek(struct.unpack_from('<I', header, 0x3c)[0])
            pe = stream.read(6)
            if len(pe) != 6 or pe[:4] != b'PE\0\0':
                raise ValueError('Invalid PE header')
            machine = struct.unpack_from('<H', pe, 4)[0]
            expected = {'x64': 0x8664, 'arm64': 0xaa64}[arch]
        elif system == 'linux' and header[:6] == b'\x7fELF\x02\x01' and len(header) == 64:
            machine = struct.unpack_from('<H', header, 18)[0]
            expected = {'x64': 62, 'arm64': 183}[arch]
        elif system == 'macos' and header[:4] == b'\xcf\xfa\xed\xfe' and len(header) == 64:
            machine = struct.unpack_from('<I', header, 4)[0]
            expected = {'x64': 0x01000007, 'arm64': 0x0100000c}[arch]
        else:
            raise ValueError('Expected a native 64-bit '+system+' binary')
        if machine != expected:
            raise ValueError(f'Binary architecture does not match {system}/{arch}: {Path(path).name}')


def validate_version(version):
    number = r'(?:0|[1-9][0-9]*)'
    if not re.fullmatch(rf'{number}\.{number}\.{number}(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?', version):
        raise ValueError('Version must be SemVer with an optional prerelease suffix')
    base, separator, prerelease = version.partition('-')
    if any(int(p) > 65535 for p in base.split('.')) or (separator and any(
            p.isdigit() and len(p) > 1 and p.startswith('0') for p in prerelease.split('.'))):
        raise ValueError('Version components must fit in 16 bits and use no leading zeroes')
    return version


def numeric_version(version):
    return validate_version(version).partition('-')[0]+'.0'


def deb_version(version):
    # Debian must consider a development build older than its final release.
    return validate_version(version).replace('-', '~', 1)


def file_version(path):
    if os.name != 'nt':
        raise RuntimeError('PE version validation requires Windows')
    from ctypes import wintypes
    library = ctypes.WinDLL('version', use_last_error=True)
    library.GetFileVersionInfoSizeW.argtypes = [wintypes.LPCWSTR, ctypes.POINTER(wintypes.DWORD)]
    library.GetFileVersionInfoSizeW.restype = wintypes.DWORD
    library.GetFileVersionInfoW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p]
    library.VerQueryValueW.argtypes = [ctypes.c_void_p, wintypes.LPCWSTR, ctypes.POINTER(ctypes.c_void_p), ctypes.POINTER(wintypes.UINT)]
    handle = wintypes.DWORD()
    size = library.GetFileVersionInfoSizeW(str(path), ctypes.byref(handle))
    if not size:
        raise ctypes.WinError(ctypes.get_last_error())
    data = ctypes.create_string_buffer(size)
    if not library.GetFileVersionInfoW(str(path), 0, size, data):
        raise ctypes.WinError(ctypes.get_last_error())
    pointer, length = ctypes.c_void_p(), wintypes.UINT()
    if library.VerQueryValueW(data, r'\VarFileInfo\Translation', ctypes.byref(pointer), ctypes.byref(length)):
        translations = ctypes.cast(pointer, ctypes.POINTER(wintypes.WORD))
        pairs = [(translations[i], translations[i+1]) for i in range(0, length.value // 2, 2)]
        for language, codepage in pairs:
            field = f'\\StringFileInfo\\{language:04x}{codepage:04x}\\FileVersion'
            if library.VerQueryValueW(data, field, ctypes.byref(pointer), ctypes.byref(length)):
                return validate_version(ctypes.wstring_at(pointer, length.value).rstrip('\0'))
    if not library.VerQueryValueW(data, '\\', ctypes.byref(pointer), ctypes.byref(length)):
        raise ctypes.WinError(ctypes.get_last_error())
    words = ctypes.cast(pointer, ctypes.POINTER(wintypes.DWORD))
    return f'{words[2] >> 16}.{words[2] & 65535}.{words[3] >> 16}'


class SafeRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        redirected = super().redirect_request(req, fp, code, msg, headers, newurl)
        if redirected:
            origin = urllib.parse.urlparse(req.full_url)
            target = urllib.parse.urlparse(newurl)
            if (origin.scheme, origin.netloc) != (target.scheme, target.netloc):
                redirected.remove_header('Authorization')
        return redirected


def opener(proxy=''):
    return urllib.request.build_opener(urllib.request.ProxyHandler({'http': proxy, 'https': proxy} if proxy else {}), SafeRedirect())


def read_json(url, proxy=''):
    headers = {'User-Agent': 'Clash-of-Rust-build', 'Accept': 'application/vnd.github+json'}
    target = urllib.parse.urlparse(url)
    token = os.environ.get('GH_TOKEN') or os.environ.get('GITHUB_TOKEN')
    if token and target.scheme == 'https' and target.netloc == 'api.github.com':
        headers['Authorization'] = 'Bearer ' + token
    request = urllib.request.Request(url, headers=headers)
    with opener(proxy).open(request, timeout=30) as response:
        return json.load(response)


def write_json(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2)+'\n', encoding='utf-8')


def download(url, destination, proxy='', digest=None, *, digest_algorithm='sha256'):
    def matches(path):
        if digest_algorithm == 'sha256':
            return sha256(path) == digest
        with path.open('rb') as stream:
            return hashlib.file_digest(stream, digest_algorithm).hexdigest() == digest

    destination = Path(destination)
    destination.parent.mkdir(parents=True, exist_ok=True)
    if digest and destination.is_file() and matches(destination):
        return
    partial = destination.with_name(destination.name+'.partial')
    for attempt in range(3):
        try:
            headers = {'User-Agent': 'Clash-of-Rust-build'}
            if re.fullmatch(r'https://api\.github\.com/repos/[^/]+/[^/]+/releases/assets/\d+', url):
                headers['Accept'] = 'application/octet-stream'
                if token := os.environ.get('GH_TOKEN'):
                    headers['Authorization'] = 'Bearer ' + token
            request = urllib.request.Request(url, headers=headers)
            with opener(proxy).open(request, timeout=90) as response, partial.open('wb') as stream:
                shutil.copyfileobj(response, stream, length=1024*1024)
            if digest and not matches(partial):
                raise ValueError(digest_algorithm.upper() + ' mismatch: ' + destination.name)
            partial.replace(destination)
            return
        except Exception:
            partial.unlink(missing_ok=True)
            if attempt == 2:
                raise
            time.sleep(attempt+1)


def download_asset(asset, destination, proxy=''):
    digest = asset.get('digest', '')
    if not re.fullmatch(r'sha256:[a-fA-F0-9]{64}', digest):
        raise ValueError('Missing official SHA256: '+asset['name'])
    download(asset['browser_download_url'], destination, proxy, digest[7:].lower())


def extract_core(archive, core, system):
    """Unpack the single executable of a verified mihomo archive."""
    import gzip
    import zipfile
    temporary = core.with_name(core.name+'.partial')
    try:
        if system == 'windows':
            with zipfile.ZipFile(archive) as package:
                members = [i for i in package.infolist() if i.filename.rsplit('/',1)[-1].startswith('mihomo') and i.filename.endswith('.exe')]
                if len(members) != 1:
                    raise ValueError('Core archive must contain one executable')
                with package.open(members[0]) as source, temporary.open('wb') as output:
                    shutil.copyfileobj(source, output)
        else:
            with gzip.open(archive, 'rb') as source, temporary.open('wb') as output:
                shutil.copyfileobj(source, output)
            temporary.chmod(0o755)
        temporary.replace(core)
    finally:
        temporary.unlink(missing_ok=True)


def mihomo_go_version(path):
    text = Path(path).read_text(encoding='utf-8')
    if re.search(r'(?m)^\s*(?:replace\s+)?github\.com/metacubex/mihomo(?:\s+v\S+)?\s+=>', text):
        raise ValueError('Replaced mihomo module needs an explicit source notice')
    versions = re.findall(r'(?m)^\s*(?:require\s+)?github\.com/metacubex/mihomo\s+(v\S+)', text)
    if len(versions) != 1:
        raise ValueError('Expected exactly one mihomo Go module version')
    return versions[0]


def write_mihomo_notice(destination, version):
    if not isinstance(version, str) or not re.fullmatch(
            r'v\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?', version):
        raise ValueError('Invalid mihomo version in build inputs')
    pseudo = re.search(r'[.-]\d{14}-([0-9a-f]{12,40})(?:\+incompatible)?$', version)
    revision = pseudo.group(1) if pseudo else version.removesuffix('+incompatible')
    text = (ROOT/'resources/THIRD-PARTY-NOTICES.txt').read_text(encoding='utf-8')
    text, versions = re.subn(r'(?m)^Version: v\S+\. Distributed under GPL-3\.0\.$',
                             f'Version: {version}. Distributed under GPL-3.0.', text)
    text, sources = re.subn(r'(?m)^Corresponding source: https://github\.com/MetaCubeX/mihomo/tree/\S+$',
                            'Corresponding source: https://github.com/MetaCubeX/mihomo/tree/'
                            + urllib.parse.quote(revision, safe=''), text)
    if versions != 1 or sources != 1:
        raise ValueError('Expected one mihomo version and corresponding source notice')
    Path(destination).write_text(text, encoding='utf-8')


def copy_static(bundle):
    resources = bundle/'resources'
    resources.mkdir(parents=True, exist_ok=True)
    for name in RESOURCE_NAMES:
        shutil.copy2(ROOT/'resources'/name, resources/name)
    core = json.loads((resources/'core.json').read_text(encoding='utf-8'))
    write_mihomo_notice(resources/'THIRD-PARTY-NOTICES.txt', core.get('version'))
    shutil.copy2(ROOT/'LICENSE', bundle/'LICENSE')
    licenses = {'SourceHanSans-LICENSE.txt':'fonts/LICENSE.txt', 'NotoEmoji-LICENSE.txt':'fonts/LICENSE-NotoEmoji.txt', 'Unicode-LICENSE.txt':'countries/LICENSE-Unicode.txt'}
    for name, source in licenses.items():
        shutil.copy2(ROOT/'resources'/source, resources/name)
    ip = resources/'ip-check'
    ip.mkdir(exist_ok=True)
    for name in ('LICENSE', 'SOURCE.md'):
        shutil.copy2(ROOT/'resources/ip-check'/name, ip/name)


def validate_resources(resources, system):
    core = resources/('mihomo.exe' if system == 'windows' else 'mihomo')
    record = json.loads((resources/'core.json').read_text(encoding='utf-8'))
    if sha256(core) != record['exe_sha256']:
        raise ValueError('Core checksum mismatch')
    records = json.loads((resources/'geodata.json').read_text(encoding='utf-8'))['files']
    if len(records) != len(GEO_NAMES) or {r['name'] for r in records} != set(GEO_NAMES):
        raise ValueError('Geo manifest does not cover the four required databases')
    for record in records:
        path = resources/record['name']
        if path.stat().st_size != record['size'] or sha256(path) != record['sha256']:
            raise ValueError('Geo checksum mismatch: '+path.name)


def stage_resources(source, stage, system):
    validate_resources(source, system)
    destination = stage/'resources'
    destination.mkdir(parents=True)
    for name in (*GEO_NAMES, 'geodata.json', 'core.json', 'mihomo.exe' if system == 'windows' else 'mihomo'):
        shutil.copy2(source/name, destination/name)
    copy_static(stage)


def nsis(proxy=''):
    from build_inputs import approved, component
    destination = ROOT/'tools/nsis'
    receipt = destination/'tool.json'
    previous = json.loads(receipt.read_text()) if receipt.is_file() else {}
    compiler = destination/'current/makensis.exe'
    valid = compiler.is_file() and previous.get('compiler_sha256') == sha256(compiler)
    try:
        selected = component('nsis') or approved()['upstream']['nsis']
        if valid and previous.get('installer_sha256') == selected['sha256']:
            return compiler
        installer = ROOT/'tools/nsis-installer.exe'
        stage = ROOT/'tools/nsis-stage'
        try:
            download(selected['url'], installer, proxy, selected['sha256'])
            shutil.rmtree(stage, ignore_errors=True)
            subprocess.run([str(installer), '/S', '/D='+str(stage)], check=True, timeout=120)
            candidate = stage/'makensis.exe'
            if not candidate.is_file():
                raise FileNotFoundError('Verified NSIS installer did not install makensis.exe')
            record = {'version': selected['version'], 'installer_sha256': selected['sha256'],
                      'source': selected['url'], 'compiler_sha256': sha256(candidate)}
            shutil.rmtree(destination, ignore_errors=True)
            destination.mkdir(parents=True)
            stage.replace(destination/'current')
            write_json(receipt, record)
            return compiler
        finally:
            # Windows may still hold the self-extractor after its parent exits.
            # Cleanup must not discard a successfully installed, hashed tool.
            for attempt in range(3):
                try:
                    installer.unlink(missing_ok=True)
                    break
                except OSError:
                    if attempt == 2:
                        print('::warning::NSIS temporary download is still locked; runner cleanup will remove it.')
                    else:
                        time.sleep(0.5 * (attempt + 1))
            shutil.rmtree(stage, ignore_errors=True)
    except (OSError, ValueError, http.client.HTTPException, subprocess.SubprocessError):
        if not valid or not compiler.is_file() or sha256(compiler) != previous['compiler_sha256']:
            raise
        print('::warning::NSIS upstream unavailable; using the verified cached installer compiler.')
        return compiler


@contextlib.contextmanager
def staging_directory(name):
    # Only remove our newly-created, unique staging directory under this repo.
    import tempfile
    base = ROOT/'target/package-staging'
    base.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=name+'-', dir=base) as directory:
        yield Path(directory)
