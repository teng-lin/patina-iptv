#!/usr/bin/env python3
"""Run the actual Patina guide with synthetic channels in isolated temporary storage."""
import argparse
import functools
import http.server
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tempfile
import threading

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))
from tools import preview_bundle  # noqa: E402

UI_BUNDLE_ENV = preview_bundle.UI_BUNDLE_ENV
RENDERERS = preview_bundle.RENDERERS
RENDERER_CONFIG = preview_bundle.RENDERER_CONFIG


def prepare_ui_bundle(renderer, ui_bundle, no_build, platform_name, temporary):
    return preview_bundle.prepare_ui_bundle(
        renderer,
        ui_bundle,
        no_build,
        target=Path(temporary) / "ui-bundles" / renderer / "bundle.js",
        tool_name="preview-guide-windows",
        platform_name=platform_name,
        root=ROOT,
    )

class QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass

def cargo_target_directory(env):
    metadata = subprocess.run(
        ['cargo', 'metadata', '--format-version', '1', '--no-deps'],
        cwd=ROOT, env=env, check=True, capture_output=True, text=True,
    )
    target = Path(json.loads(metadata.stdout)['target_directory'])
    return (ROOT / target).resolve()

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--no-build', action='store_true')
    parser.add_argument('--walkthrough', action='store_true')
    parser.add_argument('--pip', action='store_true', help='Use compact PiP for each walkthrough player')
    parser.add_argument('--renderer', choices=RENDERERS, default='mixed-screens', help='UI renderer for the preview (default: mixed-screens)')
    parser.add_argument('--ui-bundle', default=None, help='Pre-built .js UI bundle for --renderer mixed-screens')
    args = parser.parse_args()
    if args.pip and not args.walkthrough:
        parser.error('--pip requires --walkthrough')
    if args.renderer == 'rust' and args.ui_bundle is not None:
        parser.error('--ui-bundle cannot be combined with --renderer rust')
    platforms = {'linux': 'linux', 'darwin': 'macos', 'win32': 'windows'}
    if sys.platform not in platforms:
        raise SystemExit('This prototype runs on Linux, macOS and Windows.')
    platform = platforms[sys.platform]
    if platform == 'windows':
        # tools/fetch-mpv-windows.ps1 puts the pinned runtime here.
        runtime = Path(os.environ.get('IPTV_RS_MPV_LIB_DIR', ROOT / 'target/mpv')).resolve()
        library = 'libmpv-2.dll'
    else:
        runtime = Path(os.environ.get('IPTV_RS_MPV_LIB_DIR',
                                      ROOT / f'target/mpv-runtime-{platform}/lib')).resolve()
        library = 'libmpv.2.dylib' if platform == 'macos' else 'libmpv.so.2'
    if not (runtime / library).exists():
        raise SystemExit(f'Fetch the pinned {platform} player runtime first; see README.md, '
                         'or set IPTV_RS_MPV_LIB_DIR to its lib directory.')
    if not all((ROOT / f'fixtures/hls/ch{i}/index.m3u8').exists() for i in range(3)):
        raise SystemExit('Generate synthetic streams first: bash tools/make-hls-fixtures.sh')
    temporary = ROOT / 'target/patina-test-tmp'
    temporary.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, TMPDIR=str(temporary), IPTV_RS_MPV_LIB_DIR=str(runtime),
               LIBRARY_PATH=str(runtime))
    if platform == 'windows':
        # The DLL loads from PATH; the sound plays, to tell windows apart.
        env['PATH'] = f"{runtime}{os.pathsep}{env.get('PATH', '')}"
    else:
        env['IPTV_RS_AUDIO'] = 'null'
        env['DYLD_LIBRARY_PATH' if platform == 'macos' else 'LD_LIBRARY_PATH'] = str(runtime)
    ui_bundle = prepare_ui_bundle(args.renderer, args.ui_bundle, args.no_build, platform, temporary)
    if ui_bundle is not None:
        env[UI_BUNDLE_ENV] = str(ui_bundle)
    else:
        env.pop(UI_BUNDLE_ENV, None)
    if not args.no_build:
        features = RENDERER_CONFIG[args.renderer]['features']
        subprocess.run(['cargo', 'build', '--locked', '-p', 'iptv-app', '--features', features, '--example', 'guide_window_preview'], cwd=ROOT, env=env, check=True)
    target = cargo_target_directory(env)
    executable = 'guide_window_preview.exe' if platform == 'windows' else 'guide_window_preview'
    binary = (target / 'debug/examples' / executable).resolve()
    if platform == 'macos':
        # A private app bundle gives native inspection tools an unambiguous
        # app identity. Execute it directly so the isolated HOME and DYLD
        # environment reach it; never launch an installed Patina copy.
        contents = target / 'guide-window-preview.app/Contents'
        executable = contents / 'MacOS/guide_window_preview'
        executable.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(binary, executable)
        with (contents / 'Info.plist').open('wb') as info:
            plistlib.dump({'CFBundleIdentifier': 'com.hantekllc.iptvrs.guidepreview',
                          'CFBundleExecutable': executable.name,
                          'CFBundleName': 'Patina Synthetic Preview',
                          'CFBundlePackageType': 'APPL',
                          'NSHighResolutionCapable': True}, info)
        binary = executable.resolve()
    server = http.server.ThreadingHTTPServer(('127.0.0.1',18091),functools.partial(QuietHandler,directory=str(ROOT/'fixtures/hls')))
    threading.Thread(target=server.serve_forever,daemon=True).start()
    with tempfile.TemporaryDirectory(prefix='guide-windows-',dir=temporary) as home:
        # Windows keeps Patina's storage in LOCALAPPDATA (NSH's own data in
        # APPDATA), the other desktops under HOME: all point at this
        # temporary folder. Windows still records the app's notification
        # identity for the current user.
        env.update(HOME=home, LOCALAPPDATA=home, APPDATA=home)
        if args.walkthrough:
            env['PATINA_GUIDE_WINDOW_WALKTHROUGH']='1'
        subprocess.run([str(binary),'seed'],env=env,check=True)
        if args.walkthrough:
            keys = json.loads((Path(home) / 'demo-channel-keys.json').read_text())
            env['PATINA_GUIDE_SECOND_KEY'] = keys[1]
            env['PATINA_GUIDE_THIRD_KEY'] = keys[2]
        if args.pip:
            env['PATINA_GUIDE_PIP_WALKTHROUGH'] = '1'
        process = subprocess.Popen([str(binary)],cwd=ROOT,env=env)
        print(f'Synthetic actual-App demo running (PID {process.pid}).',flush=True)
        try:
            process.wait()
        except KeyboardInterrupt:
            process.terminate()
            process.wait()
        finally:
            server.shutdown()
            server.server_close()

if __name__ == '__main__':
    main()
