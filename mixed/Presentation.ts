import { signal } from "nsh";
import * as builtIn from "./DefaultUI";

// Each engine has one startup package. Keep the native root and player mounted.
// Late split imports invalidate only clients that read this renderer table.
type Renderers = Pick<typeof builtIn, {
  [K in keyof typeof builtIn]: K extends `Default${string}` | `renderDefault${string}` ? K : never
}[keyof typeof builtIn]>;
const current = signal<Renderers>(builtIn);
const names = Object.keys(builtIn).filter(name => /^(?:Default|renderDefault)/.test(name));

export function presentation(): Renderers {
  return current();
}

export function installPresentation(value: unknown) {
  if (current() !== builtIn) throw new Error("Presentation is fixed at startup");
  if (!value || typeof value !== "object" || Object.keys(value).length !== names.length)
    throw new Error("Incomplete presentation");
  const table = Object.create(null);
  for (const name of names) {
    const fn = Object.getOwnPropertyDescriptor(value, name)?.value;
    if (typeof fn !== "function") throw new Error("Missing renderer " + name);
    table[name] = fn;
  }
  current.set(Object.freeze(table));
}
