# Transfer a reviewed guide

Run the receiver in an interactive Linux terminal with Python 3.11 or later.
From the repository root, run

```sh
python3 -B tools/screen-sdk/dev/transfer/receiver.py
```

1. Open the printed loopback URL in a local browser. For a separate phone or
   desktop, first establish an authenticated SSH local forward on the sender
   to the trusted receiver. Use the printed port at both ends. For example,
   with port 43210, run `ssh -N -o ExitOnForwardFailure=yes -L 127.0.0.1:43210:127.0.0.1:43210 user@receiver`.
   Verify the server identity and successful forwarding before opening the URL
   or scanning the optional terminal QR (requires local `qrencode`). The QR
   contains only the URL. Close the tunnel when finished.
2. Enter the 12-character code and send the individual reviewed `cinema.zip`
   or `uhf.zip`. The sender needs the exact gallery ZIP. Repacking changes its hash.
3. Check the filename, ID, API, length and hashes on the receiver. Type
   `lab.cinema` or `lab.uhf` exactly as shown to approve. Enter alone refuses.
   Finish within 120 seconds. Five wrong codes or one matched submission end
   the session, including failed verification or refusal. Restart to retry.
4. On Android TV select the corresponding bundled guide (`cinema` or `uhf`)
   in **Settings → Plugins**. The receiver prints a suggestion only. It does
   not install, activate or evaluate code on the TV.

The receiver binds only to IPv4 loopback. Plain HTTP assumes trusted local
endpoints. Never expose it to the LAN. A local client can occupy the single
request slot. A lost response may follow approval, so check the terminal.
There is no built-in Android listener, SSH service or remote discovery.

By default the receiver writes no package. For desktop development only,
`--cache-dir PATH` opts into an atomic write of verified `Plugin.js` bytes
under their SHA-256 filename, compatible with `../gallery.py`. Use a private
directory (0700) under a trusted existing parent. The receiver checks the
pinned sibling gallery catalog and exact archive hash before parsing members.
Review the catalog and both enabled packages before changing the source pin.

Run the isolated synthetic tests with loopback enabled using
`python3 -B tools/screen-sdk/dev/transfer/test_receiver.py`.
