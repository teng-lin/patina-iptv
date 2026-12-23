import { liveSender } from "./slotCommands";
import type { Destination } from "./DestinationSDK";
import type { Views } from "./ViewSDK";
import { cleanup, signal, View, type JSX } from "nsh";
import type { Screens, Palette } from "./ScreenSDK";
import { PATINA_THEME } from "./settingsTheme";

const names = ["movies", "shows", "recordings", "guide"] as const;
type Name = (typeof names)[number];
const screens: Partial<{ [K in Name]: Screens[K] }> = {};
const views: Partial<{ [K in Name]: Views[K] }> = {};
// A fresh identity also fences reinstalling the same renderer function.
const registrations = new Map<Name, object>();

export function slotSender(name: Name, send: (code: number) => void) {
  const registration = registrations.get(name);
  return liveSender(
    send,
    () => registration !== undefined && registrations.get(name) === registration,
  );
}

let publish: (() => void) | undefined;
export const palette: Palette = Object.freeze({
  accent: PATINA_THEME.focusedCell,
  text: PATINA_THEME.listText,
  muted: PATINA_THEME.secondaryText,
  background: "#141C21",
});

let extensions: Destination[] = [];
export function destinations() {
  return extensions;
}

function enabled() {
  return names
    .filter((name) => screens[name] || views[name])
    .map((name) => (views[name] ? "full-" + name : name))
    .concat(extensions.map((d) => "extension-" + d.id))
    .join(",");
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
  const item = module as { api?: number; screens?: Screens; views?: Views };
  if (item?.api === 6) {
    const bundle = module as {
      destinations?: Record<string, Destination>;
      lineup?: Views["guide"];
    };
    const known = new Set<string>();
    extensions = Object.values(bundle.destinations ?? {})
      .filter((d) => {
        if (
          !d ||
          typeof d.id !== "string" ||
          !/^[a-z][a-z0-9-]{0,31}$/.test(d.id) ||
          known.has(d.id) ||
          typeof d.title !== "string" ||
          !d.title.trim() ||
          d.title.length > 48 ||
          typeof d.render !== "function" ||
          !Array.isArray(d.items) ||
          d.items.length > 100 ||
          (d.source === "lineup" && typeof bundle.lineup !== "function")
        )
          return false;
        known.add(d.id);
        return true;
      })
      .slice(0, 4);
    if (extensions.some((d) => d.source === "lineup") && bundle.lineup) {
      views.guide = bundle.lineup;
      registrations.set("guide", {});
    }
    publish?.();
    return;
  }
  if (item?.api === 5 && item.views) {
    const accepted = names.filter(
      (name) => typeof item.views?.[name] === "function",
    );
    for (const name of accepted) {
      Object.assign(views, { [name]: item.views[name] });
      registrations.set(name, {});
    }
    publish?.();
    return;
  }
  if (item?.api !== 4 || !item.screens) return;
  const accepted = names.filter(
    (name) => typeof item.screens?.[name] === "function",
  );
  for (const name of accepted) {
    Object.assign(screens, { [name]: item.screens[name] });
    registrations.set(name, {});
  }
  publish?.();
}

export function screen<K extends Name>(
  name: K,
  draw: (fn: NonNullable<Screens[K]>) => JSX.Element | null,
) {
  const registration = registrations.get(name);
  return renderSlot(screens[name], draw, "screen-" + name, () => {
    if (registrations.get(name) !== registration) return;
    registrations.set(name, {});
    delete screens[name];
  });
}

export function fullView<K extends Name>(
  name: K,
  draw: (fn: NonNullable<Views[K]>) => JSX.Element | null,
) {
  const registration = registrations.get(name);
  return renderSlot(views[name], draw, "full-" + name, () => {
    if (registrations.get(name) !== registration) return;
    registrations.set(name, {});
    delete views[name];
  });
}

function renderSlot<T>(
  fn: T | undefined,
  draw: (fn: NonNullable<T>) => JSX.Element | null,
  id: string,
  withdraw: () => void,
) {
  if (!fn) return null;
  try {
    const content = draw(fn);
    if (content)
      return (
        <View testID={id} style={{ flex: 1, minHeight: 0 }}>
          {content}
        </View>
      );
  } catch {
    // Withdrawal is scoped to this collection. Do not log private frame values.
  }
  withdraw();
  // Avoid mutating the render tree while its children are being evaluated.
  queueMicrotask(() => publish?.());
  return null;
}

export function action(send: (code: number) => void, code: number) {
  return code ? () => send(code) : undefined;
}
