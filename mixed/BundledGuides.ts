// The reviewed guides inside every desktop and Android build. The bundler keeps each one unevaluated
// until its import runs, so a guide that throws cannot stop the shell.
// crates/iptv-app/build.rs checks the files and versions against guides.json.
type BundledGuide = Readonly<{ id: string; title: string; version: string; load: () => Promise<unknown> }>;

export const guides: readonly BundledGuide[] = [
  { id: "cinema", title: "Cinema", version: "723354b285d1", load: () => import("./guides/cinema.js") },
  { id: "uhf", title: "UHF", version: "596470179ef9", load: () => import("./guides/uhf.js") },
];
