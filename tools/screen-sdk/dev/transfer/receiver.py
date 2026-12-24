"""Offline gallery receiver prototype. No plugin execution or activation."""
import argparse
from contextlib import contextmanager
import hashlib
import io
import json
import os
from pathlib import Path
import re
import secrets
import signal
import socket
import socketserver
import stat
import subprocess
import sys
import tempfile
import termios
import time
import zipfile
from http.server import BaseHTTPRequestHandler

HERE = Path(__file__).resolve().parent
CATALOG = HERE.parent / "gallery.json"
CATALOG_PIN = "8429818723997ddbebcf78ac81dad0e9b48d7073c479987327c7a34e73f1ef96"
ENABLED = {"lab.cinema": "cinema", "lab.uhf": "uhf"}
LIMIT = 2 * 1024 * 1024
TTL = 120
HEADER = b"""<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Send a reviewed guide</title><style>
body{color:#f4f6fa;background:#121723;font:1rem/1.5 system-ui;max-width:28rem;margin:8vh auto;padding:1.2rem}
h1{line-height:1.15}p{color:#cad2df}input,button{font:inherit;width:100%;box-sizing:border-box;
padding:.8rem;background:#232c41;color:inherit;border:1px solid #91a1bc;border-radius:.7rem}
button{background:#cbf6df;color:#10271c;font-weight:bold}button:focus,input:focus{outline:3px solid #74dfef}
</style>"""
PAGE = HEADER + b"""<h1>Send a reviewed guide</h1>
<p>Choose cinema.zip or uhf.zip. Confirm on the receiver after sending.</p>
<form><label>Pairing code <input required autocapitalize="none" spellcheck="false" autocomplete="off" pattern="[a-f0-9]{12}" minlength="12" maxlength="12"></label>
<p><input aria-label="Guide ZIP" type=file accept=".zip" required></p><button>Send once</button></form>
<p role=status></p><script>
const form=document.querySelector('form'), statusLine=document.querySelector('[role=status]');
if (form && statusLine) form.onsubmit=async e=>{
 e.preventDefault();
 const file=document.getElementsByTagName("input")[1]?.files?.[0];
 if(!file || !file.size || file.size>2097152){statusLine.textContent='Choose a ZIP up to 2 MiB.';return}
 const code=document.getElementsByTagName("input")[0]?.value;
 if(!code) return;
 form.reset(); statusLine.textContent='Check the receiver for approval.';
 try {
   const response=await fetch('/transfer',{method:'POST',headers:{
     'Content-Type':'application/zip','X-Pair':code},body:file,redirect:'error'});
   statusLine.textContent=response.ok?'Approved. Choose the guide on the receiver.':'Rejected. Check the receiver.';
 } catch {statusLine.textContent='Connection ended. Check the receiver.'}
};
</script>"""


PHONE_PAGE = HEADER + b"""<h1>Suggest a TV guide</h1>
<p>Enter the code on the TV and choose one guide. Approve on the TV within two minutes.</p>
<form><label>Pairing code <input required autocapitalize="none" spellcheck="false"
 autocomplete="off" pattern="[a-f0-9]{12}" maxlength="12"></label>
<p><button value="lab.cinema">Suggest Cinema</button></p>
<p><button value="lab.uhf">Suggest UHF</button></p></form>
<p role="status" aria-live="polite"></p><script>
const form=document.querySelector('form'), message=document.querySelector('[role=status]');
form.onsubmit=async event=>{
 event.preventDefault();
 const guide=event.submitter?.value, code=form.querySelector('input').value;
 if(!guide || !code) return;
 form.reset();
 message.textContent='Check the TV for approval.';
 try {
   const response=await fetch('/suggest',{method:'POST',redirect:'error',credentials:'omit',
     headers:{'Content-Type':'text/plain','X-Pair':code},body:guide});
   message.textContent=response.ok?'Approved. Select the guide in TV Settings.':'Rejected. Check the TV.';
 } catch {message.textContent='Connection ended. Check the TV.'}
};
</script>"""


def digest(data):
    return hashlib.sha256(data).hexdigest()


def unique(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("duplicate key")
    return obj


def load_catalog():
    with CATALOG.open("rb") as stream:
        data = stream.read(65537)
    if len(data) > 65536 or digest(data) != CATALOG_PIN:
        raise ValueError("reviewed catalog changed")
    return json.loads(data, object_pairs_hook=unique)


def verify(raw, catalog):
    if not 0 < len(raw) <= LIMIT or catalog["schema"] != 1:
        raise ValueError("invalid envelope")
    checksum = digest(raw)
    item, = [p for p in catalog["plugins"]
             if p["id"] in ENABLED and p["archiveSha256"] == checksum]
    # Only open a byte-identical, locally reviewed archive.
    with zipfile.ZipFile(io.BytesIO(raw)) as archive:
        if sorted(i.orig_filename for i in archive.infolist()) != ["Plugin.js", "manifest.json"]:
            raise ValueError("wrong members")

        def member(name, limit):
            info = archive.getinfo(name)
            if (not 0 < info.file_size <= limit or info.flag_bits & 1
                    or stat.S_IFMT(info.external_attr >> 16) not in (0, stat.S_IFREG)
                    or info.compress_type not in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED)):
                raise ValueError("invalid member")
            with archive.open(info) as stream:
                data = stream.read(limit + 1)
            if len(data) != info.file_size:
                raise ValueError("unexpected size")
            return data

        manifest = json.loads(member("manifest.json", 65536).decode(), object_pairs_hook=unique)
        if (manifest != {k: item[k] for k in ("id", "api", "sha256")}
                or type(manifest["api"]) is not int or manifest["api"] != 5):
            raise ValueError("wrong manifest")
        code = member("Plugin.js", LIMIT)
        if len(raw) != item["bytes"] or digest(code) != item["sha256"]:
            raise ValueError("wrong code")
        return item, code


def save(root, code):
    root.mkdir(mode=0o700, exist_ok=True)
    info = root.lstat()
    if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.getuid() or info.st_mode & 0o077:
        raise ValueError("unsafe cache")
    with tempfile.TemporaryDirectory(dir=root) as directory:
        stage = Path(directory) / "blob"
        stage.write_bytes(code)
        stage.chmod(0o600)
        stage.replace(root / (digest(code) + ".js"))


class Pair:
    def __init__(self, catalog, root, approve, *, phone=False):
        if phone and root is not None:
            raise ValueError("phone suggestions cannot write a cache")
        self.phone = phone
        self.code = secrets.token_hex(6)
        self.expires = time.monotonic() + TTL
        self.catalog, self.root, self.approve = catalog, root, approve
        self.attempts = 5
        self.used = False
        self.selection = None

    def live(self):
        return not self.used and self.attempts > 0 and time.monotonic() < self.expires

    def accept(self, token, stream, size):
        # The receiver serializes requests. Burn a matched code before reading.
        if not self.live():
            return False
        if not secrets.compare_digest(self.code, token):
            self.attempts -= 1
            return False
        self.used = True
        if self.phone and size not in {len(key) for key in ENABLED}:
            return False
        if not 0 < size <= LIMIT:
            return False
        raw = stream.read(size)
        if len(raw) != size or time.monotonic() >= self.expires:
            return False
        if self.phone:
            guide = raw.decode("ascii")
            if guide not in ENABLED or self.catalog["schema"] != 1:
                return False
            item, = [p for p in self.catalog["plugins"] if p["id"] == guide]
            if type(item["api"]) is not int or item["api"] != 5:
                return False
        else:
            item, code = verify(raw, self.catalog)
        if (time.monotonic() >= self.expires or not self.approve(item)
                or time.monotonic() >= self.expires):
            return False
        if not self.phone and self.root is not None:
            save(self.root, code)
        self.selection = ENABLED[item["id"]]
        return True


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def send_error(self, code, *args):
        # Never reflect malformed request lines or credentials.
        self.reply(code)

    def reply(self, status, data=b"", mime="text/plain"):
        self.close_connection = True
        self.send_response(status)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("Referrer-Policy", "no-referrer")
        self.send_header("Content-Security-Policy", "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; "
                         "connect-src 'self'; frame-ancestors 'none'; form-action 'none'; base-uri 'none'")
        self.end_headers()
        self.wfile.write(data)

    def local(self):
        peer_ok = (self.client_address == "" if self.server.pair.phone
                   else self.client_address[0] == "127.0.0.1")
        return (peer_ok
                and self.headers.get_all("Host") == [self.server.authority]
                and "Transfer-Encoding" not in self.headers and "Expect" not in self.headers)

    def do_GET(self):
        if self.local() and self.path == "/" and self.server.pair.live():
            return self.reply(200, PHONE_PAGE if self.server.pair.phone else PAGE, "text/html; charset=utf-8")
        self.reply(403)

    def do_POST(self):
        h = self.headers
        route, mime = ("/suggest", "text/plain") if self.server.pair.phone else ("/transfer", "application/zip")
        if (not self.local() or self.path != route
                or h.get_all("Origin") != ["http://" + self.server.authority]
                or h.get_all("Content-Type") != [mime]
                or len(h.get_all("Content-Length", [])) != 1
                or len(h.get_all("X-Pair", [])) != 1
                or not re.fullmatch("[1-9][0-9]{0,6}", h["Content-Length"])
                or not re.fullmatch("[0-9a-f]{12}", h["X-Pair"])):
            return self.reply(403)
        try:
            ok = self.server.pair.accept(h["X-Pair"], self.rfile, int(h["Content-Length"]))
        except (ValueError, OSError, EOFError, zipfile.BadZipFile):
            ok = False
        self.reply(201 if ok else 403)


class Receiver(socketserver.TCPServer):
    def __init__(self, pair, path=None):
        if pair.phone:
            self.address_family = socket.AF_UNIX
            super().__init__(path, Handler)
            # Only the phone listens on this port, via SSH local forwarding.
            port = 49152 + secrets.randbelow(16384)
        else:
            super().__init__(("127.0.0.1", 0), Handler)
            port = self.server_address[1]
        self.pair = pair
        self.timeout = 1
        self.authority = f"127.0.0.1:{port}"

    def receive(self):
        while self.pair.live():
            self.handle_request()

    def get_request(self):
        conn, peer = super().get_request()
        conn.settimeout(5)
        return conn, peer


@contextmanager
def phone_receiver(pair):
    with tempfile.TemporaryDirectory() as directory:
        with Receiver(pair, str(Path(directory) / "guide.sock")) as server:
            yield server


def approve(item, *, phone=False):
    # Discard input queued before the receiver saw the verified identity.
    termios.tcflush(sys.stdin, termios.TCIFLUSH)
    if phone:
        print("Phone suggestion only. No installation or activation.")
    else:
        print("Reviewed ZIP", item["file"], item["archiveSha256"])
    print("Guide", item["id"], "API", item["api"], item["bytes"], "bytes", item["sha256"])
    return input("Type the exact plugin ID to approve, or Enter to refuse > ") == item["id"]


def show_address(url):
    print("Open locally or via a trusted same-port tunnel", url, flush=True)
    try:
        subprocess.run(["qrencode", "-t", "ANSIUTF8", url], check=True, timeout=3)
    except (OSError, subprocess.SubprocessError):
        pass  # The printed URL works without the optional QR encoder.


def expired(*_):
    raise SystemExit("Pairing expired. Check the receiver before trying again.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--phone", action="store_true", help="ID suggestions via a private SSH forward")
    mode.add_argument("--cache-dir", type=Path, help="optional private desktop guide cache")
    args = parser.parse_args()
    if not sys.stdin.isatty():
        raise SystemExit("Receiver requires interactive approval.")
    pair = Pair(load_catalog(), args.cache_dir, lambda item: approve(item, phone=args.phone), phone=args.phone)
    # Bound even a trickling HTTP request or abandoned terminal prompt.
    signal.signal(signal.SIGALRM, expired)
    signal.alarm(TTL)
    with (phone_receiver(pair) if args.phone else Receiver(pair)) as server:
        if args.phone:
            print("On the phone, use SSH local forwarding with -L", server.authority + ":" + server.server_address)
        else:
            print("Desktop cache", args.cache_dir or "disabled")
        show_address("http://" + server.authority + "/")
        print(f"Enter {pair.code} in the sender. Finish within {TTL} seconds.", flush=True)
        server.receive()
    signal.alarm(0)
    if pair.selection is None:
        raise SystemExit("No transfer approved.")
    print("Approved. In Settings → Plugins choose", pair.selection)


if __name__ == "__main__":
    main()
