import { liveSender } from "./slotCommands";
import type { Destination } from "./DestinationSDK";
import type { GuideOptions, Views } from "./ViewSDK";
import { cleanup, effect, signal, View, type JSX } from "nsh";
import type { Screens, Palette } from "./ScreenSDK";
import { PATINA_THEME } from "./settingsTheme";
import type { Hooks } from "./PluginReload";

type ExactKeys<A, B> = [
  Exclude<keyof A, keyof B> | Exclude<keyof B, keyof A>,
] extends [never]
  ? keyof A
  : never;
type Name = ExactKeys<Screens, Views>;
type Renderers<T> = { -readonly [K in Name]?: K extends keyof T ? T[K] : never };
// Everything one package draws. A host has one package at a time.
type Installed = {
  screens: Renderers<Screens>;
  views: Renderers<Views>;
  extensions: readonly Destination[];
  mountedGuide?: GuideOptions["mountedGuide"];
  catalogs?: readonly string[];
  backdrop?: boolean;
  shelf?: boolean;
  directReturn?: boolean;
};
let installed: Installed = { screens: {}, views: {}, extensions: [] };
// Set only while a reloaded package is on screen.
let hooks: Hooks | undefined;
// A fresh identity also fences reinstalling the same renderer function.
const registrations = new Map<Name, object>();
// Single source of truth for slot names and per-slot redraw signals.
// Statically fails if Screens and Views diverge, or if any SDK key is omitted or extra.
function slotRegistry<
  const R extends Record<Name, ReturnType<typeof signal<number>>>,
>(entries: R & Record<Exclude<keyof R, Name>, never>): R {
  return entries;
}
const redraws = slotRegistry({
  movies: signal(0),
  shows: signal(0),
  recordings: signal(0),
  guide: signal(0),
});
const names = Object.keys(redraws) as Name[];
const extensionRedraw = signal(0);
let revision = 0;

export function slotSender(name: Name, send: (code: number) => void) {
  const registration = registrations.get(name);
  return liveSender(
    send,
    () => registration !== undefined && registrations.get(name) === registration,
  );
}

let publish: (() => void) | undefined;
const stock: Palette = Object.freeze({
  accent: PATINA_THEME.focusedCell,
  text: PATINA_THEME.listText,
  muted: PATINA_THEME.secondaryText,
  background: "#141C21",
});

// A desktop experience owns one shell across its windows. Theme changes must
// not revoke commands, rebuild the lineup or re-register a mounted package.
const currentPalette = signal<Palette>(stock);
export const palette: Palette = Object.freeze({
  get background() { return currentPalette().background; },
  get text() { return currentPalette().text; },
  get muted() { return currentPalette().muted; },
  get accent() { return currentPalette().accent; },
});

export function destinations() {
  extensionRedraw();
  return installed.extensions;
}

// A destination-only package has no guide view to confirm its first draw.
export function destinationResult(d: Destination, ok: boolean) {
  if (!hooks || !installed.extensions.includes(d) || installed.views.guide) return;
  if (ok) hooks.drawn();
  else queueMicrotask(hooks.failed);
}

// Called inside fullView, which tracks even same-function reinstallations.
export function guideMount() {
  const draw = installed.mountedGuide;
  const registration = registrations.get("guide");
  if (!draw || !registration) return;
  let live = true;
  const retire = () => { live = false; };
  cleanup(retire);
  const fail = () => { if (hooks) queueMicrotask(hooks.failed); };
  return { draw, retire, fail, catalogs: installed.catalogs ?? [], current: () => live && registrations.get("guide") === registration };
}

export function guideBackdrop() {
  return installed.backdrop && !!installed.views.guide;
}

function enabled() {
  const { screens, views, extensions } = installed;
  const channelCatalog = (views.guide && installed.catalogs?.includes("channels"))
    || extensions.some(d => d.source === "channels");
  return names
    .filter((name) => screens[name] || views[name])
    .map((name) => (views[name] ? "full-" + name : name))
    .concat(guideBackdrop() ? ["guide-backdrop"] : [])
    .concat(guideBackdrop() && installed.shelf ? ["guide-shelf"] : [])
    .concat(installed.directReturn && views.guide ? ["guide-return-direct"] : [])
    .concat(channelCatalog ? ["channel-catalog"] : [])
    .concat(views.guide && installed.catalogs?.includes("media") ? ["media-catalog"] : [])
    .concat(extensions.map((d) => "extension-" + d.id))
    .join(",");
}

// Scope the signal to the mounted host. A late module load or render failure
// must not update a disposed owner.
export function screenSelection(theme?: () => Palette) {
  const selection = signal(enabled());
  const update = () => selection.set(enabled());
  publish = update;
  if (theme) effect(() => {
    const { background, text, muted, accent } = theme();
    if (publish === update) currentPalette.set(Object.freeze({ background, text, muted, accent }));
  });
  cleanup(() => {
    if (publish !== update) return;
    publish = undefined;
    if (theme) currentPalette.set(stock);
  });
  return selection;
}

function renderers<T>(source: T | undefined): Renderers<T> {
  const entries = names
    .map((name) => [name, (source as Record<string, unknown>)?.[name]] as const)
    .filter(([, fn]) => typeof fn === "function");
  return Object.fromEntries(entries) as Renderers<T>;
}

function readExtensions(
  source: Record<string, Destination> | undefined,
  hasLineup: boolean,
) {
  const known = new Set<string>();
  return Object.values(source ?? {})
    .map((d) => Object.freeze({ ...d })) // A new identity closes an open page.
    .filter((d) => {
      if (
        typeof d.id !== "string" ||
        !/^[a-z][a-z0-9-]{0,31}$/.test(d.id) ||
        known.has(d.id) ||
        typeof d.title !== "string" ||
        !d.title.trim() ||
        d.title.length > 48 ||
        typeof d.render !== "function" ||
        !Array.isArray(d.items) ||
        d.items.length > 100 ||
        (d.source === "lineup" && !hasLineup)
      )
        return false;
      known.add(d.id);
      return true;
    })
    .slice(0, 4);
}

function readPackage(module: unknown): Installed {
  const item = module as {
    api?: number;
    screens?: Screens;
    views?: Views;
    mountedGuide?: GuideOptions["mountedGuide"];
    catalogServices?: unknown;
    guideLayout?: string;
    guideNavigation?: string;
    guideReturn?: string;
    destinations?: Record<string, Destination>;
    channelDestinations?: Record<string, Destination>;
    lineup?: Views["guide"];
  } | null | undefined;
  const next: Installed = { screens: {}, views: {}, extensions: [] };
  if (item?.api === 4) next.screens = renderers(item.screens);
  if (item?.api === 5) {
    next.views = renderers(item.views);
    if (next.views.guide && typeof item.mountedGuide === "function")
      next.mountedGuide = item.mountedGuide;
    if (next.mountedGuide && Array.isArray(item.catalogServices)) {
      next.catalogs = Object.freeze(item.catalogServices.filter(s => typeof s === "string"));
    }
    // A channel destination can accompany a replacement guide or the built-in guide.
    // Do not pass the destination's permissions to a mounted guide.
    next.extensions = readExtensions(item.channelDestinations, false)
      .filter(d => d.source === "channels");
    next.shelf = item.guideNavigation === "shelf";
    next.directReturn = item.guideReturn === "direct";
    next.backdrop = item.guideLayout === "backdrop";
  }
  if (item?.api === 6) {
    const guide = item.lineup;
    const hasLineup = typeof guide === "function";
    next.extensions = readExtensions(item.destinations, hasLineup).filter(d => d.source !== "channels");
    if (hasLineup && next.extensions.some((d) => d.source === "lineup"))
      next.views = { guide };
  }
  return next;
}

/** Replaces the whole installed package. Anything the new one does not offer
 * returns to the host, so a module without API 4, 5 or 6 content uninstalls. */
export function installScreens(module: unknown, reload?: Hooks) {
  // Read everything first. If the module throws, the old package stays whole.
  const next = readPackage(module);
  installed = next;
  hooks = reload;
  revision++;
  for (const name of names) {
    if (next.screens[name] || next.views[name]) registrations.set(name, {});
    else registrations.delete(name);
  }
  publish?.();
  extensionRedraw.set(revision);
  for (const name of names) redraws[name].set(revision);
}

export function screen<K extends Name>(
  name: K,
  draw: (fn: NonNullable<Screens[K]>) => JSX.Element | null,
) {
  redraws[name]();
  const fn = installed.screens[name] as Screens[K];
  return renderSlot(name, fn, draw, "screen-" + name, "screens");
}

export function fullView<K extends Name>(
  name: K,
  draw: (fn: NonNullable<Views[K]>) => JSX.Element | null,
) {
  redraws[name]();
  const fn = installed.views[name] as Views[K];
  return renderSlot(name, fn, draw, "full-" + name, "views");
}

function renderSlot<T>(
  name: Name,
  fn: T | undefined,
  draw: (fn: NonNullable<T>) => JSX.Element | null,
  id: string,
  kind: "screens" | "views",
) {
  if (!fn) return null;
  const registration = registrations.get(name);
  let content: JSX.Element | null = null;
  let threw = false;
  try {
    content = draw(fn);
  } catch {
    threw = true;
    // Withdrawal is scoped to this collection. Do not log private frame values.
  }
  // The draw replaced its own package. Its successor draws next.
  if (registrations.get(name) !== registration) return null;
  if (content) {
    hooks?.drawn();
    return (
      <View testID={id} style={{ flex: 1, minHeight: 0 }}>
        {content}
      </View>
    );
  }
  registrations.delete(name);
  delete installed[kind][name];
  // Lineup pages show the guide view's channels, so they leave with it.
  if (kind === "views" && name === "guide")
    installed.extensions = installed.extensions.filter(
      (d) => d.source !== "lineup",
    );
  // A reloaded package that throws gives way to the one it replaced.
  if (threw && hooks) {
    queueMicrotask(hooks.failed);
    return null;
  }
  // Avoid mutating the render tree while its children are being evaluated.
  queueMicrotask(() => {
    publish?.();
    redraws[name].set(++revision);
  });
  return null;
}

export function action(send: (code: number) => void, code: number) {
  return code ? () => send(code) : undefined;
}
