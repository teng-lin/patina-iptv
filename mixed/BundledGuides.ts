// The reviewed guides inside every desktop and Android build. The bundler keeps each one unevaluated
// until its import runs, so a guide that throws cannot stop the shell.
// crates/iptv-app/build.rs checks the files and versions against guides.json.
type BundledGuide = Readonly<{ id: string; title: string; version: string; load: () => Promise<unknown> }>;

export const guides: readonly BundledGuide[] = [
  { id: "cinema", title: "Cinema", version: "0e1ed0a4ef94", load: () => import("./guides/cinema.js") },
  { id: "uhf", title: "UHF", version: "f86bc3df5632", load: () => import("./guides/uhf.js") },
];
