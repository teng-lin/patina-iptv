import { cleanup, signal, View, type JSX } from "nsh";
import type { Screens, Palette } from "./ScreenSDK";
import { PATINA_THEME } from "./settingsTheme";

const names = ["movies", "shows", "recordings", "guide"] as const;
type Name = (typeof names)[number];
const screens: Partial<{ [K in Name]: Screens[K] }> = {};
let publish: (() => void) | undefined;
export const palette: Palette = Object.freeze({
  accent: PATINA_THEME.focusedCell,
  text: PATINA_THEME.listText,
  muted: PATINA_THEME.secondaryText,
  background: "#141C21",
});

function enabled() {
  return names.filter((name) => !!screens[name]).join(",");
}

// Scope the signal to the mounted host. A late module load or render failure
// must not update a disposed owner.
export function screenSelection() {
  const selection = signal(enabled());
  const update = () => selection.set(enabled());
  publish = update;
  cleanup(() => {
    if (publish === update) publish = undefined;
  });
  return selection;
}

export function installScreens(module: unknown) {
  const item = module as { api?: number; screens?: Screens };
  if (item?.api !== 4 || !item.screens) return;
  const accepted = names.filter(
    (name) => typeof item.screens?.[name] === "function",
  );
  for (const name of accepted)
    Object.assign(screens, { [name]: item.screens[name] });
  publish?.();
}

export function screen<K extends Name>(
  name: K,
  draw: (fn: NonNullable<Screens[K]>) => JSX.Element | null,
) {
  const fn = screens[name];
  if (!fn) return null;
  try {
    const content = draw(fn);
    if (content)
      return (
        <View testID={"screen-" + name} style={{ flex: 1, minHeight: 0 }}>
          {content}
        </View>
      );
  } catch {
    // Withdrawal is scoped to this collection. Do not log private frame values.
  }
  delete screens[name];
  // Avoid mutating the render tree while its children are being evaluated.
  queueMicrotask(() => publish?.());
  return null;
}

export function action(send: (code: number) => void, code: number) {
  return code ? () => send(code) : undefined;
}
