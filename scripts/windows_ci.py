"""Windows CI, installed-package checks and Defender verification on Actions."""
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time
import zlib
from build_support import ROOT, file_version, host_arch, run, sha256, validate_resources, write_json


def allow_ordinary_user_directory(path, permissions='M'):
    """Share only a test-owned fixture with the runner's unelevated token."""
    import csv
    identity = subprocess.check_output(['whoami', '/user', '/fo', 'csv', '/nh'], text=True)
    sid = next(csv.reader(identity.splitlines()))[-1]
    if not sid.startswith('S-1-'):
        raise RuntimeError('Cannot identify the Windows fixture owner')
    subprocess.run(['icacls', str(path), '/grant', f'*{sid}:(OI)(CI){permissions}', '/Q'],
                   check=True, capture_output=True)


def wait_unelevated_ready(kernel, process, ready, timeout=240):
    """Allow the native suite its full budget, but fail when its owner exits."""
    deadline = time.monotonic() + timeout
    while not ready.is_file():
        state = kernel.WaitForSingleObject(process, 0)
        if state == 0:
            raise RuntimeError('Ordinary TUN crash fixture exited before becoming ready')
        if state != 258:  # WAIT_TIMEOUT means the ordinary process is still running.
            raise RuntimeError(f'Cannot inspect ordinary TUN crash fixture: wait status {state}')
        if time.monotonic() >= deadline:
            raise TimeoutError('Ordinary TUN crash fixture did not become ready')
        time.sleep(0.1)


def run_unelevated(command, env, timeout=240, on_start=None, expected_code=0):
    """Run native checks with an actual medium-integrity, non-admin token."""
    import ctypes as c
    from ctypes import wintypes as w
    import contextlib
    kernel = c.WinDLL('kernel32', use_last_error=True)
    advapi = c.WinDLL('advapi32', use_last_error=True)
    class SID_ATTRIBUTES(c.Structure):
        _fields_ = [('sid', w.LPVOID), ('attributes', w.DWORD)]
    class STARTUP(c.Structure):
        _fields_ = [('cb', w.DWORD), ('reserved', w.LPWSTR), ('desktop', w.LPWSTR),
                    ('title', w.LPWSTR), ('x', w.DWORD), ('y', w.DWORD), ('cx', w.DWORD),
                    ('cy', w.DWORD), ('chars_x', w.DWORD), ('chars_y', w.DWORD),
                    ('fill', w.DWORD), ('flags', w.DWORD), ('show', w.WORD),
                    ('reserved_count', w.WORD), ('reserved_bytes', c.POINTER(w.BYTE)),
                    ('stdin', w.HANDLE), ('stdout', w.HANDLE), ('stderr', w.HANDLE)]
    class PROCESS(c.Structure):
        _fields_ = [('process', w.HANDLE), ('thread', w.HANDLE), ('pid', w.DWORD), ('tid', w.DWORD)]
    kernel.GetCurrentProcess.restype = w.HANDLE
    kernel.GetStdHandle.argtypes = [w.DWORD]
    kernel.GetStdHandle.restype = w.HANDLE
    kernel.CloseHandle.argtypes = [w.HANDLE]
    kernel.WaitForSingleObject.argtypes = [w.HANDLE, w.DWORD]
    kernel.GetExitCodeProcess.argtypes = [w.HANDLE, c.POINTER(w.DWORD)]
    kernel.TerminateProcess.argtypes = [w.HANDLE, w.UINT]
    kernel.SetErrorMode.argtypes = [w.UINT]
    kernel.SetErrorMode.restype = w.UINT
    kernel.LocalFree.argtypes = [w.LPVOID]
    advapi.OpenProcessToken.argtypes = [w.HANDLE, w.DWORD, c.POINTER(w.HANDLE)]
    advapi.GetTokenInformation.argtypes = [w.HANDLE, c.c_int, w.LPVOID, w.DWORD, c.POINTER(w.DWORD)]
    advapi.DuplicateTokenEx.argtypes = [w.HANDLE, w.DWORD, w.LPVOID, c.c_int, c.c_int, c.POINTER(w.HANDLE)]
    advapi.CreateRestrictedToken.argtypes = [w.HANDLE, w.DWORD, w.DWORD, c.POINTER(SID_ATTRIBUTES), w.DWORD, w.LPVOID, w.DWORD, w.LPVOID, c.POINTER(w.HANDLE)]
    advapi.ConvertStringSidToSidW.argtypes = [w.LPCWSTR, c.POINTER(w.LPVOID)]
    advapi.SetTokenInformation.argtypes = [w.HANDLE, c.c_int, w.LPVOID, w.DWORD]
    advapi.GetLengthSid.argtypes = [w.LPVOID]
    advapi.GetLengthSid.restype = w.DWORD
    advapi.CheckTokenMembership.argtypes = [w.HANDLE, w.LPVOID, c.POINTER(w.BOOL)]
    advapi.CreateProcessAsUserW.argtypes = [w.HANDLE, w.LPCWSTR, w.LPWSTR, w.LPVOID, w.LPVOID, w.BOOL, w.DWORD, w.LPVOID, w.LPCWSTR, c.POINTER(STARTUP), c.POINTER(PROCESS)]
    def require(ok):
        if not ok:
            raise c.WinError(c.get_last_error())
    def token_defaults(token):
        # Restricted tokens can retain an Administrators-only default DACL.
        # CreateProcessAsUser uses it for the new process/thread objects; once
        # Administrators is deny-only, the child cannot initialize itself.
        # Give the actual user access before creating any child objects.
        advapi.ConvertSidToStringSidW.argtypes = [w.LPVOID, c.POINTER(w.LPWSTR)]
        advapi.ConvertStringSecurityDescriptorToSecurityDescriptorW.argtypes = [w.LPCWSTR, w.DWORD, c.POINTER(w.LPVOID), w.LPVOID]
        advapi.GetSecurityDescriptorDacl.argtypes = [w.LPVOID, c.POINTER(w.BOOL), c.POINTER(w.LPVOID), c.POINTER(w.BOOL)]
        needed = w.DWORD()
        advapi.GetTokenInformation(token, 1, None, 0, c.byref(needed))
        user = c.create_string_buffer(needed.value)
        require(advapi.GetTokenInformation(token, 1, user, len(user), c.byref(needed)))
        sid = c.cast(user, c.POINTER(SID_ATTRIBUTES)).contents.sid
        text, descriptor = w.LPWSTR(), w.LPVOID()
        try:
            require(advapi.ConvertSidToStringSidW(sid, c.byref(text)))
            sddl = 'D:P(A;;GA;;;SY)(A;;GA;;;' + text.value + ')'
            require(advapi.ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl, 1, c.byref(descriptor), None))
            acl = w.LPVOID()
            present, defaulted = w.BOOL(), w.BOOL()
            require(advapi.GetSecurityDescriptorDacl(descriptor, c.byref(present), c.byref(acl), c.byref(defaulted)))
            require(advapi.SetTokenInformation(token, 6, c.byref(acl), c.sizeof(acl)))
        finally:
            if descriptor:
                kernel.LocalFree(descriptor)
            if text:
                kernel.LocalFree(c.cast(text, w.LPVOID))
    @contextlib.contextmanager
    def desktop_access(token):
        # Hosted runners can own a service desktop accessible only through the
        # Administrators group. A filtered token needs its user's explicit ACE
        # before user32 can initialize. Restore the original ACL after testing.
        user32 = c.WinDLL('user32', use_last_error=True)
        user32.GetProcessWindowStation.restype = w.HANDLE
        user32.GetThreadDesktop.argtypes = [w.DWORD]
        user32.GetThreadDesktop.restype = w.HANDLE
        user32.GetUserObjectInformationW.argtypes = [w.HANDLE, c.c_int, w.LPVOID, w.DWORD, c.POINTER(w.DWORD)]
        user32.OpenWindowStationW.argtypes = [w.LPCWSTR, w.BOOL, w.DWORD]
        user32.OpenWindowStationW.restype = w.HANDLE
        user32.OpenDesktopW.argtypes = [w.LPCWSTR, w.DWORD, w.BOOL, w.DWORD]
        user32.OpenDesktopW.restype = w.HANDLE
        user32.CloseWindowStation.argtypes = [w.HANDLE]
        user32.CloseDesktop.argtypes = [w.HANDLE]
        advapi.GetSecurityInfo.argtypes = [w.HANDLE, c.c_int, w.DWORD, w.LPVOID, w.LPVOID, c.POINTER(w.LPVOID), w.LPVOID, c.POINTER(w.LPVOID)]
        advapi.SetSecurityInfo.argtypes = [w.HANDLE, c.c_int, w.DWORD, w.LPVOID, w.LPVOID, w.LPVOID, w.LPVOID]
        class TRUSTEE(c.Structure):
            _fields_ = [('multiple', w.LPVOID), ('operation', c.c_int), ('form', c.c_int), ('type', c.c_int), ('name', w.LPVOID)]
        class ACCESS(c.Structure):
            _fields_ = [('permissions', w.DWORD), ('mode', c.c_int), ('inheritance', w.DWORD), ('trustee', TRUSTEE)]
        advapi.SetEntriesInAclW.argtypes = [w.ULONG, c.POINTER(ACCESS), w.LPVOID, c.POINTER(w.LPVOID)]
        needed = w.DWORD()
        advapi.GetTokenInformation(token, 1, None, 0, c.byref(needed))
        user = c.create_string_buffer(needed.value)
        require(advapi.GetTokenInformation(token, 1, user, len(user), c.byref(needed)))
        sid = c.cast(user, c.POINTER(SID_ATTRIBUTES)).contents.sid
        def name(handle):
            text = c.create_unicode_buffer(512)
            require(user32.GetUserObjectInformationW(handle, 2, text, c.sizeof(text), c.byref(needed)))
            return text.value
        station = name(user32.GetProcessWindowStation())
        desktop = name(user32.GetThreadDesktop(kernel.GetCurrentThreadId()))
        handles = [(user32.OpenWindowStationW(station, False, 0x60000), user32.CloseWindowStation),
                   (user32.OpenDesktopW(desktop, 0, False, 0x60000), user32.CloseDesktop)]
        saved = []
        try:
            for handle, _ in handles:
                require(handle)
                acl, descriptor, updated = w.LPVOID(), w.LPVOID(), w.LPVOID()
                code = advapi.GetSecurityInfo(handle, 7, 4, None, None, c.byref(acl), None, c.byref(descriptor))
                if code:
                    raise c.WinError(code)
                saved.append((handle, acl, descriptor, updated))
                entry = ACCESS(0x10000000, 1, 0, TRUSTEE(None, 0, 0, 1, sid))
                code = advapi.SetEntriesInAclW(1, c.byref(entry), acl, c.byref(updated))
                if code:
                    raise c.WinError(code)
                code = advapi.SetSecurityInfo(handle, 7, 4, None, None, updated, None)
                if code:
                    raise c.WinError(code)
            yield station+'\\'+desktop
        finally:
            for handle, acl, descriptor, updated in reversed(saved):
                advapi.SetSecurityInfo(handle, 7, 4, None, None, acl, None)
                kernel.LocalFree(descriptor)
                if updated:
                    kernel.LocalFree(updated)
            for handle, close in handles:
                if handle:
                    close(handle)
    source, linked, token = w.HANDLE(), w.HANDLE(), w.HANDLE()
    process = PROCESS()
    admin_sid, medium_sid = w.LPVOID(), w.LPVOID()
    # Loader failures must become test failures, never modal error dialogs on
    # a developer's desktop (or an unattended runner).
    previous_error_mode = kernel.SetErrorMode(0x8003)
    try:
        require(advapi.OpenProcessToken(kernel.GetCurrentProcess(), 0xF01FF, c.byref(source)))
        needed = w.DWORD()
        # A local developer may already be running at medium integrity. Its
        # linked token is the elevated token, not a token we should duplicate.
        # In particular, Windows can return ERROR_BAD_IMPERSONATION_LEVEL here.
        elevation = w.DWORD()
        require(advapi.GetTokenInformation(source, 20, c.byref(elevation), c.sizeof(elevation), c.byref(needed)))
        require(advapi.ConvertStringSidToSidW('S-1-5-32-544', c.byref(admin_sid)))
        member = w.BOOL()
        require(advapi.CheckTokenMembership(None, admin_sid, c.byref(member)))
        if not elevation.value and not member.value:
            with subprocess.Popen(list(map(str, command)), env=env, cwd=ROOT,
                                  creationflags=subprocess.CREATE_NO_WINDOW) as child:
                try:
                    if on_start:
                        on_start(kernel, w.HANDLE(int(child._handle)))
                    code = child.wait(timeout=timeout)
                except BaseException:
                    child.kill()
                    child.wait()
                    raise
            if code != expected_code:
                raise subprocess.CalledProcessError(code, command)
            return
        if advapi.GetTokenInformation(source, 19, c.byref(linked), c.sizeof(linked), c.byref(needed)):
            if not advapi.DuplicateTokenEx(linked, 0xF01FF, None, 2, 1, c.byref(token)):
                # A host can expose an identification-only linked token.
                if c.get_last_error() not in (5, 1314, 1346):
                    raise c.WinError(c.get_last_error())
        if not token:
            disabled = SID_ATTRIBUTES(admin_sid, 0)
            require(advapi.CreateRestrictedToken(source, 1, 1, c.byref(disabled), 0, None, 0, None, c.byref(token)))
        require(advapi.ConvertStringSidToSidW('S-1-16-8192', c.byref(medium_sid)))
        label = SID_ATTRIBUTES(medium_sid, 0x20)
        require(advapi.SetTokenInformation(token, 25, c.byref(label), c.sizeof(label)+advapi.GetLengthSid(medium_sid)))
        token_defaults(token)
        startup = STARTUP()
        startup.cb = c.sizeof(startup)
        startup.flags = 0x100
        startup.stdin = kernel.GetStdHandle(-10 & 0xFFFFFFFF)
        startup.stdout = kernel.GetStdHandle(-11 & 0xFFFFFFFF)
        startup.stderr = kernel.GetStdHandle(-12 & 0xFFFFFFFF)
        environment = c.create_unicode_buffer('\0'.join(f'{k}={v}' for k, v in sorted(env.items(), key=lambda item: item[0].upper()))+'\0\0')
        arguments = c.create_unicode_buffer(subprocess.list2cmdline(list(map(str, command))))
        with desktop_access(token) as desktop:
            startup.desktop = desktop
            require(advapi.CreateProcessAsUserW(token, str(command[0]), arguments, None, None, True, 0x08000400, environment, str(ROOT), c.byref(startup), c.byref(process)))
            try:
                if on_start:
                    on_start(kernel, process.process)
                if kernel.WaitForSingleObject(process.process, int(timeout*1000)) != 0:
                    raise TimeoutError('Non-admin Windows native checks timed out')
            except BaseException:
                kernel.TerminateProcess(process.process, 1)
                kernel.WaitForSingleObject(process.process, 10000)
                raise
            code = w.DWORD()
            require(kernel.GetExitCodeProcess(process.process, c.byref(code)))
            if code.value != expected_code:
                raise subprocess.CalledProcessError(code.value, command)
    finally:
        kernel.SetErrorMode(previous_error_mode)
        for handle in (process.thread, process.process, token, linked, source):
            if handle:
                kernel.CloseHandle(handle)
        for sid in (admin_sid, medium_sid):
            if sid:
                kernel.LocalFree(sid)


def _installer_exit(executable,args,code,timeout=60):
    arguments = list(map(str, args))
    if any(argument.startswith(('/D=', '_?=')) for argument in arguments[:-1]):
        raise ValueError('NSIS installation directory must be the final argument')
    if arguments and arguments[-1].startswith(('/D=', '_?=')):
        if '"' in arguments[-1] or '\0' in arguments[-1]:
            raise ValueError('Invalid NSIS installation directory')
        command = subprocess.list2cmdline([str(executable), *arguments[:-1]])+' '+arguments[-1]
    else:
        command = [str(executable), *arguments]
    with subprocess.Popen(command,
                          creationflags=subprocess.CREATE_NO_WINDOW) as process:
        actual = process.wait(timeout=timeout)
    if actual != code:
        failure = executable.parent/'installer-failure.json'
        try:
            with failure.open('rb') as stream:
                evidence = stream.read(4096).decode('utf-8', errors='replace')
        except OSError:
            evidence = 'unavailable'
        raise RuntimeError(f'{executable.name}: expected exit {code}, got {actual}; installer failure: {evidence}')


def _update_handoff_command(package, gate, parent, installed):
    if any('"' in str(path) for path in (gate, installed)):
        raise ValueError('Invalid update handoff path')
    return (subprocess.list2cmdline([str(package)]) +
            f' /S /UPDATE /CORWAITDIR="{gate}" /CORWAITPID={parent} /D={installed}')


def _verify_deferred_update(package, installed):
    original = {name: sha256(installed/name) for name in
                ('clash-of-rust.exe', 'clash-desktop-ui.exe')}
    with tempfile.TemporaryDirectory(prefix='cor update gate ') as directory:
        gate = Path(directory)
        (gate/'plan.json').write_text('{}', encoding='utf-8')
        for committed in (False, True):
            (gate/'cancel').unlink(missing_ok=True)
            if committed:
                (gate/'commit').touch()
            with subprocess.Popen(
                _update_handoff_command(package, gate, os.getpid(), installed),
                creationflags=subprocess.CREATE_NO_WINDOW,
            ) as process:
                try:
                    process.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    pass
                else:
                    raise RuntimeError('Installer did not wait for the owner handoff')
                (gate/'cancel').touch()
                if process.wait(timeout=30) != 2:
                    raise RuntimeError('Cancelled installer did not preserve the old version')
            assert {name: sha256(installed/name) for name in original} == original
        (gate/'cancel').unlink()
        with subprocess.Popen([sys.executable, '-c', 'pass']) as parent:
            parent.wait(timeout=30)
        with subprocess.Popen(
            _update_handoff_command(package, gate, parent.pid, installed),
            creationflags=subprocess.CREATE_NO_WINDOW,
        ) as process:
            if process.wait(timeout=60) != 0:
                raise RuntimeError('Committed installer failed after the owner exited')
        assert {name: sha256(installed/name) for name in original} == original


def _write_bgra_png(path, width, height, bgra):
    """Write a top-down BGRA frame as a standard RGB PNG without third-party packages."""
    raw = bytearray()
    stride = width * 4
    for y in range(height):
        raw.append(0)
        row = bgra[y * stride:(y + 1) * stride]
        for i in range(0, stride, 4):
            raw.extend((row[i + 2], row[i + 1], row[i]))

    def chunk(tag, payload):
        return (
            struct.pack('>I', len(payload))
            + tag
            + payload
            + struct.pack('>I', zlib.crc32(tag + payload) & 0xFFFFFFFF)
        )

    ihdr = struct.pack('>IIBBBBB', width, height, 8, 2, 0, 0, 0)
    data = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', ihdr) + chunk(b'IDAT', zlib.compress(bytes(raw), 6)) + chunk(b'IEND', b'')
    path.write_bytes(data)


def _capture_gui_scroll(hwnd, user32, output_dir):
    """Exercise slow wheel scrolling on the live Windows GUI and record a review video."""
    import ctypes as c
    from ctypes import wintypes as w

    try:
        user32.SetProcessDpiAwarenessContext.argtypes = [w.HANDLE]
        user32.SetProcessDpiAwarenessContext.restype = w.BOOL
        user32.SetProcessDpiAwarenessContext(w.HANDLE(-4))  # PER_MONITOR_AWARE_V2
    except Exception:
        pass

    gdi32 = c.WinDLL('gdi32', use_last_error=True)
    user32.GetWindowDC.argtypes = [w.HWND]
    user32.GetWindowDC.restype = w.HDC
    user32.ReleaseDC.argtypes = [w.HWND, w.HDC]
    user32.ReleaseDC.restype = c.c_int
    user32.GetClientRect.argtypes = [w.HWND, c.POINTER(w.RECT)]
    user32.GetClientRect.restype = w.BOOL
    user32.ClientToScreen.argtypes = [w.HWND, c.POINTER(w.POINT)]
    user32.ClientToScreen.restype = w.BOOL
    user32.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
    user32.PostMessageW.restype = w.BOOL
    user32.PrintWindow.argtypes = [w.HWND, w.HDC, w.UINT]
    user32.PrintWindow.restype = w.BOOL
    gdi32.CreateCompatibleDC.argtypes = [w.HDC]
    gdi32.CreateCompatibleDC.restype = w.HDC
    gdi32.CreateCompatibleBitmap.argtypes = [w.HDC, c.c_int, c.c_int]
    gdi32.CreateCompatibleBitmap.restype = w.HBITMAP
    gdi32.SelectObject.argtypes = [w.HDC, w.HGDIOBJ]
    gdi32.SelectObject.restype = w.HGDIOBJ
    gdi32.DeleteObject.argtypes = [w.HGDIOBJ]
    gdi32.DeleteDC.argtypes = [w.HDC]

    class BITMAPINFOHEADER(c.Structure):
        _fields_ = [
            ('biSize', w.DWORD), ('biWidth', w.LONG), ('biHeight', w.LONG),
            ('biPlanes', w.WORD), ('biBitCount', w.WORD), ('biCompression', w.DWORD),
            ('biSizeImage', w.DWORD), ('biXPelsPerMeter', w.LONG), ('biYPelsPerMeter', w.LONG),
            ('biClrUsed', w.DWORD), ('biClrImportant', w.DWORD),
        ]

    gdi32.GetDIBits.argtypes = [
        w.HDC, w.HBITMAP, w.UINT, w.UINT, c.c_void_p, c.POINTER(BITMAPINFOHEADER), w.UINT,
    ]
    gdi32.GetDIBits.restype = c.c_int

    dpi = 96
    try:
        user32.GetDpiForWindow.argtypes = [w.HWND]
        user32.GetDpiForWindow.restype = w.UINT
        dpi = int(user32.GetDpiForWindow(hwnd)) or 96
    except Exception:
        pass
    scale = dpi / 96.0

    wrect, crect = w.RECT(), w.RECT()
    if not user32.GetWindowRect(hwnd, c.byref(wrect)) or not user32.GetClientRect(hwnd, c.byref(crect)):
        return {'status': 'skipped', 'reason': 'window rect unavailable'}
    width = int(wrect.right - wrect.left)
    height = int(wrect.bottom - wrect.top)
    client_w = int(crect.right - crect.left)
    client_h = int(crect.bottom - crect.top)
    if width <= 0 or height <= 0 or client_w <= 0 or client_h <= 0:
        return {'status': 'skipped', 'reason': 'empty window bounds'}

    # Switch to the Settings page (bottom of the left sidebar, above version label).
    nav_x = max(16, min(client_w - 16, int(88 * scale)))
    nav_y = max(40, client_h - int(62 * scale))
    nav_lparam = ((nav_y & 0xFFFF) << 16) | (nav_x & 0xFFFF)
    user32.PostMessageW(hwnd, 0x0200, 0, nav_lparam)  # WM_MOUSEMOVE
    time.sleep(0.05)
    user32.PostMessageW(hwnd, 0x0201, 1, nav_lparam)  # WM_LBUTTONDOWN
    time.sleep(0.05)
    user32.PostMessageW(hwnd, 0x0202, 0, nav_lparam)  # WM_LBUTTONUP
    time.sleep(0.6)

    # Park cursor in the Settings scroll body and compute screen coords for WM_MOUSEWHEEL.
    body_x = int(client_w * 0.62)
    body_y = int(client_h * 0.52)
    user32.PostMessageW(hwnd, 0x0200, 0, ((body_y & 0xFFFF) << 16) | (body_x & 0xFFFF))
    screen_pt = w.POINT(body_x, body_y)
    user32.ClientToScreen(hwnd, c.byref(screen_pt))
    wheel_lparam = ((int(screen_pt.y) & 0xFFFF) << 16) | (int(screen_pt.x) & 0xFFFF)

    output_dir.mkdir(parents=True, exist_ok=True)
    video_path = output_dir / 'windows-scroll.mp4'
    ffmpeg = shutil.which('ffmpeg')
    encoder = None
    if ffmpeg:
        encoder = subprocess.Popen(
            [
                ffmpeg, '-y', '-loglevel', 'error',
                '-f', 'rawvideo', '-pix_fmt', 'bgra', '-s', f'{width}x{height}', '-r', '25',
                '-i', '-',
                '-vf', 'crop=trunc(iw/2)*2:trunc(ih/2)*2',
                '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-crf', '18', '-movflags', '+faststart',
                str(video_path),
            ],
            stdin=subprocess.PIPE,
        )

    win_dc = user32.GetWindowDC(hwnd)
    if not win_dc:
        if encoder:
            encoder.kill()
        return {'status': 'skipped', 'reason': 'GetWindowDC failed'}
    mem_dc = gdi32.CreateCompatibleDC(win_dc)
    bitmap = gdi32.CreateCompatibleBitmap(win_dc, width, height)
    old_obj = gdi32.SelectObject(mem_dc, bitmap)
    bmi = BITMAPINFOHEADER()
    bmi.biSize = c.sizeof(BITMAPINFOHEADER)
    bmi.biWidth = width
    bmi.biHeight = -height
    bmi.biPlanes = 1
    bmi.biBitCount = 32
    bmi.biCompression = 0  # BI_RGB
    buf = (c.c_ubyte * (width * height * 4))()

    down_frames = {8, 17, 26, 35, 44, 53, 62, 71}
    up_frames = {86, 95, 104, 113}
    key_frames = {0: 'frame-start.png', 48: 'frame-mid-scroll.png', 120: 'frame-end.png'}
    captured_keys = {}
    total_frames = 128
    changed_frames = 0
    previous_digest = None
    saved_keys = []
    start = time.monotonic()

    try:
        for index in range(total_frames):
            if index in down_frames:
                user32.PostMessageW(hwnd, 0x020A, ((-120) & 0xFFFF) << 16, wheel_lparam)
            elif index in up_frames:
                user32.PostMessageW(hwnd, 0x020A, (120 & 0xFFFF) << 16, wheel_lparam)
            if not user32.PrintWindow(hwnd, mem_dc, 2):
                user32.PrintWindow(hwnd, mem_dc, 0)
            gdi32.GetDIBits(mem_dc, bitmap, 0, height, buf, c.byref(bmi), 0)
            frame_bytes = bytes(buf)
            digest = zlib.crc32(frame_bytes)
            if previous_digest is not None and digest != previous_digest:
                changed_frames += 1
            previous_digest = digest
            if encoder and encoder.stdin:
                encoder.stdin.write(frame_bytes)
            if index in key_frames:
                captured_keys[key_frames[index]] = frame_bytes
            target_time = start + (index + 1) * 0.04
            remaining = target_time - time.monotonic()
            if remaining > 0:
                time.sleep(remaining)
    finally:
        gdi32.SelectObject(mem_dc, old_obj)
        gdi32.DeleteObject(bitmap)
        gdi32.DeleteDC(mem_dc)
        user32.ReleaseDC(hwnd, win_dc)
        encoder_rc = None
        if encoder:
            if encoder.stdin:
                encoder.stdin.close()
            encoder_rc = encoder.wait(timeout=30)

    for name, frame_bytes in captured_keys.items():
        key_path = output_dir / name
        _write_bgra_png(key_path, width, height, frame_bytes)
        saved_keys.append(name)

    return {
        'status': 'captured',
        'dpi': dpi,
        'scale': scale,
        'width': width,
        'height': height,
        'frames': total_frames,
        'changed_frames': changed_frames,
        'video': video_path.name if video_path.is_file() and video_path.stat().st_size > 0 else None,
        'encoder_rc': encoder_rc,
        'key_frames': saved_keys,
    }


def installed_gui_smoke(installed, root):
    """Check the installed window and shared CLI with a non-admin token."""
    import ctypes as c
    from ctypes import wintypes as w
    user32 = c.WinDLL('user32', use_last_error=True)
    callback = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    user32.EnumWindows.argtypes = [callback, w.LPARAM]
    user32.EnumWindows.restype = w.BOOL
    user32.IsWindowVisible.argtypes = [w.HWND]
    user32.GetWindowTextW.argtypes = [w.HWND, w.LPWSTR, c.c_int]
    user32.GetWindowThreadProcessId.argtypes = [w.HWND, c.POINTER(w.DWORD)]
    user32.GetWindowRect.argtypes = [w.HWND, c.POINTER(w.RECT)]
    user32.ShowWindow.argtypes = [w.HWND, c.c_int]
    profile = root/'gui-profile'
    profile.mkdir()
    allow_ordinary_user_directory(profile)
    exports = root/'gui-exports'
    exports.mkdir()
    allow_ordinary_user_directory(exports)
    env = dict(os.environ, CLASH_OF_RUST_DATA_DIR=str(profile), PYTHONUTF8='1')
    command = [installed/'cor.exe', '--data-dir', profile, '--json']

    def cli(*arguments):
        result = subprocess.run([*map(str, command), *arguments], env=env,
                                capture_output=True, text=True, encoding='utf-8', timeout=30, check=True)
        return json.loads(result.stdout)['data']

    def inspect(kernel, process):
        kernel.GetProcessId.argtypes = [w.HANDLE]
        kernel.GetProcessId.restype = w.DWORD
        owner = kernel.GetProcessId(process)
        try:
            deadline = time.monotonic()+60
            selected = None
            while time.monotonic() < deadline:
                if kernel.WaitForSingleObject(process, 0) == 0:
                    raise RuntimeError('Installed Windows GUI exited before showing a window')
                found = []
                @callback
                def visit(hwnd, _):
                    title = c.create_unicode_buffer(512)
                    if user32.IsWindowVisible(hwnd) and user32.GetWindowTextW(hwnd, title, len(title)):
                        if title.value.startswith('Clash of Rust'):
                            pid, rect = w.DWORD(), w.RECT()
                            user32.GetWindowThreadProcessId(hwnd, c.byref(pid))
                            if user32.GetWindowRect(hwnd, c.byref(rect)):
                                found.append((hwnd, pid.value, rect.right-rect.left, rect.bottom-rect.top))
                    return True
                if not user32.EnumWindows(visit, 0):
                    raise c.WinError(c.get_last_error())
                if found:
                    selected = found[0]
                    break
                time.sleep(.25)
            if not selected:
                raise TimeoutError('Installed Windows GUI did not show a window')
            hwnd, renderer, width, height = selected
            parent = subprocess.check_output(
                ['powershell', '-NoProfile', '-NonInteractive', '-Command',
                 f"(Get-CimInstance Win32_Process -Filter 'ProcessId = {renderer}').ParentProcessId"],
                text=True, timeout=30).strip()
            if parent != str(owner) or width < 800 or height < 450:
                raise RuntimeError('Visible window is not the installed owner\'s usable renderer')
            deadline = time.monotonic()+45
            while True:
                before = cli('status')
                if before.get('owner') == 'gui' and before.get('running'):
                    break
                if time.monotonic() >= deadline:
                    raise TimeoutError('Windows GUI did not start its shared core')
                time.sleep(.5)
            run_unelevated([*command, 'config', 'set', 'update_prereleases', 'true'], env)
            assert json.loads((profile/'settings.json').read_text())['update_prereleases'] is True
            source = profile/'ordinary-subscription.yaml'
            source.write_text('proxies: []\nrules: ["MATCH,DIRECT"]\n', encoding='utf-8')
            run_unelevated([*command, 'profile', 'import', source, '--name', 'Ordinary user'], env)
            assert any(item['name'] == 'Ordinary user'
                       for item in json.loads((profile/'profiles.json').read_text()))
            for arguments, path in (
                (['logs', 'export'], exports/'exported.log'),
                (['diagnose', '--offline'], exports/'diagnostics.json'),
            ):
                run_unelevated([*command, *arguments, '--output', path], env)
                assert path.is_file() and path.stat().st_size > 0
            cli('mode', 'global')
            user32.ShowWindow(hwnd, 6)  # Minimize, then restore the real window.
            user32.ShowWindow(hwnd, 9)
            deadline = time.monotonic()+15
            while True:
                after = cli('status')
                if (user32.IsWindowVisible(hwnd) and after.get('running')
                        and after.get('mode') == 'global' and after.get('owner') == 'gui'):
                    break
                if time.monotonic() >= deadline:
                    raise RuntimeError('Window restore lost the GUI-owned CLI/core state')
                time.sleep(.25)
            scroll_capture = None
            try:
                scroll_capture = _capture_gui_scroll(hwnd, user32, ROOT/'target/windows-gui-scroll')
            except Exception as exc:
                scroll_capture = {'status': 'failed', 'error': str(exc)}
            write_json(ROOT/'target/windows-gui-report.json',
                       {'status': 'passed', 'ordinary_user': True, 'visible_window': True,
                        'window_restore': True, 'shared_cli_mode': True,
                        'scroll_capture': scroll_capture,
                        'user_storage': ['settings', 'subscription', 'log_export', 'diagnostics']})
        finally:
            try:
                cli('stop')
            finally:
                # Use the same GUI exit lease as the installer/update path.
                session = profile/'gui-session.json'
                if session.is_file():
                    (profile/'gui-exit').write_text(json.loads(session.read_text())['nonce'])

    run_unelevated([installed/'clash-of-rust.exe'], env, timeout=120, on_start=inspect)


def _verify_installed_package(package, binary, root, installed, smoke):
    from ci_test_policy import desktop_ui_tests, extended_tests
    import winreg
    if os.environ.get('GITHUB_ACTIONS') != 'true':
        raise RuntimeError('Production package tests require a disposable Actions runner')
    key = r'Software\Microsoft\Windows\CurrentVersion\Uninstall\ClashOfRust'
    for hive in (winreg.HKEY_LOCAL_MACHINE, winreg.HKEY_CURRENT_USER):
        try:
            with winreg.OpenKey(hive, key, 0, winreg.KEY_READ | winreg.KEY_WOW64_64KEY):
                raise RuntimeError('Existing production installation; refusing to replace it')
        except FileNotFoundError:
            pass
    environment = r'SYSTEM\CurrentControlSet\Control\Session Manager\Environment'

    def machine_path():
        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, environment) as key:
            return winreg.QueryValueEx(key, 'Path')

    before, path_kind = machine_path()
    expected_path = f'{before};{installed}' if before else str(installed)

    # Python 3.13's private temporary directory can be owned by the elevated
    # runner's Administrators group. The ordinary test token must traverse it
    # and read/execute the installed application, without granting write access
    # or changing the production service directory's protected ACL.
    allow_ordinary_user_directory(root, permissions='RX')
    allow_ordinary_user_directory(installed.parent, permissions='RX')
    _installer_exit(package, ['/S', f'/D={installed}'], 0)
    try:
        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, key, 0, winreg.KEY_READ | winreg.KEY_WOW64_64KEY) as registration:
            assert winreg.QueryValueEx(registration, 'DisplayVersion')[0] == file_version(binary)
            assert winreg.QueryValueEx(registration, 'InstallLocation')[0] == str(installed)
        assert machine_path() == (expected_path, path_kind)
        result = run([Path(os.environ['SystemRoot'])/'System32/cmd.exe', '/D', '/C', 'cor --version'],
                     env=dict(os.environ, PATH=os.path.expandvars(expected_path)),
                     encoding='utf-8', capture_output=True, timeout=15)
        assert file_version(binary) in result.stdout
        assert sha256(installed/'clash-of-rust.exe') == sha256(binary)
        assert sha256(installed/'clash-desktop-ui.exe') == sha256(binary.with_name('clash-desktop-ui.exe'))
        validate_resources(installed/'resources', 'windows')
        for name in ('LICENSE', 'SOURCE.md'):
            assert (installed/'resources/ip-check'/name).read_bytes() == (ROOT/'resources/ip-check'/name).read_bytes()
        assert (installed/'clash-tun-launcher.exe').is_file()
        run(['sc.exe', 'query', 'ClashOfRust.Network'])
        user_file = installed/'unrelated-user-file.txt'
        user_file.write_text('Preserve this unrelated file', encoding='utf-8')
        if extended_tests() or desktop_ui_tests():
            installed_gui_smoke(installed, root)
        from ci_test_policy import update_tests
        if update_tests():
            _verify_deferred_update(package, installed)
            from windows_update_tests import verify_write_failures
            verify_write_failures(package, installed, binary.parent, _installer_exit)
            _installer_exit(package, ['/S', '/UPDATE', f'/D={installed}'], 0)
            assert machine_path() == (expected_path, path_kind)
            run([installed/'clash-tun-launcher.exe', '--windows-cli-path-remove'], timeout=15)
            assert machine_path() == (before, path_kind)
            with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, key, 0,
                                winreg.KEY_SET_VALUE | winreg.KEY_WOW64_64KEY) as registration:
                winreg.DeleteValue(registration, 'CliPathEnabled')
            _installer_exit(package, ['/S', '/UPDATE', f'/D={installed}'], 0)
            assert machine_path() == (expected_path, path_kind)
            assert sha256(installed/'clash-desktop-ui.exe') == sha256(binary.with_name('clash-desktop-ui.exe'))
            assert not list(installed.glob('*.update-backup.exe'))
            assert user_file.read_text(encoding='utf-8') == 'Preserve this unrelated file'
        run([sys.executable, ROOT/'scripts/test-proxy-modes.py',
             '--test-binary', smoke, '--bundle', installed])
    finally:
        uninstaller = installed/'uninstall.exe'
        if uninstaller.is_file():
            _installer_exit(uninstaller, ['/S', f'_?={installed}'], 0)
    assert not (installed/'clash-of-rust.exe').exists()
    assert not (installed/'clash-desktop-ui.exe').exists()
    assert not (installed/'clash-tun-launcher.exe').exists()
    assert machine_path() == (before, path_kind)
    assert subprocess.run(['sc.exe', 'query', 'ClashOfRust.Network'], capture_output=True).returncode == 1060
    assert user_file.is_file()
    try:
        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, key, 0, winreg.KEY_READ | winreg.KEY_WOW64_64KEY):
            raise AssertionError('Production registration survived uninstall')
    except FileNotFoundError:
        pass
    print('PASS: final production package installation, proxy/TUN and uninstall')


def _cleanup_installer(temporary):
    # NSIS/Defender can briefly retain the executable after the process exits,
    # especially under Windows ARM emulation. Persistent failures still fail.
    deadline = time.monotonic() + 10
    while True:
        try:
            temporary.cleanup()
            return
        except PermissionError:
            if time.monotonic() >= deadline:
                raise
            time.sleep(0.1)


def defender_command():
    if os.name != 'nt':
        raise RuntimeError('Windows Defender scans require Windows')
    platform = Path(os.environ['ProgramData'])/'Microsoft/Windows Defender/Platform'
    candidates = sorted(
        platform.glob('*/MpCmdRun.exe'),
        key=lambda path: tuple(int(n) for n in re.findall(r'\d+', path.parent.name)),
        reverse=True,
    )
    candidates.append(Path(os.environ['ProgramFiles'])/'Windows Defender/MpCmdRun.exe')
    for candidate in candidates:
        if candidate.is_file():
            return candidate
    raise RuntimeError('Windows Defender MpCmdRun.exe is unavailable; scan cannot be skipped')


def update_signatures(timeout=300):
    deadline = time.monotonic() + timeout
    # MMPC is Microsoft's direct security-intelligence source. Avoid the
    # runner's Windows Update queue, and wait only for its explicit MSI-busy error.
    for delay in (15, 30, 45, 60, None):
        command = [str(defender_command()), '-SignatureUpdate', '-MMPC']
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise subprocess.TimeoutExpired(command, timeout)
        print('Updating Defender security intelligence:', command[0], flush=True)
        result = subprocess.run(
            command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            text=True, encoding='utf-8', errors='replace', timeout=remaining,
        )
        output = result.stdout or ''
        if output:
            print(output, end='' if output.endswith('\n') else '\n', flush=True)
        if result.returncode == 0:
            # The platform itself may have upgraded while we waited.
            return defender_command()
        busy = re.search(r'\b0x80070652\b', output.replace('\0', ''), re.IGNORECASE)
        if not busy or delay is None:
            raise subprocess.CalledProcessError(result.returncode, command, output=output)
        remaining = deadline - time.monotonic()
        if remaining <= delay:
            raise subprocess.TimeoutExpired(command, timeout, output=output)
        print(f'Defender installation is busy; retrying in {delay}s', flush=True)
        time.sleep(delay)


def defender_versions():
    command = [
        'powershell.exe', '-NoProfile', '-NonInteractive', '-Command',
        "$ErrorActionPreference = 'Stop'; Get-MpComputerStatus | "
        'Select-Object AMEngineVersion, AMProductVersion, AntivirusSignatureVersion | ConvertTo-Json -Compress',
    ]
    for attempt in range(2):
        try:
            status = subprocess.run(command, check=True, capture_output=True,
                                    text=True, encoding='utf-8', timeout=120)
            break
        except subprocess.TimeoutExpired:
            if attempt:
                raise
            print('Defender status timed out; retrying once', flush=True)
            time.sleep(5)
    versions = json.loads(status.stdout)
    if not isinstance(versions, dict) or any(
        not versions.get(field)
        for field in ('AMEngineVersion', 'AMProductVersion', 'AntivirusSignatureVersion')
    ):
        raise RuntimeError('Windows Defender version information is unavailable')
    return versions


def scan_windows_files(files):
    files = [path.resolve(strict=True) for path in files]
    if not files or any(not path.is_file() or path.suffix.lower() not in ('.exe', '.dll') for path in files):
        raise ValueError('Expected Windows .exe or .dll files')
    command = update_signatures()
    print('Windows Defender:', command, flush=True)
    versions = defender_versions()
    print('Windows Defender versions:', json.dumps(versions, sort_keys=True), flush=True)
    records = []
    for path in files:
        digest = sha256(path)
        print('Scanning:', path, flush=True)
        # A custom scan ignores exclusions and scans archives. Keeping detected
        # files unmodified makes a threat return nonzero and blocks CI upload.
        subprocess.run([
            str(command), '-Scan', '-ScanType', '3', '-File', str(path),
            '-DisableRemediation',
        ], check=True, timeout=300)
        if sha256(path) != digest:
            raise RuntimeError('File changed during Defender scan: '+path.name)
        records.append({
            'file': path.relative_to(ROOT).as_posix() if path.is_relative_to(ROOT) else path.name,
            'sha256': digest,
        })
        print('PASS: Defender scan completed:', path.name, digest, flush=True)
    return {
        'scanned_at': datetime.now(timezone.utc).isoformat(),
        'versions': versions, 'files': records,
    }


def package_tests(package, manifest, build):
    """Scan unpacked programs and the installer, then verify installed behavior."""
    if os.name != 'nt':
        raise RuntimeError('Installer tests require Windows')
    payload_files = sorted(
        path for path in (build/'payload').rglob('*')
        if path.is_file() and path.suffix.lower() in ('.exe', '.dll')
    )
    if not payload_files:
        raise RuntimeError('Windows package payload contains no programs to scan')
    defender = scan_windows_files([package, *payload_files])
    (ROOT/'dist').mkdir(exist_ok=True)
    temporary = tempfile.TemporaryDirectory(prefix='installer-test-', dir=ROOT/'dist')
    program_files = Path(os.environ.get('ProgramW6432', os.environ['ProgramFiles']))
    install_location = tempfile.TemporaryDirectory(prefix='Clash of Rust CI ', dir=program_files)
    try:
        _verify_installed_package(package.resolve(strict=True), build/'payload/clash-of-rust.exe',
                           Path(temporary.name),
                           Path(install_location.name)/'自定义安装目录 with spaces',
                           (build/manifest['tests']['core_integration']).resolve(strict=True))
    finally:
        try:
            _cleanup_installer(install_location)
        finally:
            _cleanup_installer(temporary)
    return defender
