// The reviewed guides inside every desktop and Android build. The bundler keeps each one unevaluated
// until its import runs, so a guide that throws cannot stop the shell.
// crates/iptv-app/build.rs checks the files and versions against guides.json.
type BundledGuide = Readonly<{ id: string; title: string; version: string; load: () => Promise<unknown> }>;

export const guides: readonly BundledGuide[] = [
  { id: "cinema", title: "Cinema", version: "5d1a14d1d4f8", load: () => import("./guides/cinema.js") },
  { id: "uhf", title: "UHF", version: "f5ff91ae16b4", load: () => import("./guides/uhf.js") },
];
