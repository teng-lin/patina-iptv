# Suggest a guide from a phone

Use a trusted phone with a browser and OpenSSH, and a TV-side Linux terminal
with Python 3.11+ and an existing authenticated SSH connection that permits
Unix socket forwarding as the receiver user. This is a development companion.
Android TV has no built-in listener or SSH service.

1. On the TV side, start a two-minute session from the repository root.

   ```sh
   python3 -B tools/screen-sdk/dev/transfer/receiver.py --phone
   ```

2. On the phone, use the exact `-L` argument printed for this session and your
   trusted SSH destination. For example,

   ```sh
   ssh -N -o StrictHostKeyChecking=yes -o ExitOnForwardFailure=yes \
     -L 127.0.0.1:54321:/tmp/tmpExample/guide.sock user@receiver
   ```

   Verify the host key beforehand. If forwarding fails, stop and restart.
   Never share the forward with the LAN. Only the phone opens a loopback port.
   The receiver creates a temporary socket in a private directory.

3. Once connected, open the printed URL on the phone or scan the optional
   terminal QR (local `qrencode`). Enter the separate 12-character code and
   tap **Suggest Cinema** or **Suggest UHF**. Close the tunnel after use.
4. Review the pinned catalog ID, API and digest at the TV terminal. Type
   `lab.cinema` or `lab.uhf` exactly as shown to approve, or Enter to decline.
   In **Settings → Plugins**, select the suggested guide locally. Use **Apply**
   for installed guides or review **Download & apply** and choose **Confirm**
   if offered.

Phone mode accepts only those two IDs. It cannot receive packages, write a
cache, install or activate a guide. The URL contains no code. Five incorrect
codes or one matching submission end pairing, even on refusal or failed ID
verification. Restart to retry. A local client can occupy the request slot.
If the response is lost, check the receiver terminal.

## Desktop ZIP verification

Run the same command without `--phone` and open the loopback URL locally.
Send the exact reviewed `cinema.zip` or `uhf.zip` and confirm the identity in
the terminal. The receiver checks the pinned sibling catalog and archive hash
before parsing members. Review both enabled packages before changing the pin.

Only `--cache-dir PATH` opts into an atomic write of verified `Plugin.js` bytes
under their SHA-256 filename for `../gallery.py`. Use a private directory
(0700) under a trusted existing parent. This option excludes phone mode.

Run synthetic tests in an isolated environment with loopback enabled using
`python3 -B tools/screen-sdk/dev/transfer/test_receiver.py`.
