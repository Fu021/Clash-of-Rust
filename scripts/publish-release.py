"""Publish CI-verified candidate packages, with distribution-signed Android inputs.

The workflow and local CLI share the same CI, checksum and release checks.
Credentials stay in memory; Python 3.11+ and the standard library only.
"""
import argparse
import hashlib
import http.client
import io
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import zipfile

from build_support import ROOT, opener, sha256, validate_version, manifest_version
import compatibility
from linux_native_package import arch_filename, rpm_filename

CI_JOBS = {
    'windows-x64', 'windows-arm64', 'linux-x64', 'linux-arm64', 'macos-x64', 'macos-arm64',
}
CI_JOBS |= {'android-arm64', 'android-armv7', 'android-x64', 'Actions cache budget', 'Resolve build inputs'}
CI_JOBS.add('Website validation')
CI_JOBS.add('Prepare Android Maven dependencies')
PACKAGES = {
    'package-windows-x64': 'windows-x64-setup.exe',
    'package-windows-arm64': 'windows-arm64-setup.exe',
    'package-linux-x64': 'linux-amd64.deb',
    'package-linux-arm64': 'linux-arm64.deb',
    'package-macos-x64': 'macos-x64.dmg',
    'package-macos-arm64': 'macos-arm64.dmg',
    'package-android-arm64': 'android-arm64.apk',
    'package-android-armv7': 'android-armv7.apk',
    'package-android-x64': 'android-x64.apk',
}
DOWNLOAD_BUTTONS = (
    ('Windows', 'package-windows-x64', 'Setup', 'x64'),
    ('Windows', 'package-windows-arm64', 'Setup', 'ARM64'),
    ('Linux', 'package-linux-x64', 'DEB', 'x64'),
    ('Linux', 'package-linux-arm64', 'DEB', 'ARM64'),
    ('macOS', 'package-macos-arm64', 'DMG', 'Apple Silicon'),
    ('macOS', 'package-macos-x64', 'DMG', 'Intel x64'),
    ('Android', 'package-android-arm64', 'APK', 'ARM64'),
    ('Android', 'package-android-armv7', 'APK', 'ARMv7'),
    ('Android', 'package-android-x64', 'APK', 'x64'),
)
PACKAGE_JOBS = {name for name in PACKAGES if name.startswith('package-android-')}
UPDATE_METADATA_LIMIT = 2 * 1024 * 1024
UPDATE_METADATA_RESERVE = 64 * 1024
UPDATE_LATEST = '/releases/latest'
UPDATE_FIRST_PAGE = '/releases?per_page=10'


def git(*args):
    return subprocess.check_output(['git', *args], cwd=ROOT, text=True).strip()


def repository():
    remote = urllib.parse.urlparse(git('remote', 'get-url', 'origin'))
    if remote.scheme != 'https' or remote.netloc != 'github.com':
        raise ValueError('Expected an HTTPS github.com origin')
    repo = remote.path.strip('/').removesuffix('.git')
    if not re.fullmatch(r'[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+', repo):
        raise ValueError('Invalid repository path')
    if os.environ.get('GITHUB_REPOSITORY', repo).lower() != repo.lower():
        raise ValueError('Workflow repository does not match origin')
    return repo


def credential(repo):
    token = os.environ.get('GH_TOKEN') or os.environ.get('GITHUB_TOKEN')
    if token:
        return token
    result = subprocess.run(
        ['git', 'credential', 'fill'], cwd=ROOT,
        env=dict(os.environ, GIT_TERMINAL_PROMPT='0', GCM_INTERACTIVE='never'),
        input=f'protocol=https\nhost=github.com\npath={repo}.git\n\n',
        text=True, capture_output=True, timeout=45,
    )
    values = dict(line.split('=', 1) for line in result.stdout.splitlines() if '=' in line)
    if result.returncode or not values.get('password'):
        raise RuntimeError('Set GH_TOKEN/GITHUB_TOKEN or authenticate Git locally')
    return values['password']


class GitHub:
    def __init__(self, repo, token, proxy=''):
        self.repo = repo
        self.base = '/repos/' + repo
        self.token = token
        self.opener = opener(proxy)

    def __call__(self, path, method='GET', data=None, raw=False, public=False):
        url = 'https://api.github.com' + self.base + path if path.startswith('/') else path
        parsed = urllib.parse.urlparse(url)
        if parsed.scheme != 'https' or parsed.netloc not in ('api.github.com', 'uploads.github.com'):
            raise ValueError('Refusing authenticated request outside GitHub')
        if method == 'GET' and not (raw or public) and parsed.netloc == 'api.github.com':
            # Publication checks need the current job/branch state. An API
            # edge can retain an in-progress jobs snapshot after the run has
            # completed; never reuse that snapshot for a later validation.
            query = urllib.parse.parse_qsl(parsed.query, keep_blank_values=True)
            query.append(('_cor_fresh', str(time.time_ns())))
            url = urllib.parse.urlunparse(parsed._replace(query=urllib.parse.urlencode(query)))
        binary = isinstance(data, bytes)
        if isinstance(data, dict):
            data = json.dumps(data, ensure_ascii=False).encode('utf-8')
        headers = {
            'Accept': 'application/vnd.github+json',
            'User-Agent': 'Clash-of-Rust-release',
            'Content-Type': 'application/octet-stream' if binary else 'application/json',
        }
        if public:
            headers['Cache-Control'] = 'no-cache'
        else:
            headers['Authorization'] = 'Bearer ' + self.token
            headers['X-GitHub-Api-Version'] = '2026-03-10'
        request = urllib.request.Request(url, data=data, method=method, headers=headers)
        # GET requests may fail during DNS resolution or an artifact redirect.
        # Do not replay release creation/uploads when the outcome is unknown.
        attempts = 3 if method == 'GET' else 1
        for attempt in range(attempts):
            try:
                with self.opener.open(request, timeout=12 if public else 180) as response:
                    if public:
                        require(response.status == 200, f'Incomplete update metadata response for {path}')
                        require(response.headers.get('Content-Range') is None,
                                f'Incomplete update metadata response for {path}')
                        body = response.read(UPDATE_METADATA_LIMIT + 1)
                        length = response.headers.get('Content-Length')
                        if length is not None and len(body) <= UPDATE_METADATA_LIMIT:
                            require(length.isascii() and length.isdecimal() and int(length) == len(body),
                                    f'Incomplete update metadata response for {path}')
                        return body
                    body = response.read()
                    return body if raw else json.loads(body) if body else None
            except (OSError, http.client.IncompleteRead) as error:
                retryable = not isinstance(error, urllib.error.HTTPError) or error.code in (408, 429, 500, 502, 503, 504)
                if not retryable or attempt + 1 == attempts:
                    raise
                print(f'GitHub GET temporarily unavailable; retrying ({attempt+2}/{attempts}).', flush=True)
                time.sleep(attempt + 1)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def workflow_jobs(client, run, required=None):
    attempt = run.get('run_attempt', 1)
    require(type(attempt) is int and 1 <= attempt <= 100, 'Invalid workflow attempt number')
    latest = {}
    # The generic latest-jobs index can omit completed jobs. Read each
    # attempt directly; a partial rerun replaces only the jobs it executed.
    for number in range(attempt, 0, -1):
        current = {}
        total = None
        for page in range(1, 101):
            result = client(f"/actions/runs/{run['id']}/attempts/{number}/jobs?per_page=100&page={page}")
            jobs = result['jobs']
            count = result.get('total_count')
            if count is not None:
                require(total is None or total == count, 'Workflow job count changed during validation')
                total = count
            for job in jobs:
                require(job['name'] not in current, 'Duplicate workflow job in one attempt')
                current[job['name']] = job
            if len(jobs) < 100:
                break
        else:
            raise ValueError('Too many workflow job pages')
        require(total is None or len(current) == total, 'Workflow attempt job list is incomplete')
        for name, job in current.items():
            latest.setdefault(name, job)
        if required is not None and required <= latest.keys():
            break
    return list(latest.values())


def verified_run(client, commit, run_id=None, check_only=False, prerelease=False):
    require(not (check_only and prerelease), 'Choose either test-only packaging or prerelease publishing')
    require(not prerelease or run_id is not None, 'Prerelease publishing requires an explicit successful CI run ID')
    if run_id is None:
        query = urllib.parse.urlencode({'head_sha': commit, 'event': 'push', 'branch': 'main', 'per_page': 20})
        runs = client('/actions/workflows/ci.yml/runs?' + query)['workflow_runs']
        require(bool(runs), 'No main-branch CI found for the checked-out commit')
        run_id = runs[0]['id']
    run = client(f'/actions/runs/{run_id}')
    require(run['path'].split('@', 1)[0] == '.github/workflows/ci.yml', 'Selected run is not the build CI')
    main_ci = run['event'] == 'push' and run['head_branch'] == 'main'
    manual_check_ci = check_only and run['event'] == 'workflow_dispatch' and run['head_branch'] == 'main'
    require(main_ci or manual_check_ci or ((check_only or prerelease) and run['event'] == 'pull_request'),
            'Release requires main-branch push CI; manual main CI requires test-only mode; branch PR CI requires test-only or explicit prerelease mode')
    require(run['head_repository']['full_name'].lower() == client.repo.lower(), 'CI repository mismatch')
    require(run['head_sha'] == commit, 'CI commit differs from the checked-out commit')
    require(run['status'] == 'completed' and run['conclusion'] == 'success', 'CI has not completed successfully')
    branch = 'main' if main_ci else run['head_branch']
    require(client('/branches/' + urllib.parse.quote(branch, safe=''))['commit']['sha'] == commit,
            'Source branch has changed; select its current successful CI')
    jobs = [job for job in workflow_jobs(client, run, CI_JOBS)
            if job['name'] in CI_JOBS or job['conclusion'] != 'skipped']
    require(len(jobs) == len(CI_JOBS) and {j['name'] for j in jobs} == CI_JOBS,
            'CI does not cover all required desktop platforms and Android ABIs')
    require(all(j['status'] == 'completed' and j['conclusion'] == 'success' for j in jobs), 'A required CI job did not pass')
    return run


def release_metadata(commit, tag=None, notes_path=None, check_only=False, prerelease=False):
    require(bool(re.fullmatch(r'[0-9a-f]{40}', commit)), 'Invalid release commit')
    version = validate_version(manifest_version(git('show', commit + ':Cargo.toml')))
    require(not prerelease or '-' in version.split('+', 1)[0],
            'Prerelease publishing requires a SemVer prerelease version in Cargo.toml')
    expected_tag = 'v' + version
    require(tag is None or tag == expected_tag, 'Release tag differs from the tested Cargo version')
    if check_only:
        require(notes_path is None, 'Release notes are not used by test-only packaging')
        return version, expected_tag, ''
    # Read release notes from the tested Git tree, not uncommitted local files.
    notes = subprocess.check_output(['git', 'show', f'{commit}:docs/releases/{version}.md'], cwd=ROOT, text=True)
    if notes_path:
        require(notes_path.read_text(encoding='utf-8') == notes, 'Release notes differ from the tested commit')
    return version, expected_tag, notes


def release_notes_with_downloads(notes, repo, version, tag, *, commit, rpm_arches=(), include_arch=False):
    require(bool(re.fullmatch(r'[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+', repo)), 'Invalid repository path')
    require(validate_version(version) == version and tag == 'v' + version, 'Invalid release identity')
    require(bool(re.fullmatch(r'[a-f0-9]{40}', commit)), 'Invalid release commit')
    require({item[1] for item in DOWNLOAD_BUTTONS} == set(PACKAGES)
            and len(DOWNLOAD_BUTTONS) == len(PACKAGES), 'Download buttons do not match packages')
    rows = {}
    release_tag = urllib.parse.quote(tag, safe='')
    badge_base = f'https://raw.githubusercontent.com/{repo}/{commit}/docs/releases/badges'
    buttons = (*DOWNLOAD_BUTTONS,
               *(('Linux', f'linux-rpm-{arch}', 'RPM', {'x64': 'x64', 'arm64': 'ARM64'}[arch])
                 for arch in rpm_arches))
    if include_arch:
        buttons += (('Linux', 'linux-arch-x64', 'Arch pkg', 'x64'),)
    for system, key, kind, architecture in buttons:
        if key == 'linux-arch-x64':
            name = arch_filename(version)
        elif kind == 'RPM':
            name = rpm_filename(version, key.removeprefix('linux-rpm-'))
        else:
            name = f'Clash-of-Rust-{version}-{PACKAGES[key]}'
        asset = urllib.parse.quote(name, safe='')
        download = f'https://github.com/{repo}/releases/download/{release_tag}/{asset}'
        badge = f"{badge_base}/{key.removeprefix('package-')}.svg"
        count = (f'https://img.shields.io/github/downloads/{repo}/{release_tag}/{asset}'
                 '?label=downloads&displayAssetName=false')
        text = f'[![{system} {kind} {architecture}]({badge})]({download})'
        text += f' [![{system} {architecture} downloads]({count})]({download})'
        if system == 'Android' and architecture == 'ARM64':
            text += ' （多数手机和平板）'
        rows.setdefault(system, []).append(text)
    table = ['## 下载', '', '| 平台 | 安装包与下载次数 |', '| --- | --- |']
    table.extend(f"| {system} | {'<br>'.join(buttons)} |" for system, buttons in rows.items())
    heading, separator, details = notes.rstrip().partition('\n\n')
    result = heading + '\n\n' + '\n'.join(table)
    if separator:
        result += '\n\n' + details
    return result + '\n'


def filenames(version, *, rpm_arches=(), include_arch=False):
    names = {f'Clash-of-Rust-{version}-{suffix}' for suffix in PACKAGES.values()}
    names.update(rpm_filename(version, arch) for arch in rpm_arches)
    if include_arch:
        names.add(arch_filename(version))
    return names | {name + '.sha256' for name in names}


def validate_files(paths, version, *, rpm_arches=(), include_arch=False):
    files = {p.name: p for p in paths}
    require(len(files) == len(paths) and set(files) == filenames(
        version, rpm_arches=rpm_arches, include_arch=include_arch),
            'Expected the complete installer/APK and checksum set')
    for name, path in files.items():
        require(path.is_file() and not path.is_symlink(), 'Release asset must be a regular file: ' + name)
        if name.endswith('.sha256'):
            fields = path.read_text(encoding='ascii').strip().split(maxsplit=1)
            require(bool(fields) and bool(re.fullmatch(r'[0-9a-fA-F]{64}', fields[0])), 'Invalid checksum file: ' + name)
            target = name.removesuffix('.sha256')
            require(len(fields) == 1 or fields[1].lstrip('*') == target, 'Checksum filename mismatch: ' + name)
            require(fields[0].lower() == sha256(files[target]), 'Installer checksum mismatch: ' + target)
    return files


def build_artifacts(client, run_id):
    from workflow_artifacts import BUILD_NAMES, current_ci_artifacts
    artifacts = client(f'/actions/runs/{run_id}/artifacts?per_page=100')['artifacts']
    artifacts = current_ci_artifacts(client, client(f'/actions/runs/{run_id}'), artifacts)
    builds = [a for a in artifacts if a['name'].startswith('build-')]
    require(len(builds) == len(BUILD_NAMES) and {a['name'] for a in builds} == BUILD_NAMES,
            'CI native build artifacts are incomplete or duplicated')
    require(all(not a['expired'] for a in builds), 'CI native build artifact expired')
    return {a['name']: {key: a[key] for key in ('id', 'name', 'digest')} for a in builds}


def verified_package_run(client, run_id, commit, check_only=False, prerelease=False, source_branch=None):
    run = client(f'/actions/runs/{run_id}')
    require(run['path'].split('@', 1)[0] == '.github/workflows/release.yml'
            and run['event'] == 'workflow_dispatch' and (run['head_branch'] == 'main' or check_only or prerelease),
            'Packages must come from the manual release workflow; branch packages require test-only or prerelease mode')
    require(source_branch is None or run['head_branch'] == source_branch,
            'Package workflow branch differs from the selected CI')
    require(run['head_sha'] == commit and run['head_repository']['full_name'].lower() == client.repo.lower(),
            'Package workflow source differs from the selected CI')
    expected = {'Resolve verified CI'} if check_only else PACKAGE_JOBS | {'Resolve verified CI'}
    jobs = workflow_jobs(client, run, expected)
    required = [job for job in jobs if job['name'] in expected]
    require(len(required) == len(expected) and {j['name'] for j in required} == expected,
            'Release workflow does not cover CI resolution and required signed Android tests')
    require(all(j['status'] == 'completed' and j['conclusion'] == 'success' for j in required),
            'A package or installed-program test did not pass')
    # When called by the final job this workflow is still in progress. Outside
    # that job only a completely successful package workflow is accepted.
    active = os.environ.get('GITHUB_RUN_ID') == str(run_id)
    require(active or (run['status'] == 'completed' and run['conclusion'] == 'success'),
            'Package workflow has not completed successfully')
    return run


def candidate_artifacts(client, run_id):
    from workflow_artifacts import current_ci_artifacts
    artifacts = client(f'/actions/runs/{run_id}/artifacts?per_page=100')['artifacts']
    artifacts = current_ci_artifacts(client, client(f'/actions/runs/{run_id}'), artifacts)
    packages = [artifact for artifact in artifacts if artifact['name'].startswith('package-')]
    require(len(packages) == len(PACKAGES) and {artifact['name'] for artifact in packages} == set(PACKAGES),
            'CI candidate packages are incomplete or duplicated')
    require(all(not artifact['expired'] for artifact in packages), 'CI candidate package expired')
    return packages


def download_release_rpm(client, ci_run_id, commit, version, directory, arch):
    from workflow_artifacts import current_ci_artifacts

    run = client(f'/actions/runs/{ci_run_id}')
    artifacts = client(f'/actions/runs/{ci_run_id}/artifacts?per_page=100')['artifacts']
    matches = [item for item in current_ci_artifacts(client, run, artifacts) if item['name'] == f'linux-rpm-{arch}']
    require(len(matches) == 1 and matches[0].get('expired') is False, 'Missing or expired CI RPM')
    artifact = matches[0]
    source = artifact.get('workflow_run', {})
    require(source.get('id') == ci_run_id and source.get('head_sha') == commit,
            'RPM artifact source differs from the selected CI')
    payload = client(f"/actions/artifacts/{artifact['id']}/zip", raw=True)
    require(artifact.get('digest') == 'sha256:' + hashlib.sha256(payload).hexdigest(),
            'RPM artifact archive checksum mismatch')
    name = rpm_filename(version, arch)
    with zipfile.ZipFile(io.BytesIO(payload)) as zipped:
        entries = zipped.infolist()
        require(len(entries) == 2 and {entry.filename for entry in entries} == {name, 'rpm-receipt.json'}
                and all(not entry.is_dir() and entry.file_size <= 512*1024*1024 for entry in entries),
                'Unexpected RPM artifact contents')
        receipt = json.loads(zipped.read('rpm-receipt.json'))
        data = zipped.read(name)
    digest = hashlib.sha256(data).hexdigest()
    deb = directory/f'Clash-of-Rust-{version}-{PACKAGES[f"package-linux-{arch}"]}'
    require(receipt == {'schema': 1, 'commit': commit, 'ci_run_id': ci_run_id,
                        'source_sha256': sha256(deb), 'package': name, 'sha256': digest},
            'RPM receipt differs from the selected CI build')
    for filename, contents in ((name, data), (name+'.sha256', (digest+'\n').encode('ascii'))):
        path = directory/filename
        require(not path.is_symlink(), 'Output path is a symbolic link')
        if path.exists():
            require(path.is_file() and path.read_bytes() == contents, 'Existing output differs from verified RPM')
        else:
            path.write_bytes(contents)


def download_release_arch(client, artifact, ci_run_id, commit, version, directory):
    limit = compatibility.ARCH_PACKAGE_LIMIT
    archive = client(f"/actions/artifacts/{artifact['id']}/zip", raw=True)
    require(len(archive) <= limit + 128 * 1024
            and artifact['digest'] == 'sha256:' + hashlib.sha256(archive).hexdigest(),
            'Arch artifact archive checksum mismatch')
    name = arch_filename(version)
    with zipfile.ZipFile(io.BytesIO(archive)) as zipped:
        entries = zipped.infolist()
        require(len(entries) == 2 and {entry.filename for entry in entries} == {name, 'arch-receipt.json'}
                and 0 < zipped.getinfo(name).file_size <= limit
                and 0 < zipped.getinfo('arch-receipt.json').file_size <= 16 * 1024,
                'Unexpected Arch artifact contents')
        receipt = json.loads(zipped.read('arch-receipt.json'))
        data = zipped.read(name)
    digest = hashlib.sha256(data).hexdigest()
    deb = directory/f'Clash-of-Rust-{version}-{PACKAGES["package-linux-x64"]}'
    require(receipt == {'schema': 1, 'commit': commit, 'ci_run_id': ci_run_id,
                        'source_sha256': sha256(deb), 'package': name, 'sha256': digest},
            'Arch receipt differs from the selected CI build')
    for filename, contents in ((name, data), (name+'.sha256', (digest+'\n').encode('ascii'))):
        path = directory/filename
        require(not path.is_symlink(), 'Output path is a symbolic link')
        if path.exists():
            require(path.is_file() and path.read_bytes() == contents, 'Existing output differs from verified Arch package')
        else:
            path.write_bytes(contents)


def download_package_files(client, run_id, ci_run_id, commit, version, directory, check_only=False, *,
                           rpm_arches=(), arch_package=None):
    builds = build_artifacts(client, ci_run_id)
    candidates = candidate_artifacts(client, ci_run_id)
    if check_only:
        packages = candidates
    else:
        require(run_id != ci_run_id, 'Distribution signatures require a separate release run')
        artifacts = client(f'/actions/runs/{run_id}/artifacts?per_page=100')['artifacts']
        signed = [artifact for artifact in artifacts if artifact['name'].startswith('package-')]
        require(len(signed) == len(PACKAGE_JOBS) and {artifact['name'] for artifact in signed} == PACKAGE_JOBS,
                'Distribution-signed Android packages are incomplete or duplicated')
        packages = [artifact for artifact in candidates if artifact['name'] not in PACKAGE_JOBS] + signed
    directory.mkdir(parents=True, exist_ok=True)
    include_arch = arch_package is not None
    require({p.name for p in directory.iterdir()} <= filenames(
        version, rpm_arches=rpm_arches, include_arch=include_arch),
            'Output directory contains unexpected files')
    for artifact in packages:
        require(not artifact['expired'], 'Release artifact expired: ' + artifact['name'])
        archive = client(f"/actions/artifacts/{artifact['id']}/zip", raw=True)
        require(artifact.get('digest') == 'sha256:' + hashlib.sha256(archive).hexdigest(), 'Package archive checksum mismatch')
        name = f"Clash-of-Rust-{version}-{PACKAGES[artifact['name']]}"
        with zipfile.ZipFile(io.BytesIO(archive)) as zipped:
            entries = zipped.infolist()
            require(len(entries) == 3 and {e.filename for e in entries} == {name, name + '.sha256', 'package-receipt.json'},
                    'Unexpected files inside package artifact')
            receipt = json.loads(zipped.read('package-receipt.json'))
            system, arch = artifact['name'].removeprefix('package-').split('-')
            require((receipt.get('schema'), receipt.get('commit'), receipt.get('version'),
                     receipt.get('ci_run_id'), receipt.get('system'), receipt.get('arch'),
                     receipt.get('package'), receipt.get('tests_passed')) ==
                    (1, commit, version, ci_run_id, system, arch, name, True), 'Package receipt mismatch')
            require(receipt.get('build_artifact') == builds[f'build-{system}-{arch}'],
                    'Package was not produced from the selected CI build artifact')
            if system == 'android':
                require(receipt.get('distribution_signed') is (not check_only),
                        'Android signing evidence differs from the selected publishing mode')
            require(receipt.get('sha256') == hashlib.sha256(zipped.read(name)).hexdigest(),
                    'Package differs from the tested package receipt')
            for filename in (name, name + '.sha256'):
                destination = directory / filename
                require(not destination.is_symlink(), 'Output path is a symbolic link')
                data = zipped.read(filename)
                if destination.exists():
                    require(destination.is_file() and destination.read_bytes() == data, 'Existing output differs from release tests: ' + filename)
                else:
                    destination.write_bytes(data)
    for arch in rpm_arches:
        download_release_rpm(client, ci_run_id, commit, version, directory, arch)
    if include_arch:
        download_release_arch(client, arch_package, ci_run_id, commit, version, directory)
    return validate_files(list(directory.iterdir()), version, rpm_arches=rpm_arches, include_arch=include_arch)


def find_release(client, tag):
    for page in range(1, 101):
        releases = client(f'/releases?per_page=100&page={page}')
        found = next((r for r in releases if r['tag_name'] == tag), None)
        if found is not None or len(releases) < 100:
            return found
    raise ValueError('Too many release pages')


def verify_tag(client, tag, commit, allow_missing=False):
    try:
        obj = client('/git/ref/tags/' + tag)['object']
    except urllib.error.HTTPError as error:
        if error.code == 404 and allow_missing:
            return
        raise
    for _ in range(8):
        if obj['type'] != 'tag':
            break
        obj = client('/git/tags/' + obj['sha'])['object']
    require(obj['type'] == 'commit' and obj['sha'] == commit, 'Existing version tag points to a different commit')


def verify_release(release, tag, notes, files):
    preview = '-' in tag.removeprefix('v')
    require(release['tag_name'] == tag and release['body'] == notes and release['prerelease'] == preview, 'Release metadata mismatch')
    assets = release['assets']
    require(len(assets) == len(files) and {a['name'] for a in assets} == set(files), 'Release attachment list differs from tested packages')
    for asset in assets:
        path = files[asset['name']]
        require(asset['state'] == 'uploaded' and asset['size'] == path.stat().st_size
                and asset.get('digest') == 'sha256:' + sha256(path), 'Uploaded asset mismatch: ' + asset['name'])


def verify_update_capacity(client, draft, preview):
    latest = client(UPDATE_LATEST, public=True)
    first_page = client(UPDATE_FIRST_PAGE, public=True)
    public_release_size = len(json.dumps(draft)) + UPDATE_METADATA_RESERVE
    endpoints = (
        (UPDATE_LATEST, len(latest), len(latest) if preview else public_release_size),
        (UPDATE_FIRST_PAGE, len(first_page), len(first_page) + public_release_size + 2),
    )
    for path, current_size, projected in endpoints:
        observed = f'at least {current_size}' if current_size > UPDATE_METADATA_LIMIT else str(current_size)
        remaining = UPDATE_METADATA_LIMIT - max(current_size, projected)
        print(f'Update metadata {path}: current {observed} bytes, projected {projected} bytes, '
              f'headroom {remaining} bytes ({UPDATE_METADATA_LIMIT} byte limit)', flush=True)
    require(
        all(max(current, projected) <= UPDATE_METADATA_LIMIT for _, current, projected in endpoints),
        'Update metadata would exceed 2 MiB; leaving the draft unpublished for maintainer review',
    )
    require(isinstance(json.loads(latest), dict) and isinstance(json.loads(first_page), list),
            'Invalid public update metadata response; leaving the draft unpublished')


def publish(client, commit, tag, notes, files, source_branch='main', prerelease=False):
    preview = '-' in tag.removeprefix('v')
    require(not prerelease or preview, 'Prerelease publishing requires a prerelease tag')
    require(source_branch == 'main' or (prerelease and preview),
            'Publishing from a branch requires explicit prerelease mode')
    release = find_release(client, tag)
    require(release is None or release['draft'], 'Release is already published; refusing to replace it')
    verify_tag(client, tag, commit, allow_missing=True)
    if release:
        require(release['target_commitish'] == commit, 'Existing draft targets a different commit')
        require({a['name'] for a in release['assets']} <= set(files), 'Draft contains unexpected attachments')
    payload = {'tag_name': tag, 'target_commitish': commit, 'name': 'Clash of Rust ' + tag.removeprefix('v'),
               'body': notes, 'draft': True, 'prerelease': preview, 'make_latest': 'false'}
    # GitHub enforces contents:write here for both personal and Actions tokens.
    # Installation tokens need not expose the personal-token permissions.push field.
    release = client('/releases' + (f"/{release['id']}" if release else ''), 'PATCH' if release else 'POST', payload)
    upload = release['upload_url'].split('{', 1)[0]
    existing = {a['name']: a for a in release['assets']}
    for name, path in sorted(files.items()):
        asset = existing.get(name)
        if asset is not None and asset['state'] == 'starter' and asset['size'] == 0:
            client(f"/releases/assets/{asset['id']}", 'DELETE')
            asset = None
        if asset is None:
            print('Uploading:', name, flush=True)
            asset = client(upload + '?' + urllib.parse.urlencode({'name': name}), 'POST', path.read_bytes())
        require(asset['state'] == 'uploaded' and asset['size'] == path.stat().st_size
                and asset.get('digest') == 'sha256:' + sha256(path), 'Uploaded asset mismatch: ' + name)
    draft = client(f"/releases/{release['id']}")
    require(draft['draft'], 'Release changed while uploading')
    verify_release(draft, tag, notes, files)
    verify_update_capacity(client, draft, preview)
    require(client('/branches/' + urllib.parse.quote(source_branch, safe=''))['commit']['sha'] == commit,
            'Source branch changed while uploading; leaving draft unpublished')
    verify_tag(client, tag, commit, allow_missing=True)
    client(f"/releases/{release['id']}", 'PATCH', {'draft': False, 'prerelease': preview, 'make_latest': 'false' if preview else 'true'})
    published = client('/releases/tags/' + tag)
    require(not published['draft'], 'Release is still a draft')
    verify_release(published, tag, notes, files)
    verify_tag(client, tag, commit)
    print('Published and verified:', published['html_url'])
    return published['html_url']


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--run-id', type=int, help='Successful CI run; manual main CI requires --check; PR CI requires --check or --prerelease')
    parser.add_argument('--check', action='store_true', help='Verify the complete packaging/tests run without publishing')
    parser.add_argument('--prerelease', action='store_true', help='Explicitly publish a prerelease, including from same-repository PR branches')
    parser.add_argument('--resolve', action='store_true', help='Verify CI and emit immutable source/run metadata for packaging')
    parser.add_argument('--linux-scope', default='supported',
                        help='Supported distributions or comma-separated Linux suites for this release')
    parser.add_argument('--package-run-id', type=int, help='Successful packaging run; defaults to the current Actions run')
    parser.add_argument('--proxy', default='')
    parser.add_argument('--tag', help='Optional confirmation of the tested Cargo version tag')
    parser.add_argument('--notes', type=Path, help='Optional local copy; must match committed release notes')
    parser.add_argument('--asset', action='append', type=Path, default=[], help='Optional local files; must match CI assets')
    parser.add_argument('--output-dir', type=Path, help='Directory for downloaded CI installers')
    args = parser.parse_args()
    require(not (args.check and args.prerelease), 'Choose either test-only packaging or prerelease publishing')
    suites = compatibility.release_suites(args.linux_scope)
    rpm_arches = compatibility.rpm_architectures(suites)
    repo = repository()
    client = GitHub(repo, credential(repo), args.proxy)
    commit = git('rev-parse', 'HEAD')
    run = verified_run(client, commit, args.run_id, check_only=args.check, prerelease=args.prerelease)
    arch_package = None
    for suite in suites:
        receipt = compatibility.verified_suite(client, run, suite)
        if suite == 'arch':
            arch_package = receipt['arch_package']
        print(f'Verified {suite} compatibility: run {receipt["run_id"]}')
    version, tag, notes = release_metadata(commit, args.tag, args.notes, check_only=args.check, prerelease=args.prerelease)
    if args.resolve:
        build_artifacts(client, run['id'])
        candidate_artifacts(client, run['id'])
        if os.environ.get('GITHUB_OUTPUT'):
            with Path(os.environ['GITHUB_OUTPUT']).open('a', encoding='utf-8') as output:
                output.write(f"commit={commit}\nci_run_id={run['id']}\nversion={version}\n")
        print('Verified CI source:', commit, 'run:', run['id'], 'version:', version)
        return
    package_run_id = args.package_run_id or int(os.environ.get('GITHUB_RUN_ID', '0'))
    require(package_run_id > 0, 'Specify --package-run-id for the verified package workflow')
    verified_package_run(client, package_run_id, commit, check_only=args.check,
                         prerelease=args.prerelease, source_branch=run['head_branch'])
    directory = args.output_dir or ROOT / f"dist/release-{version}-run-{package_run_id}"
    files = download_package_files(client, package_run_id, run['id'], commit, version, directory,
                                   check_only=args.check, rpm_arches=rpm_arches, arch_package=arch_package)
    if args.asset:
        local = validate_files(args.asset, version, rpm_arches=rpm_arches, include_arch=arch_package is not None)
        require(all(sha256(local[name]) == sha256(path) for name, path in files.items()), 'Local assets differ from selected CI')
    print('Verified CI:', run['html_url'])
    print(f'Verified version and all {len(files)} attachments:', tag)
    if args.check:
        print('Check complete; no release changes made')
        return
    notes = release_notes_with_downloads(notes, repo, version, tag, commit=commit, rpm_arches=rpm_arches,
                                         include_arch=arch_package is not None)
    url = publish(client, commit, tag, notes, files, source_branch=run['head_branch'], prerelease=args.prerelease)
    if os.environ.get('GITHUB_STEP_SUMMARY'):
        with Path(os.environ['GITHUB_STEP_SUMMARY']).open('a', encoding='utf-8') as summary:
            summary.write(f'[Published {tag}]({url}) — {len(files)//2} packages and their SHA256 files verified.\n')


if __name__ == '__main__':
    try:
        main()
    except urllib.error.HTTPError as error:
        print(f'GitHub request failed (HTTP {error.code}); credentials were not printed', file=sys.stderr)
        sys.exit(1)
    except Exception as error:
        print(str(error), file=sys.stderr)
        sys.exit(1)
