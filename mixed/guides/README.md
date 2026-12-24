# Bundled guides

Every desktop and Android build embeds Cinema and UHF beside the built-in
guide, as deferred modules of the UI bundle
([`BundledGuides.ts`](../BundledGuides.ts)). The
viewer chooses one under **Settings → General → Layout**. A TV offers the
built-in layout only: it has no Layout row, and it neither loads nor changes a
choice saved for another device. `guides.json` pins each
package's `Plugin.js` by SHA-256 and names the
[patina-plugins](https://github.com/teng-lin/patina-plugins) commit it was
built from. [`bundled_guides.rs`](../../crates/iptv-app/bundled_guides.rs)
checks both files and the offered versions whenever the app crate is built
with the Screens UI, and a mismatch stops it. The app never downloads a guide
or reads one from disk.

To change a guide, check out the reviewed commit and build it with the
pinned kit and tools described in that repository's `src/README.md`:

```sh
python3 -B src/guides.py build cinema ./cinema-view
```

Compare the printed digest with `sha256` for that guide in the same
commit's `src/guides.json`. Then copy `cinema-view/Plugin.js` here as
`cinema.js`, update its commit and digest, and set its version in
`BundledGuides.ts` to the first 12 digits of the digest. Never edit the generated
files. They share the JavaScript engine with the app, so bundle reviewed
code only.
