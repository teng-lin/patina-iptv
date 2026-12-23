// Stands in for the native rail and storage. mixed/test-plugin-pages.py points Destinations.tsx and
// Rail.tsx here. App.tsx imports this before them.
import { signal } from "nsh";
import type { RailCommand, RailFrame } from "../../native";

export const rail = signal({
  surface: 0, mount: 1, version: 1, expanded: true, canNavigate: true, destination: 0, rows: [],
  gap: 8, margin: 2, padding: 8, radius: 6, iconSize: 20, textSize: 16, fontFamily: "",
} as RailFrame);

const saved = new Map<string, string>();
let written = Promise.resolve();
export let finishSaves = () => {};
/** Holds back saves, as a slow disk does, until `finishSaves`. */
export function holdSaves() {
  written = new Promise((resolve) => { finishSaves = resolve; });
}

Object.assign(globalThis, {
  patinaDesktop: {
    RailPilot: {
      // Rust accepts a page by putting its ticket in the rail frame.
      openDestination: ({ action }: RailCommand) => rail.set({ ...rail(), destination: action }),
      closeDestination: () => rail.set({ ...rail(), destination: 0 }),
    },
    GuideHeaderPilot: {},
    Storage: {
      getItem: async (key: string) => saved.get(key) ?? null,
      setItem: async (key: string, value: string) => {
        await written;
        saved.set(key, value);
      },
    },
  },
});
