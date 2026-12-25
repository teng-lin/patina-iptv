import { liveSender } from "./slotCommands";
import type { Destination } from "./DestinationSDK";
import type { GuideOptions, Popups, SectionRail, Views } from "./ViewSDK";
import { batch, cleanup, computed, effect, ErrorBoundary, signal, untracked, View, type JSX } from "nsh";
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
type LibraryName = Exclude<Name, "guide">;
type LibraryFrame<K extends LibraryName> = Parameters<NonNullable<Views[K]>>[0];
/** Optional API 5 companions to views.movies, shows and recordings. */
type MountedViews = { [K in LibraryName]?: (read: () => LibraryFrame<K>) => JSX.Element | null };
// Everything one package draws. A host has one package at a time.
type Installed = {
  screens: Renderers<Screens>;
  views: Renderers<Views>;
  extensions: readonly Destination[];
  mountedGuide?: GuideOptions["mountedGuide"];
  mountedViews?: MountedViews;
  catalogs?: readonly string[];
  backdrop?: boolean;
  corner?: boolean;
  shelf?: boolean;
  rail?: NonNullable<GuideOptions["sectionRail"]>;
  railHidden?: boolean;
  posters?: boolean;
  popups?: Popups;
  topMenu?: boolean;
  fills?: boolean;
  directReturn?: boolean;
  theme?: Destination["theme"];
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

/** The colors a package publishes for host pages beside its guide. */
export function guideTheme() {
  extensionRedraw();
  return installed.views.guide ? installed.theme : undefined;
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
  // A failure belongs to the package that drew, not to its successor.
  const owner = hooks;
  let live = true;
  const retire = () => { live = false; };
  cleanup(retire);
  const fail = () => { if (owner) queueMicrotask(owner.failed); };
  return { draw, retire, fail, catalogs: installed.catalogs ?? [], current: () => live && registrations.get("guide") === registration };
}

// Native calls a library renderer again for every frame, which disposes what the
// last call drew. A mounted view lives in a holder owned by the host instead.
// Each call returns the same node and only replaces the offer.
type LibraryPart = "browse" | "detail" | "recordings";
type Offer = (current: () => boolean) => unknown;
type Lease = { name: LibraryName; mount: number; registration: object; live: boolean };
const declined = new WeakSet<object>();

function libraryHolder() {
  const offer = signal<Offer | undefined>(undefined);
  const lease = signal<Lease | undefined>(undefined);
  const node = (
    <View style={{ flex: 1, minHeight: 0 }}>
      {() => {
        const owner = lease();
        return owner ? untracked(() => mountLibrary(owner, lease, offer)) : null;
      }}
    </View>
  );
  return { node, offer, lease };
}
type Holder = ReturnType<typeof libraryHolder>;
let holders: Record<LibraryPart, Holder> | undefined;

function mountLibrary(owner: Lease, lease: Holder["lease"], offer: Holder["offer"]) {
  const { name, registration } = owner;
  const draw = installed.mountedViews?.[name] as ((read: () => unknown) => JSX.Element | null) | undefined;
  if (!draw || registrations.get(name) !== registration) return null;
  let mounted = true;
  cleanup(() => { mounted = false; });
  const live = () => mounted && owner.live && untracked(lease) === owner
    && registrations.get(name) === registration;
  // A replaced lease keeps its last picture until disposal, never the next one's.
  const projection = computed<unknown>((last) => {
    const make = offer();
    if (!make || untracked(lease) !== owner) return last;
    const value: unknown = make(() => live() && untracked(projection) === value);
    return value;
  });
  // Draw the package's snapshot view instead, or roll back a reload that threw.
  const withdraw = (threw: boolean) => {
    if (!mounted || registrations.get(name) !== registration) return null;
    mounted = false;
    declined.add(registration);
    // The snapshot view pages through its titles.
    if (name !== "recordings") installed.posters = false;
    const failed = threw ? hooks?.failed : undefined;
    queueMicrotask(() => {
      if (registrations.get(name) !== registration) return;
      failed?.();
      publish?.();
      redraws[name].set(++revision);
    });
    return null;
  };
  // Bindings run again long after the draw returns, so a frame they cannot
  // read must reach the same fallback as a snapshot view that throws. The draw
  // runs inside the boundary, which then owns every binding it creates.
  return (
    <ErrorBoundary fallback={() => withdraw(true)}>
      {() => untracked(() => {
        const content = draw(projection);
        if (registrations.get(name) !== registration) return null;
        if (!content) return withdraw(false);
        hooks?.drawn();
        return <View testID={"full-" + name} style={{ flex: 1, minHeight: 0 }}>{content}</View>;
      })}
    </ErrorBoundary>
  );
}

/** Call from a native library renderer, before fullView. `make` builds this
 * frame's snapshot and must check `current` before sending a command. Null means
 * no mounted view: draw the snapshot. */
export function mountedLibrary<K extends LibraryName>(
  part: LibraryPart,
  name: K,
  frame: Readonly<{ surface: number; mount: number }>,
  make: (current: () => boolean) => LibraryFrame<K>,
): JSX.Element | null {
  redraws[name]();
  const registration = registrations.get(name);
  // One holder per page, for the main window. Other windows draw snapshots.
  const holder = frame.surface === 0 ? holders?.[part] : undefined;
  if (!holder || !registration || declined.has(registration) || !installed.mountedViews?.[name]) return null;
  let owner = untracked(holder.lease);
  if (!owner || owner.mount !== frame.mount || owner.registration !== registration)
    owner = { name, mount: frame.mount, registration, live: true };
  const held = owner;
  held.live = true;
  batch(() => {
    holder.lease.set(held);
    holder.offer.set(make);
  });
  // Runs before the next frame as well as at the end. Commands stop at once,
  // the view goes only when no frame follows.
  cleanup(() => {
    held.live = false;
    queueMicrotask(() => {
      if (held.live || holders?.[part] !== holder || untracked(holder.lease) !== held) return;
      batch(() => {
        holder.lease.set(undefined);
        holder.offer.set(undefined);
      });
    });
  });
  return holder.node;
}

export function guideBackdrop() {
  return installed.backdrop && !!installed.views.guide;
}

/** Whether that guide leaves the picture in the preview rectangle. */
export function guideCorner() {
  return guideBackdrop() && installed.corner;
}

/** Whether that guide draws the section rail itself, here and in Sports. */
export function guideRail() {
  extensionRedraw();
  return guideBackdrop() && !!installed.mountedGuide && !!installed.rail;
}

/** Whether that rail also stands beside a page at rest, without a key in it. */
export function guideRailAtRest() {
  return guideRail() && !installed.railHidden;
}

/** The guide's own rail, or null for Patina's. A rail that cannot draw is
 * withdrawn everywhere, so Live TV gets the panel back too. */
export function sectionRail(rail: SectionRail): JSX.Element | null {
  const draw = guideRail() ? installed.rail : undefined;
  if (!draw) return null;
  let content: JSX.Element | null = null;
  try {
    content = draw(rail);
  } catch {
    // Do not log private frame values.
  }
  if (content || installed.rail !== draw) return installed.rail === draw ? content : null;
  installed.rail = undefined;
  // Avoid mutating the render tree while its children are being evaluated.
  queueMicrotask(() => {
    publish?.();
    extensionRedraw.set(++revision);
  });
  return null;
}

/** The installed guide's own look for the lists that open over it. */
export function popups(): Popups | undefined {
  extensionRedraw();
  return guideBackdrop() ? installed.popups : undefined;
}

/** The same colors for Patina's own rows of the page for changing the order. */
export function popupColors() {
  const look = popups()?.look;
  const value = (color: string) => parseInt(color.slice(1), 16);
  return look && { panel: value(look.panel), focus: value(look.focus), accent: value(look.accent),
    radius: Math.max(0, Math.min(24, look.radius)) };
}

/** Withdraws one of them after an error, so Patina's opens instead. */
export function withdrawPopup(name: "groups" | "menu", failed: unknown) {
  const own = installed.popups;
  if (!own || own[name] !== failed) return;
  installed.popups = Object.freeze({ ...own, [name]: undefined });
  queueMicrotask(() => {
    publish?.();
    extensionRedraw.set(++revision);
  });
}

function enabled() {
  const { screens, views, extensions } = installed;
  const channelCatalog = (views.guide && installed.catalogs?.includes("channels"))
    || extensions.some(d => d.source === "channels");
  return names
    .filter((name) => screens[name] || views[name])
    .map((name) => (views[name] ? "full-" + name : name))
    .concat(installed.posters ? ["full-posters"] : [])
    .concat(guideBackdrop() ? ["guide-backdrop"] : [])
    .concat(guideCorner() ? ["guide-preview"] : [])
    .concat(guideBackdrop() && installed.shelf ? ["guide-shelf"] : [])
    .concat(guideRail() ? ["guide-rail"] : [])
    .concat(guideBackdrop() && installed.popups ? ["organization-page"] : [])
    .concat(guideBackdrop() && installed.popups?.menu ? ["guide-popups"] : [])
    .concat(guideBackdrop() && installed.topMenu ? ["guide-menu"] : [])
    .concat(installed.fills && views.guide ? ["guide-rows"] : [])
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
  const retained = { browse: libraryHolder(), detail: libraryHolder(), recordings: libraryHolder() };
  holders = retained;
  if (theme) effect(() => {
    const { background, text, muted, accent } = theme();
    if (publish === update) currentPalette.set(Object.freeze({ background, text, muted, accent }));
  });
  cleanup(() => {
    if (holders === retained) holders = undefined;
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

const color = /^#[0-9a-fA-F]{6}$/;
function readPopups(source: Popups | undefined): Popups | undefined {
  const { look, groups, menu } = source ?? {};
  if (!look || typeof look.radius !== "number") return;
  const { panel, text, muted, button, focus, focusText, accent, radius } = look;
  if (![panel, text, muted, button, focus, focusText, accent].every((v) => color.test(v))) return;
  return Object.freeze({
    look: Object.freeze({ panel, text, muted, button, focus, focusText, accent, radius }),
    groups: typeof groups === "function" ? groups : undefined,
    menu: typeof menu === "function" ? menu : undefined,
  });
}

function readPackage(module: unknown): Installed {
  const item = module as {
    api?: number;
    screens?: Screens;
    views?: Views;
    mountedGuide?: GuideOptions["mountedGuide"];
    mountedViews?: MountedViews;
    catalogServices?: unknown;
    guideLayout?: string;
    guidePreview?: string;
    popups?: Popups;
    guideNavigation?: string;
    guideReturn?: string;
    sectionRail?: GuideOptions["sectionRail"];
    sectionRailAtRest?: GuideOptions["sectionRailAtRest"];
    sectionMenu?: GuideOptions["sectionMenu"];
    mediaGrid?: GuideOptions["mediaGrid"];
    guideRows?: GuideOptions["guideRows"];
    extensionTheme?: Destination["theme"];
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
    // The snapshot view stays the fallback, so a mount without one is ignored.
    const { guide: _, ...mounted } = renderers(item.mountedViews as Views | undefined);
    next.mountedViews = Object.fromEntries(
      Object.entries(mounted).filter(([name]) => next.views[name as Name]),
    ) as MountedViews;
    // A channel destination can accompany a replacement guide or the built-in guide.
    // Do not pass the destination's permissions to a mounted guide.
    next.extensions = readExtensions(item.channelDestinations, false)
      .filter(d => d.source === "channels");
    next.posters = item.mediaGrid === "posters" && !!next.mountedViews.movies && !!next.mountedViews.shows;
    next.shelf = item.guideNavigation === "shelf";
    next.directReturn = item.guideReturn === "direct";
    next.theme = item.extensionTheme;
    next.backdrop = item.guideLayout === "backdrop";
    if (next.mountedGuide && typeof item.sectionRail === "function") next.rail = item.sectionRail;
    next.railHidden = item.sectionRailAtRest === "hidden";
    next.topMenu = item.sectionMenu === "top";
    next.fills = item.guideRows === "fill";
    next.corner = next.backdrop && item.guidePreview === "corner";
    if (next.backdrop && next.views.guide) next.popups = readPopups(item.popups);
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
