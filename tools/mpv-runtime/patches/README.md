# Native relay capability

These local FFmpeg changes are retained with the corresponding source archive
and included in each runtime's recipe digest. They are independent of the HLS
URI rewriter.

A client opts a stream into the guard using `patina_http_prefix` in both
`stream-lavf-o` and `demuxer-lavf-o`. It must check the advertised
`patina-relay-guard-v1` protocol first and keep `demuxer-lavf-propagate-opts`
enabled. The marker protocol cannot open a resource.

The format context keeps the prefix for nested opens, including callers with
no option dictionary. URL contexts inherit it into encrypted segments. Guarded
IO permits the local HTTP capability and its internal TCP transport; other
protocols and addresses fail before connecting. HTTP checks every redirect and
reconnect before opening a transport. Guarded local HTTP bypasses inherited
proxies without changing the process environment.

Desktop builds explicitly disable mpv's libcurl backend and validate that
configuration: guarded IO must use this patched Lavf implementation. The iOS
build (`../../mpv-runtime-ios/build.py`) applies the same patches to its
Libavformat and runs the guard check on the arm64 simulator.

`relay_guard.py` serves only generated loopback fixtures and passes raw HLS to
the native player, deliberately bypassing the rewriter. It checks ordinary and
AES playback, refused foreign keys/segments, redirects, foreign protocols and
other sessions under several inherited proxy environments. Forbidden and proxy
servers must accept zero connections. `--baseline` reproduces the old native
bypass using a stock runtime; it is not a passing guard check.

## DASH and libxml2

The DASH demuxer releases each MPD document after parsing. Global libxml2
cleanup belongs to process shutdown and is unsafe while other player surfaces
are using the parser. The patch drops the per-manifest global cleanup.

Live DASH keeps the segment number absolute across rolling MPDs and converts
it to a relative index only while traversing the timeline. Refreshes use a
monotonic clock and the MPD update period, with a one-second floor. Polling at
the edge waits interruptibly and counts attempts only when a new MPD can be
fetched.

The pinned libxml2 tarball already carries its release version. Its Meson
recipe uses that version directly so the offline build needs no Git executable
and does not inherit a Git description from the surrounding workspace.
