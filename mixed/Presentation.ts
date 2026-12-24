import { signal } from "nsh";
import { api, presentation as bundled } from "./BundledDefault";
import type { DefaultPresentation } from "./DefaultUI";

// The bundled plugin is available synchronously, even without a chunk loader.
// Keep only the renderer functions, never a writable reference to the module.
const names = Object.keys(bundled);
function snapshot(value: unknown): DefaultPresentation {
  if (!value || typeof value !== "object" || Reflect.ownKeys(value).length !== names.length)
    throw new Error("Incomplete presentation");
  const table = Object.create(null);
  for (const name of names) {
    const entry = Object.getOwnPropertyDescriptor(value, name);
    if (!entry?.enumerable || typeof entry.value !== "function")
      throw new Error("Missing renderer " + name);
    table[name] = entry.value;
  }
  return Object.freeze(table);
}

if (api !== 7) throw new Error("Incompatible bundled Default");
const original = snapshot(bundled);
const current = signal<DefaultPresentation>(original);
let installing = false;

export function presentation(): DefaultPresentation {
  return current();
}

// A trusted local development package can replace Default once per engine.
// Reflection on a proxy can itself attempt installation.
export function installPresentation(value: unknown) {
  if (installing || current() !== original) throw new Error("Presentation is fixed at startup");
  installing = true;
  try {
    current.set(snapshot(value));
  } finally {
    installing = false;
  }
}
