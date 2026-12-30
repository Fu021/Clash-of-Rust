"""A pinned mihomo that is not the bundled one, for the native TUN checks.

The application downloads such versions itself. Tests use fixed official
archives instead, so a new upstream release never changes a CI result.
"""
import contextlib
import json
from pathlib import Path
import shutil
import tempfile

from build_support import ROOT, download, extract_core, host_arch, host_system, sha256

VERSION = 'v1.19.36'
ARCHIVES = {
    ('macos', 'x64'): ('mihomo-darwin-amd64-compatible-v1.19.36.gz',
        '36cd7990fe964a73fc17d0cfa7faf95e29e2d4cdfbd7c810bdb395f3e34c3f63'),
    ('macos', 'arm64'): ('mihomo-darwin-arm64-v1.19.36.gz',
        '49ef7ee8877093f645c1c3b233af7846411591fca2c02c95e9626ae558536acb'),
    ('linux', 'x64'): ('mihomo-linux-amd64-compatible-v1.19.36.gz',
        'fd5dffb1d8b3a9428fc63b42dc31c7620165cb46a76e0fe313eb1d41ef4d0f69'),
    ('linux', 'arm64'): ('mihomo-linux-arm64-v1.19.36.gz',
        '8ded8c0519e8c10cecdc0e41f1317e798c47947f7337c91a562600ab3ce60925'),
    ('windows', 'x64'): ('mihomo-windows-amd64-compatible-v1.19.36.zip',
        'db4f54de11ebc2e8dcfeb1fe5bee722a4cdcafe66c5f79fc652a55ad98911609'),
    ('windows', 'arm64'): ('mihomo-windows-arm64-v1.19.36.zip',
        '814bfafc43d5d5ddc51b7cf9d8c97f8a083a84b8ba9aab1a002d6ca4a69a96ed'),
}


def fetch(root=None):
    """Download and verify this platform's archive; an existing copy is reused."""
    name, digest = ARCHIVES[host_system(), host_arch()]
    archive = Path(root or ROOT)/'bin'/name
    download(f'https://github.com/MetaCubeX/mihomo/releases/download/{VERSION}/{name}',
             archive, digest=digest)
    return archive


@contextlib.contextmanager
def fixture():
    """Yield a directory laid out like one version in the application's data."""
    system = host_system()
    archive = fetch()
    temporary = Path(tempfile.mkdtemp(prefix='clash-downloaded-core-')).resolve()
    try:
        # The ordinary test user reads files prepared by the runner account.
        temporary.chmod(0o755)
        directory = temporary/VERSION
        directory.mkdir(mode=0o755)
        core = directory/('mihomo.exe' if system == 'windows' else 'mihomo')
        extract_core(archive, core, system)
        manifest = directory/'manifest.json'
        manifest.write_text(json.dumps({
            'tag': VERSION, 'version': VERSION.removeprefix('v'), 'asset': archive.name,
            'sha256': sha256(core), 'installed_at': 0}))
        manifest.chmod(0o644)
        if system == 'windows':
            from windows_ci import allow_ordinary_user_directory
            allow_ordinary_user_directory(temporary)
        yield directory
    finally:
        shutil.rmtree(temporary, ignore_errors=True)
        archive.unlink(missing_ok=True)


def identity(directory):
    """Arguments the privileged helpers verify before they accept a core."""
    directory = Path(directory)
    manifest = json.loads((directory/'manifest.json').read_text())
    core = next(path for path in directory.iterdir() if path.name in ('mihomo', 'mihomo.exe'))
    return core, manifest['sha256'], manifest['tag']


# Android has no official mihomo program that could replace the embedded library.
ANDROID_VERSION = 'v0.1.0-alpha.14'
ANDROID_ARCHIVE = ('oxidepath-0.1.0-alpha.14-android-x86_64.tar.gz',
    '1df0eb62e66eed47cf9ce506d7050bd917a0fb2c8eb23ba5f6b08b546bdcf7ed')


@contextlib.contextmanager
def android_fixture():
    """Yield the executable and manifest of the optional core for the x64 emulator."""
    import tarfile
    name, digest = ANDROID_ARCHIVE
    archive = ROOT/'bin'/name
    download(f'https://github.com/Fu021/Oxidepath/releases/download/{ANDROID_VERSION}/{name}',
             archive, digest=digest)
    temporary = Path(tempfile.mkdtemp(prefix='clash-downloaded-core-')).resolve()
    try:
        core = temporary/'oxidepath'
        with tarfile.open(archive) as package, \
                package.extractfile(name.removesuffix('.tar.gz')+'/oxidepath') as source, \
                core.open('wb') as output:
            shutil.copyfileobj(source, output)
        manifest = temporary/'manifest.json'
        manifest.write_text(json.dumps({
            'tag': ANDROID_VERSION, 'version': ANDROID_VERSION.removeprefix('v'), 'asset': name,
            'sha256': sha256(core), 'installed_at': 0}))
        yield core, manifest
    finally:
        shutil.rmtree(temporary, ignore_errors=True)
        archive.unlink(missing_ok=True)
