"""Private Xvfb input driver. Invoked only by interaction_check.py in bubblewrap."""

import ctypes
import hashlib
import json
import os
import select
import subprocess
import sys
import time
from pathlib import Path
import gi
gi.require_version('Atspi', '2.0')
from gi.repository import Atspi, GLib

ROOT = Path('/scratch')
SETTINGS_PATH = ROOT / 'home/.local/share/iptv-rs/settings.json'
STORE_PATH = SETTINGS_PATH.with_name('iptv.sqlite')
# Transparency each phase must find in the profile left by the phase before it.
INITIAL = {
    'edit-mixed': 65, 'verify-mixed': 70, 'edit-previous': 70, 'verify-previous': 75,
    'recover-mixed': 75, 'verify-recovered': 80,
}
# Phases that change the setting, and the value they must leave behind.
EDITED = {'edit-mixed': 70, 'edit-previous': 75, 'recover-mixed': 80}
REPORT = {
    'verify-mixed': 'RESTART_EDITOR_VALUE', 'edit-previous': 'PREVIOUS_EDIT_VALUE',
    'verify-previous': 'PREVIOUS_RESTART_EDITOR_VALUE', 'recover-mixed': 'RECOVERED_EDIT_VALUE',
    'verify-recovered': 'RECOVERED_RESTART_EDITOR_VALUE',
}
STORE_QUERY = (
    "SELECT (SELECT max(version) FROM schema_migrations), (SELECT count(*) FROM schema_migrations),"
    " (SELECT count(*) FROM sources), (SELECT group_concat(name, '|') FROM channels);"
)


def phases(rollback):
    result = [('extract', 'import'), ('extract', 'edit-mixed'), ('extract', 'verify-mixed')]
    if rollback:
        result += [('previous', 'edit-previous'), ('previous', 'verify-previous'),
                   ('extract', 'recover-mixed'), ('extract', 'verify-recovered')]
    return result


def accessibility_launcher():
    # Arch keeps the launcher in /usr/lib, Debian and Ubuntu in /usr/libexec.
    for path in ('/usr/lib/at-spi-bus-launcher', '/usr/libexec/at-spi-bus-launcher'):
        if os.access(path, os.X_OK):
            return path
    raise RuntimeError('at-spi-bus-launcher is not installed')


def install(deb, binary, expected):
    """Install a real package over the current one. Only for a throwaway container."""
    if not Path('/.dockerenv').exists():
        raise RuntimeError('Refusing to install a package outside a container')
    subprocess.run(['sudo', '-n', 'dpkg', '--install', str(deb)], check=True, timeout=60)
    state = subprocess.check_output(['dpkg-query', '-W', '-f=${db:Status-Status} ${Version}', 'patina'], text=True)
    if not state.startswith('installed '):
        raise RuntimeError(f'Package is not installed: {state}')
    if altered := subprocess.run(['dpkg', '--verify', 'patina'], capture_output=True, text=True, timeout=30).stdout:
        raise RuntimeError(f'Installed files differ from the package: {altered}')
    with binary.open('rb') as handle:
        if hashlib.file_digest(handle, 'sha256').hexdigest() != expected:
            raise RuntimeError(f'Installed executable does not come from {deb.name}')
    print('INSTALLED', deb.name, state, flush=True)


def store_key():
    gi.require_version('Secret', '1')
    from gi.repository import Secret
    items = Secret.Service.get_sync(Secret.ServiceFlags.LOAD_COLLECTIONS, None).search_sync(
        None, {'service': 'org.iptv-rs.database', 'username': 'catalog-v1', 'target': 'default'},
        Secret.SearchFlags.ALL | Secret.SearchFlags.LOAD_SECRETS, None,
    )
    if len(items) != 1:
        raise RuntimeError(f'Expected one catalog key, found {len(items)}')
    return items[0].get_secret().get_text()


def read_store(path, key):
    """Decrypt the closed synthetic store and return its migration state and contents."""
    with path.open('rb') as handle:
        if handle.read(16) == b'SQLite format 3\0':
            raise RuntimeError('The catalog is not encrypted')
    # The key belongs to a disposable profile, but still goes through stdin.
    result = subprocess.run(
        ['sqlcipher', '-batch', '-noheader', '-readonly', str(path)],
        input=f'.output /dev/null\nPRAGMA key = "x\'{key}\'";\n.output stdout\n{STORE_QUERY}\n',
        capture_output=True, text=True, timeout=15,
    )
    if result.returncode or result.stderr.strip():
        raise RuntimeError('Cannot decrypt the catalog: ' + result.stderr.strip())
    version, applied, sources, channels = result.stdout.strip().split('|', 3)
    return {'schema': int(version), 'migrations': int(applied), 'sources': int(sources), 'channels': channels}


def check_store(state, baseline):
    if state['sources'] != 1 or state['channels'] != 'Synthetic Channel':
        raise RuntimeError(f'Unexpected catalog contents: {state}')
    if baseline is not None and state != baseline:
        raise RuntimeError(f'Catalog changed across a renderer switch: {baseline} -> {state}')
    return state


def wait(predicate, desc, timeout=12):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        value = predicate()
        if value:
            return value
        time.sleep(0.1)
    raise RuntimeError('timeout: ' + desc)

def stop(proc):
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()

def children(node):
    return [node.get_child_at_index(i) for i in range(node.get_child_count())]

def walk(node):
    yield node
    for child in children(node):
        if child is not None:
            yield from walk(child)

class XInput:

    def __init__(self):
        self.x = ctypes.CDLL('libX11.so.6')
        self.xt = ctypes.CDLL('libXtst.so.6')
        self.x.XOpenDisplay.argtypes = [ctypes.c_char_p]
        self.x.XOpenDisplay.restype = ctypes.c_void_p
        self.d = self.x.XOpenDisplay(None)
        assert self.d, 'cannot open private X display'
        self.x.XFlush.argtypes = [ctypes.c_void_p]
        self.x.XCloseDisplay.argtypes = [ctypes.c_void_p]
        self.x.XStringToKeysym.argtypes = [ctypes.c_char_p]
        self.x.XStringToKeysym.restype = ctypes.c_ulong
        self.x.XKeysymToKeycode.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
        self.x.XKeysymToKeycode.restype = ctypes.c_uint
        self.xt.XTestFakeMotionEvent.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_ulong]
        self.xt.XTestFakeButtonEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
        self.xt.XTestFakeKeyEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]

    def click(self, x, y):
        self.xt.XTestFakeMotionEvent(self.d, -1, x, y, 0)
        self.xt.XTestFakeButtonEvent(self.d, 1, 1, 0)
        self.xt.XTestFakeButtonEvent(self.d, 1, 0, 0)
        self.x.XFlush(self.d)

    def keys(self, *names):
        codes = [self.x.XKeysymToKeycode(self.d, self.x.XStringToKeysym(n.encode())) for n in names]
        assert all(codes), names
        for key in codes:
            self.xt.XTestFakeKeyEvent(self.d, key, 1, 0)
        for key in reversed(codes):
            self.xt.XTestFakeKeyEvent(self.d, key, 0, 0)
        self.x.XFlush(self.d)

    def type_fixture_path(self):
        names = {'/': 'slash', '.': 'period'}
        for character in '/scratch/synthetic.m3u':
            self.keys(names.get(character, character))

    def request_close(self, pid):
        # Xvfb runs without a window manager. Send the same WM_DELETE_WINDOW
        # request a title-bar close would send to the app under the pointer.
        window = ctypes.c_ulong
        display = ctypes.c_void_p
        coord = ctypes.c_int
        ptr = ctypes.POINTER

        class ClientMessage(ctypes.Structure):
            _fields_ = [
                ('type', coord), ('serial', window), ('send_event', coord), ('display', display),
                ('window', window), ('message_type', window), ('format', coord),
                ('data', ctypes.c_long * 5),
            ]

        self.x.XDefaultRootWindow.argtypes = [display]
        self.x.XDefaultRootWindow.restype = window
        self.x.XQueryPointer.argtypes = [
            display, window, ptr(window), ptr(window), *([ptr(coord)] * 4), ptr(ctypes.c_uint),
        ]
        self.x.XInternAtom.argtypes = [display, ctypes.c_char_p, coord]
        self.x.XInternAtom.restype = window
        self.x.XSendEvent.argtypes = [display, window, coord, ctypes.c_long, ctypes.c_void_p]
        root, child = window(), window()
        coords = [coord() for _ in range(4)]
        mask = ctypes.c_uint()
        if not self.x.XQueryPointer(self.d, self.x.XDefaultRootWindow(self.d), root, child,
                                    *coords, mask) or not child.value:
            raise RuntimeError('No application window under pointer')
        # Do not accept an unrelated X client as the app's close target.
        self.x.XGetWindowProperty.argtypes = [
            display, window, window, ctypes.c_long, ctypes.c_long, coord, window,
            ptr(window), ptr(coord), ptr(window), ptr(window), ptr(ctypes.c_void_p),
        ]
        atom = self.x.XInternAtom(self.d, b'_NET_WM_PID', False)
        data = ctypes.c_void_p()
        kind, bits, count, remaining = window(), coord(), window(), window()
        rc = self.x.XGetWindowProperty(self.d, child, atom, 0, 1, False, 6,
                                       kind, bits, count, remaining, data)
        try:
            if (rc or kind.value != 6 or bits.value != 32 or count.value != 1
                    or not data or ctypes.cast(data, ptr(window))[0] != pid):
                raise RuntimeError('Close target does not belong to the app')
        finally:
            if data:
                self.x.XFree(data)
        # XSendEvent takes an XEvent union padded to 24 longs.
        storage = (ctypes.c_long * 24)()
        event = ClientMessage.from_buffer(storage)
        event.type = 33  # ClientMessage
        event.window = child.value
        event.message_type = self.x.XInternAtom(self.d, b'WM_PROTOCOLS', False)
        event.format = 32
        event.data[0] = self.x.XInternAtom(self.d, b'WM_DELETE_WINDOW', False)
        if not self.x.XSendEvent(self.d, child, False, 0, storage):
            raise RuntimeError('Could not request a normal window close')
        self.x.XFlush(self.d)

    def close(self):
        self.x.XCloseDisplay(self.d)

def role_name(node):
    # AT-SPI before 2.56 calls a button a push button.
    role = node.get_role_name()
    return 'button' if role == 'push button' else role

def matching(desktop, name, role=None, prefix=False):
    for node in walk(desktop):
        label = node.get_name() or ''
        if (label.startswith(name) if prefix else label == name) and (role is None or role_name(node) == role):
            component = node.get_component_iface()
            if component is not None:
                bounds = component.get_extents(Atspi.CoordType.WINDOW)
                if bounds.width > 0 and bounds.height > 0:
                    return node
    return None

def exercise(desktop, app, phase):
    x = XInput()

    def locate(name, role=None, prefix=False):

        def probe():
            if app.poll() is not None:
                raise RuntimeError(f'Patina exited: {app.returncode}')
            try:
                return matching(desktop, name, role, prefix)
            except GLib.Error as exc:
                # The native chooser can disappear during traversal. Take a
                # fresh snapshot within the same deadline. Never replay input.
                if exc.domain != 'atspi_error' or app.poll() is not None:
                    raise
                return None
        try:
            return wait(probe, name)
        except RuntimeError:
            for node in walk(desktop):
                if node.get_name() or node.get_role_name() == 'text':
                    print('NODE', repr(node.get_name()), node.get_role_name(), flush=True)
            raise

    def click(name, role='button', prefix=False):
        node = locate(name, role, prefix)
        # GTK4 returns window-relative child bounds. The private Xvfb has
        # no window manager and the application frame is at the origin.
        bounds = node.get_component_iface().get_extents(Atspi.CoordType.WINDOW)
        x.click(bounds.x + bounds.width // 2, bounds.y + bounds.height // 2)
        print('CLICK', name, flush=True)

    def read_setting():
        return json.loads(SETTINGS_PATH.read_text())['global']['appearance.ui_transparency']
    try:
        if phase == 'import':
            click('Add a playlist', prefix=True)
            click('Source type · Playlist link')
            click('Playlist file', prefix=True)
            click('File', prefix=True)
            locate('Pick a File', 'dialog')
            x.keys('Control_L', 'l')
            # GTK's location entry has an empty accessible name.
            locate('', 'text')
            x.type_fixture_path()
            x.keys('Return')
            locate('File · synthetic.m3u', 'button')
            click('Add playlist')
            locate('Playlist added', 'heading')
            locate('1 channel in 1 group', 'label')
            click('Watch')
            locate('Synthetic Channel', 'button')
            # Restart after onboarding to open the ordinary expanded rail.
            return
        locate('Synthetic Channel', 'button')
        click('Settings', 'page tab')
        click('Appearance', 'page tab')
        locate('Accent color · Amber', 'button')
        if json.loads(SETTINGS_PATH.read_text())['global']['appearance.accent'] != 'amber':
            raise RuntimeError('The synthetic profile lost its accent')
        initial = INITIAL[phase]
        if read_setting() != initial:
            raise RuntimeError(f'Expected stored transparency {initial}')
        click(f'Video showing through screens · {initial} %')
        locate(f'◀  {initial} %  ▶', 'label')
        if phase in ('edit-previous', 'recover-mixed'):
            # Each package must also change a value the other one stored.
            edited = EDITED[phase]
            click('+')
            locate(f'◀  {edited} %  ▶', 'label')
            click('Keep')
            locate(f'Video showing through screens · {edited} %', 'button')
            wait(lambda: read_setting() == edited, f'{phase} persisted {edited}')
            print(f'{REPORT[phase]}={edited}', flush=True)
            return
        if phase not in EDITED:
            print(f'{REPORT[phase]}={initial}', flush=True)
            return
        click('+')
        locate('◀  70 %  ▶', 'label')
        if read_setting() != 65:
            raise RuntimeError('Draft unexpectedly persisted')
        click('Cancel')
        locate('Video showing through screens · 65 %', 'button')
        if read_setting() != 65:
            raise RuntimeError('Cancelled edit persisted')
        click('Video showing through screens · 65 %')
        locate('◀  65 %  ▶', 'label')
        click('+')
        locate('◀  70 %  ▶', 'label')
        click('Keep')
        locate('Video showing through screens · 70 %', 'button')
        wait(lambda: read_setting() == 70, 'persisted 70')
        print('PERSISTED_VALUE=70', flush=True)
    finally:
        x.close()

def main():
    routes = Path('/proc/net/route').read_text().splitlines()
    if len(routes) != 1 or os.environ.get('HOME') != '/scratch/home' or 'DISPLAY' in os.environ:
        raise RuntimeError('Expected private offline sandbox')
    print('No IPv4 routes in isolated namespace', flush=True)
    Path('/tmp/.X11-unix').mkdir(mode=0o1777, exist_ok=True)
    with (ROOT / 'xvfb.log').open('w') as xlog:
        xvfb = subprocess.Popen(['Xvfb', '-displayfd', '1', '-screen', '0', '1280x720x24', '-nolisten', 'tcp', '-ac'], stdout=subprocess.PIPE, stderr=xlog, text=True)
        try:
            assert select.select([xvfb.stdout], [], [], 10)[0], 'Xvfb readiness timeout'
            display = xvfb.stdout.readline().strip()
            assert display.isdigit(), f'Xvfb failed: {display}'
            os.environ['DISPLAY'] = ':' + display
            print('private Xvfb DISPLAY', os.environ['DISPLAY'], flush=True)
            session()
        finally:
            stop(xvfb)

def session():
    with (
        (ROOT / 'broker.log').open('w') as brokerlog,
        (ROOT / 'a11y.log').open('w') as a11ylog,
        (ROOT / 'launch.log').open('w') as app_log,
    ):
        broker = subprocess.Popen(['gnome-keyring-daemon', '--foreground', '--unlock', '--components=secrets'], stdin=subprocess.PIPE, stdout=brokerlog, stderr=subprocess.STDOUT)
        broker.stdin.write(b'synthetic-isolated-profile\n')
        broker.stdin.close()
        bus = subprocess.Popen([accessibility_launcher(), '--launch-immediately'], stdout=a11ylog, stderr=subprocess.STDOUT)
        app = None
        try:
            subprocess.run(['gdbus', 'wait', '--session', '--timeout', '10', 'org.freedesktop.secrets'], check=True, timeout=12)
            subprocess.run(['gdbus', 'wait', '--session', '--timeout', '10', 'org.a11y.Bus'], check=True, timeout=12)
            print('Private accessibility bus available', flush=True)
            assert Atspi.init() == 0, 'AT-SPI init failed'
            rollback = sys.argv[1:] == ['--rollback']
            installed = sys.argv[1:] == ['--installed-rollback']
            deb_rollback = installed or sys.argv[1:] == ['--deb-rollback']
            if sys.argv[1:] and not (rollback or deb_rollback):
                raise ValueError('Unexpected interaction mode')
            plan = phases(rollback or deb_rollback)
            # Snapshot the verified payloads before either launcher can run.
            def digest(path):
                with path.open('rb') as handle:
                    return hashlib.file_digest(handle, 'sha256').digest()

            if deb_rollback:
                targets = json.loads((ROOT / 'deb-targets.json').read_text())
                binaries = {
                    name: ROOT / name / 'opt/patina' / targets[name]['binary']
                    for name, _ in plan
                }
                expected_hashes = {name: digest(path) for name, path in binaries.items()}
                for name, expected in expected_hashes.items():
                    if expected.hex() != targets[name]['sha256']:
                        raise RuntimeError(f'Snapshot hash mismatch for {name}')
            else:
                binaries = {name: ROOT / name / 'opt/patina/patina' for name, _ in plan}
                expected_hashes = {name: digest(path) for name, path in binaries.items()}
            current = baseline = None
            for package, phase in plan:
                if installed:
                    binaries[package] = Path('/opt/patina') / targets[package]['binary']
                    if package != current:
                        install(ROOT / f'{package}.deb', binaries[package], targets[package]['sha256'])
                        current = package
                elif deb_rollback:
                    alias = ROOT / 'current'
                    alias.unlink(missing_ok=True)
                    alias.symlink_to(ROOT / package / 'opt')
                print('PHASE', phase, flush=True)
                app_log.seek(0)
                app_log.truncate()
                app = subprocess.Popen(['/usr/bin/patina' if installed else str(ROOT / package / 'usr/bin/patina')], stdout=app_log, stderr=subprocess.STDOUT)

                def ready():
                    assert app.poll() is None, f'app exited {app.poll()}'
                    log = (ROOT / 'launch.log').read_text()
                    return all(marker in log for marker in (
                        'iptv startup: rust root',
                        'iptv startup: settings loaded',
                        'iptv startup: store opened',
                        'iptv mpv: rendering through GTK',
                        'iptv startup: splash hidden',
                    ))
                wait(ready, 'app startup')
                running = Path(f'/proc/{app.pid}/exe')
                if not running.samefile(binaries[package]) or digest(running) != expected_hashes[package]:
                    raise RuntimeError(f'Unexpected executable launched for {phase}')
                print('RUNNING_SHA256=' + expected_hashes[package].hex(), flush=True)
                desktop = Atspi.get_desktop(0)
                wait(lambda: desktop.get_child_count() > 0, 'AT-SPI app')
                print('INTERACTION_READY', flush=True)
                exercise(desktop, app, phase)
                closer = XInput()
                try:
                    if app.poll() is not None:
                        raise RuntimeError('App exited before the close request')
                    closer.request_close(app.pid)
                    status = app.wait(timeout=12)
                    if status:
                        raise RuntimeError(f'Unclean application exit: {status}')
                finally:
                    closer.close()
                log = (ROOT / 'launch.log').read_text()
                for marker in ('panicked at', 'storage initialization failed', 'fatal', 'migration failed',
                               'failed to migrate', 'failed to deserialize', 'deserialization error'):
                    if marker in log.lower():
                        raise RuntimeError(f'Unexpected error during {package} launch: {marker}')
                if phase != 'import':
                    saved = json.loads(SETTINGS_PATH.read_text())['global']
                    expected = EDITED.get(phase, INITIAL[phase])
                    if saved['appearance.ui_transparency'] != expected or saved['appearance.accent'] != 'amber':
                        raise RuntimeError(f'Unexpected settings after {phase} shutdown')
                print('CLEAN_EXIT', package, flush=True)
                if installed:
                    baseline = check_store(read_store(STORE_PATH, store_key()), baseline)
                    print('STORE', json.dumps(baseline), flush=True)
                wait(lambda: desktop.get_child_count() == 0, 'app accessibility removal')
        except Exception:
            print((ROOT / 'launch.log').read_text(), flush=True)
            raise
        finally:
            if app:
                stop(app)
            stop(bus)
            stop(broker)


if __name__ == '__main__':
    main()
