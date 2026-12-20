#!/usr/bin/env python3
"""Generate scannable QR codes (and optionally run local sing-box inbounds)
for testing Patina VPN protocols on a physical phone or tablet.

Examples:
  # LAN Shadowsocks test (no TLS cert required) — prints QR codes and runs sing-box:
  python3 experiments/meow-rs/device-qr.py --host 192.0.2.10 --serve

  # Full LAN protocol test (VMess, VLESS, Hysteria 2, HTTP CONNECT, Shadowsocks)
  # using an ephemeral self-signed cert pinned via SHA-256 CertPin:
  python3 experiments/meow-rs/device-qr.py --host 192.0.2.10 --self-signed --serve

  # Full protocol matrix with a real Mozilla-trusted TLS cert (e.g. Let's Encrypt):
  python3 experiments/meow-rs/device-qr.py --host 198.51.100.10 \\
      --sni vpn.example.test --cert /path/to/fullchain.pem --key /path/to/privkey.pem --serve

  # Print QR codes only (without starting sing-box):
  python3 experiments/meow-rs/device-qr.py --host 192.0.2.10 --protocol ss-aes-256-gcm
"""

import argparse
import base64
import hashlib
import ipaddress
import json
from pathlib import Path
import secrets
import shutil
import ssl
import subprocess
import sys
import tempfile
import uuid

SS_METHODS = [
    ("ss-aes-128-gcm", "aes-128-gcm", 0),
    ("ss-aes-256-gcm", "aes-256-gcm", 0),
    ("ss-chacha20", "chacha20-ietf-poly1305", 0),
    ("ss-2022-aes-128", "2022-blake3-aes-128-gcm", 16),
    ("ss-2022-aes-256", "2022-blake3-aes-256-gcm", 32),
    ("ss-2022-chacha20", "2022-blake3-chacha20-poly1305", 32),
]

TLS_PROTOCOLS = ("vmess", "vless", "hysteria2", "socks5", "http")


def render_qr_terminal(payload: str) -> str:
    try:
        import qrcode

        qr = qrcode.QRCode(border=2)
        qr.add_data(payload)
        qr.make(fit=True)
        matrix = qr.get_matrix()
        lines = []
        for y in range(0, len(matrix), 2):
            top = matrix[y]
            bot = matrix[y + 1] if y + 1 < len(matrix) else [False] * len(top)
            row = []
            for t, b in zip(top, bot):
                # Dark modules on white background using half-blocks (inverted for dark terminals).
                if not t and not b:
                    row.append("\u2588")
                elif not t and b:
                    row.append("\u2580")
                elif t and not b:
                    row.append("\u2584")
                else:
                    row.append(" ")
            lines.append("".join(row))
        return "\n".join(lines)
    except ImportError:
        if shutil.which("qrencode"):
            out = subprocess.run(
                ["qrencode", "-t", "UTF8i", "-m", "2", payload],
                check=True,
                capture_output=True,
                text=True,
            )
            return out.stdout.rstrip("\n")
        return "(install python3-qrcode or qrencode to render terminal QR codes)"


def save_qr_png(payload: str, dest: Path) -> None:
    if shutil.which("qrencode"):
        subprocess.run(["qrencode", "-o", str(dest), "-s", "8", "-m", "2", payload], check=True)
        return
    try:
        import qrcode

        qrcode.make(payload).save(dest)
    except Exception:
        pass


def b64_std(raw: bytes) -> str:
    return base64.b64encode(raw).decode("ascii")


def b64_url(raw: bytes) -> str:
    return base64.urlsafe_b64encode(raw).decode("ascii").rstrip("=")


def build_specs(host: str, base_port: int, dns: str, sni: str | None, cert: str | None, key: str | None, pin: str | None, selected: set[str]):
    entries = []
    inbounds = []
    port = base_port
    shared_uuid = str(uuid.uuid4())
    shared_user = f"patina-{secrets.token_hex(4)}"
    shared_pass = secrets.token_urlsafe(18)
    pin_line = f"CertPin={pin}\n" if pin else ""

    for tag, method, key_len in SS_METHODS:
        p = port
        port += 1
        if selected and tag not in selected and "shadowsocks" not in selected:
            continue
        pw = b64_std(secrets.token_bytes(key_len)) if key_len else secrets.token_urlsafe(18)
        userinfo = b64_url(f"{method}:{pw}".encode("utf-8"))
        uri = f"ss://{userinfo}@{host}:{p}#{tag}"
        conf = f"[Shadowsocks]\nEndpoint={host}:{p}\nMethod={method}\nPassword={pw}\nDNS={dns}\n"
        entries.append((tag, "Shadowsocks", uri, conf))
        inbounds.append({
            "type": "shadowsocks",
            "tag": tag,
            "listen": "::",
            "listen_port": p,
            "method": method,
            "password": pw,
        })

    if sni and cert and key:
        tls_cfg = {"enabled": True, "certificate_path": cert, "key_path": key}

        if not selected or "vmess" in selected:
            p = port
            port += 1
            vmess_json = json.dumps({
                "v": "2",
                "ps": "patina-vmess",
                "add": host,
                "port": str(p),
                "id": shared_uuid,
                "aid": 0,
                "scy": "aes-128-gcm",
                "net": "tcp",
                "type": "none",
                "tls": "tls",
                "sni": sni,
            }, separators=(",", ":")).encode("utf-8")
            uri = f"vmess://{b64_std(vmess_json)}"
            conf = f"[VMess]\nEndpoint={host}:{p}\nServerName={sni}\n{pin_line}UUID={shared_uuid}\nDNS={dns}\n"
            # vmess:// URIs have no standard CertPin field; emit Patina .conf when pinned.
            entries.append(("vmess", "VMess", conf if pin else uri, conf))
            inbounds.append({
                "type": "vmess",
                "tag": "vmess",
                "listen": "::",
                "listen_port": p,
                "users": [{"uuid": shared_uuid}],
                "tls": tls_cfg,
            })

        if not selected or "vless" in selected:
            p = port
            port += 1
            uri = f"vless://{shared_uuid}@{host}:{p}?security=tls&sni={sni}&type=tcp&encryption=none#patina-vless"
            conf = f"[VLESS]\nEndpoint={host}:{p}\nServerName={sni}\n{pin_line}UUID={shared_uuid}\nDNS={dns}\n"
            entries.append(("vless", "VLESS", conf if pin else uri, conf))
            inbounds.append({
                "type": "vless",
                "tag": "vless",
                "listen": "::",
                "listen_port": p,
                "users": [{"uuid": shared_uuid}],
                "tls": tls_cfg,
            })

        if not selected or "hysteria2" in selected:
            p = port
            port += 1
            pin_q = f"&pinSHA256={pin}" if pin else ""
            uri = f"hy2://{shared_pass}@{host}:{p}?sni={sni}{pin_q}#patina-hy2"
            conf = f"[Hysteria2]\nEndpoint={host}:{p}\nServerName={sni}\n{pin_line}Password={shared_pass}\nDNS={dns}\n"
            entries.append(("hysteria2", "Hysteria 2", uri, conf))
            inbounds.append({
                "type": "hysteria2",
                "tag": "hysteria2",
                "listen": "::",
                "listen_port": p,
                "users": [{"password": shared_pass}],
                "tls": tls_cfg,
            })

        if not selected or "http" in selected:
            p = port
            port += 1
            conf = (
                f"[HTTP CONNECT]\nEndpoint={host}:{p}\nServerName={sni}\n{pin_line}"
                f"Username={shared_user}\nPassword={shared_pass}\nDNS={dns}\n"
            )
            entries.append(("http", "HTTP CONNECT", conf, conf))
            inbounds.append({
                "type": "http",
                "tag": "http",
                "listen": "::",
                "listen_port": p,
                "users": [{"username": shared_user, "password": shared_pass}],
                "tls": tls_cfg,
            })

    return entries, inbounds


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--host", required=True, help="Numeric IP reachable by the phone/tablet (LAN or VPS IP)")
    parser.add_argument("--base-port", type=int, default=18100, help="Starting port for generated inbounds")
    parser.add_argument("--dns", default="1.1.1.1", help="Numeric DNS IP embedded in .conf outputs")
    parser.add_argument("--sni", help="Hostname matching --cert (or generated self-signed cert; default: patina.test)")
    parser.add_argument("--cert", help="Path to PEM certificate chain (e.g. Let's Encrypt fullchain.pem)")
    parser.add_argument("--key", help="Path to PEM private key for --cert")
    parser.add_argument("--self-signed", action="store_true",
                        help="Generate an ephemeral self-signed TLS cert and pin its exact SHA-256 via CertPin")
    parser.add_argument("--protocol", action="append", default=[],
                        help="Filter protocol(s): shadowsocks, ss-aes-128-gcm, ss-aes-256-gcm, ss-chacha20, "
                             "ss-2022-aes-128, ss-2022-aes-256, ss-2022-chacha20, vmess, vless, hysteria2, http")
    parser.add_argument("--out-dir", type=Path, help="Optional directory to write .conf files and QR PNGs")
    parser.add_argument("--serve", action="store_true", help="Run sing-box with these inbounds until Ctrl-C")
    args = parser.parse_args()

    try:
        ip = ipaddress.ip_address(args.host)
        if ip.is_loopback or ip.is_unspecified or ip.is_multicast:
            raise ValueError("must be a non-loopback unicast IP reachable by the device")
        ipaddress.ip_address(args.dns)
    except ValueError as err:
        parser.error(f"invalid IP: {err}")

    if args.self_signed and (args.cert or args.key):
        parser.error("--self-signed cannot be combined with --cert/--key")
    has_tls = bool(args.sni and args.cert and args.key)
    if not args.self_signed and any((args.sni, args.cert, args.key)) and not has_tls:
        parser.error("--sni, --cert, and --key must be provided together (or use --self-signed)")

    selected = set(args.protocol)
    with tempfile.TemporaryDirectory() as tmp:
        sni, cert, key, pin = args.sni, args.cert, args.key, None
        if args.self_signed:
            sni = sni or "patina.test"
            cert_path = Path(tmp) / "self.pem"
            key_path = Path(tmp) / "self.key"
            subprocess.run(
                [
                    "openssl", "req", "-x509", "-newkey", "ec",
                    "-pkeyopt", "ec_paramgen_curve:P-256", "-nodes",
                    "-subj", f"/CN={sni}",
                    "-addext", f"subjectAltName=DNS:{sni}",
                    "-days", "1", "-keyout", str(key_path), "-out", str(cert_path),
                ],
                check=True,
                stderr=subprocess.DEVNULL,
            )
            pin = hashlib.sha256(ssl.PEM_cert_to_DER_cert(cert_path.read_text())).hexdigest()
            cert, key = str(cert_path), str(key_path)
            has_tls = True
            print(f"Generated ephemeral self-signed cert for {sni} (CertPin={pin})\n", file=sys.stderr)

        entries, inbounds = build_specs(args.host, args.base_port, args.dns, sni, cert, key, pin, selected)
        if not entries:
            print("No protocols selected. Pass --self-signed or --sni/--cert/--key to enable TLS protocols.", file=sys.stderr)
            return 2

        if not has_tls:
            print("Note: --self-signed / --sni+--cert+--key not provided; showing Shadowsocks only.", file=sys.stderr)
            print("      Use --self-signed for pinned LAN TLS testing, or --cert/--key for Mozilla-trusted certs.\n", file=sys.stderr)

        if args.out_dir:
            args.out_dir.mkdir(parents=True, exist_ok=True)

        for tag, proto, qr_payload, conf in entries:
            print(f"=== {tag} ({proto}) ===")
            print(qr_payload.strip())
            print()
            print(render_qr_terminal(qr_payload.strip()))
            print()
            if args.out_dir:
                (args.out_dir / f"{tag}.conf").write_text(conf)
                save_qr_png(qr_payload.strip(), args.out_dir / f"{tag}.png")

        if args.out_dir:
            print(f"Saved .conf and .png files to {args.out_dir}")

        if not args.serve:
            return 0

        if not shutil.which("sing-box"):
            print("Error: sing-box not found in PATH; install sing-box to use --serve", file=sys.stderr)
            return 1

        config = {
            "log": {"level": "info"},
            "inbounds": inbounds,
            "outbounds": [{"type": "direct", "tag": "direct"}],
        }
        cfg_path = Path(tmp) / "sing-box.json"
        cfg_path.write_text(json.dumps(config, indent=2))
        print(f"Starting sing-box with {len(inbounds)} inbound(s). Scan a QR code in Patina Settings -> VPN. Ctrl-C to stop.")
        proc = subprocess.Popen(["sing-box", "run", "-c", str(cfg_path)])
        try:
            return proc.wait()
        except KeyboardInterrupt:
            proc.terminate()
            proc.wait(timeout=5)
            return 0


if __name__ == "__main__":
    raise SystemExit(main())
