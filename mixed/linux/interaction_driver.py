"""Private Xvfb input driver. Invoked only by interaction_check.py in bubblewrap."""

import ctypes
import json
import os
import select
import subprocess
import time
from pathlib import Path
import gi
gi.require_version('Atspi', '2.0')
from gi.repository import Atspi

ROOT = Path('/scratch')
SETTINGS_PATH = ROOT / 'home/.local/share/iptv-rs/settings.json'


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

    def close(self):
        self.x.XCloseDisplay(self.d)

def matching(desktop, name, role=None, prefix=False):
    for node in walk(desktop):
        label = node.get_name() or ''
        if (label.startswith(name) if prefix else label == name) and (role is None or node.get_role_name() == role):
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
            return matching(desktop, name, role, prefix)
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
        if phase == 0:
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
        initial = 70 if phase == 2 else 65
        if read_setting() != initial:
            raise RuntimeError(f'Expected stored transparency {initial}')
        click(f'Video showing through screens · {initial} %')
        locate(f'◀  {initial} %  ▶', 'label')
        if initial == 70:
            print('RESTART_EDITOR_VALUE=70', flush=True)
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
        bus = subprocess.Popen(['/usr/lib/at-spi-bus-launcher', '--launch-immediately'], stdout=a11ylog, stderr=subprocess.STDOUT)
        app = None
        try:
            subprocess.run(['gdbus', 'wait', '--session', '--timeout', '10', 'org.freedesktop.secrets'], check=True, timeout=12)
            subprocess.run(['gdbus', 'wait', '--session', '--timeout', '10', 'org.a11y.Bus'], check=True, timeout=12)
            print('Private accessibility bus available', flush=True)
            assert Atspi.init() == 0, 'AT-SPI init failed'
            for phase in range(3):
                app_log.seek(0)
                app_log.truncate()
                app = subprocess.Popen([str(ROOT / 'extract/usr/bin/patina')], stdout=app_log, stderr=subprocess.STDOUT)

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
                desktop = Atspi.get_desktop(0)
                wait(lambda: desktop.get_child_count() > 0, 'AT-SPI app')
                print('INTERACTION_READY', flush=True)
                exercise(desktop, app, phase)
                stop(app)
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
