import { cleanup, computed, signal, untracked, type JSX } from "nsh";
import type { ThemeOptions } from "./theme";
import type { Command } from "./ViewSDK";

/**
 * Compose trusted local modules. An experience declares its destinations,
 * components, themes and the capabilities each part uses. Everything here runs
 * in the plugin's own JavaScript context. Capabilities keep honest modules to
 * what they declared. They are no sandbox: permission stays with the host,
 * which must check every command it hands out.
 */

/** S maps each capability name to the service the host supplies for it. */
export type CapabilityName<S extends object> = Extract<keyof S, string>;

/** Read inside reactive bindings. Never keep a service across a change. */
export type ExperienceContext<S extends object, K extends CapabilityName<S> = CapabilityName<S>> =
  Readonly<{
    /** Undefined once withdrawn, retired, or if this part did not declare it. */
    use: <N extends K>(name: N) => S[N] | undefined;
    live: () => boolean;
  }>;

type Part<S extends object, K extends CapabilityName<S>> = Readonly<{
  /** Same rule as a host destination: a-z, then a-z, 0-9 or -, at most 32. */
  id: string;
  /** Without all of these the part is not offered. */
  needs?: readonly K[];
  /** The part works without these. */
  wants?: readonly K[];
  /** Runs once per mount. Read services in bindings, not in the body. */
  render: (context: ExperienceContext<S, K>) => JSX.Element | null;
}>;
export type ExperienceDestination<S extends object, K extends CapabilityName<S> = CapabilityName<S>> =
  Part<S, K> & Readonly<{ title: string }>;
export type ExperienceComponent<S extends object, K extends CapabilityName<S> = CapabilityName<S>> =
  Part<S, K> & Readonly<{ slot: string }>;
export type ExperienceTheme = Readonly<{ id: string; title: string; options: ThemeOptions }>;

export type Experience<S extends object> = Readonly<{
  schema: 1;
  id: string;
  title: string;
  /** Everything any part may use. A part cannot ask for more. */
  capabilities?: readonly CapabilityName<S>[];
  destinations?: readonly ExperienceDestination<S>[];
  components?: readonly ExperienceComponent<S>[];
  themes?: readonly ExperienceTheme[];
}>;

/** Typed authoring helpers. Each part's context offers only what it declared. */
export function defineExperience<S extends object>() {
  return {
    destination: <const K extends CapabilityName<S> = never>(
      part: ExperienceDestination<S, K>): ExperienceDestination<S> => part,
    component: <const K extends CapabilityName<S> = never>(
      part: ExperienceComponent<S, K>): ExperienceComponent<S> => part,
    experience: (manifest: Experience<S>): Experience<S> => manifest,
  };
}

export type ExperienceIssue = Readonly<{
  code: "invalid" | "duplicate" | "collision" | "capability" | "limit" | "retired";
  path: string;
  message: string;
}>;
export type ExperienceResult<T> =
  | Readonly<{ ok: true; value: T }>
  | Readonly<{ ok: false; issues: readonly ExperienceIssue[] }>;

/** One registration's hold. After replace, only the new hold works. */
export type ExperienceRegistration = Readonly<{
  id: string;
  replace: (manifest: unknown) => ExperienceResult<ExperienceRegistration>;
  /** False if this registration was already removed or replaced. */
  unregister: () => boolean;
}>;

/** A part on offer. Key a mount or a button by this object, never by its id:
 * a replaced or restored part is a new object, and the old one does nothing. */
export type OfferedPart = Readonly<{
  id: string;
  experience: string;
  /** Null when retired or when the part declined or failed to draw. */
  render: () => JSX.Element | null;
  live: () => boolean;
}>;
export type OfferedDestination = OfferedPart & Readonly<{ title: string; open: Command }>;
export type OfferedComponent = OfferedPart & Readonly<{ slot: string }>;
export type OfferedTheme = ExperienceTheme & Readonly<{ experience: string }>;

export type ExperienceOptions<S extends object> = Readonly<{
  /** Every capability this shell understands, granted now or not. */
  capabilities: readonly CapabilityName<S>[];
  /** What the host grants now. An absent or undefined service is withdrawn. */
  grants: () => Partial<S> | undefined;
  /** Runs for a live destination's open command. Navigation belongs there. */
  open?: (destination: OfferedDestination) => void;
  /** Destination IDs the shell keeps for itself. */
  reserved?: readonly string[];
  /** Matches the host rail by default. */
  maxDestinations?: number;
}>;

const ID = /^[a-z][a-z0-9-]{0,31}$/;
const MAX_PARTS = 32;
const PART_KEYS = ["id", "needs", "wants", "render"];
const MANIFEST_KEYS = ["schema", "id", "title", "capabilities", "destinations", "components", "themes"];
const THEME_MODES = ["inherit", "extend", "replace"];

type Kind = "destination" | "component" | "theme";
type Stored = Readonly<{
  kind: Kind;
  id: string;
  title: string;
  slot: string;
  needs: readonly string[];
  uses: ReadonlySet<string>;
  render?: (context: never) => JSX.Element | null;
  options?: ThemeOptions;
}>;
type Installed = Readonly<{ id: string; parts: readonly Stored[] }>;

function record(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** Copies what it accepts, so a later edit to the manifest changes nothing. */
function parse(value: unknown, known: ReadonlySet<string>, path: string, issues: ExperienceIssue[]): Installed {
  const fail = (code: ExperienceIssue["code"], at: string, message: string) => {
    issues.push(Object.freeze({ code, path: path + at, message }));
  };
  const empty: Installed = { id: "", parts: [] };
  if (!record(value)) {
    fail("invalid", "", "Expected an experience object");
    return empty;
  }
  function fields(source: Record<string, unknown>, allowed: readonly string[], at: string) {
    for (const key of Object.keys(source))
      if (!allowed.includes(key)) fail("invalid", at + "." + key, "Unknown field");
  }
  function identifier(source: unknown, at: string) {
    if (typeof source === "string" && ID.test(source)) return source;
    fail("invalid", at, "Use a-z, then a-z, 0-9 or -, at most 32 characters");
    return "";
  }
  function heading(source: unknown, at: string) {
    if (typeof source === "string" && source.trim() && source.length <= 48) return source;
    fail("invalid", at, "Use 1 to 48 characters");
    return "";
  }
  function list(source: unknown, at: string): readonly unknown[] {
    if (source === undefined) return [];
    if (!Array.isArray(source)) {
      fail("invalid", at, "Expected a list");
      return [];
    }
    if (source.length > MAX_PARTS) {
      fail("limit", at, "At most " + MAX_PARTS + " entries");
      return [];
    }
    return source;
  }
  function names(source: unknown, at: string, allowed: ReadonlySet<string>, message: string) {
    return list(source, at).filter((name, i): name is string => {
      if (typeof name === "string" && allowed.has(name)) return true;
      fail("capability", at + "[" + i + "]", message);
      return false;
    });
  }

  fields(value, MANIFEST_KEYS, "");
  if (value.schema !== 1) fail("invalid", ".schema", "Only schema 1 is supported");
  const id = identifier(value.id, ".id");
  heading(value.title, ".title");
  const declared = new Set(names(value.capabilities, ".capabilities", known, "This shell has no such capability"));
  const parts: Stored[] = [];
  function read(kind: Kind, source: unknown, field: string, extra: readonly string[]) {
    const seen = new Set<string>();
    list(source, field).forEach((entry, i) => {
      const at = field + "[" + i + "]";
      if (!record(entry)) {
        fail("invalid", at, "Expected an object");
        return;
      }
      fields(entry, kind === "theme" ? ["id", ...extra] : [...PART_KEYS, ...extra], at);
      const part = identifier(entry.id, at + ".id");
      if (part && seen.has(part)) fail("duplicate", at + ".id", part + " appears twice");
      seen.add(part);
      const base = { kind, id: part, title: kind === "component" ? "" : heading(entry.title, at + ".title"),
        slot: kind === "component" ? identifier(entry.slot, at + ".slot") : "" };
      if (kind === "theme") {
        const options = themeOptions(entry.options);
        if (!options) fail("invalid", at + ".options", "Expected a mode and text or finite number tokens");
        else parts.push(Object.freeze({ ...base, needs: [], uses: new Set<string>(), options }));
        return;
      }
      const undeclared = "List it in the experience's capabilities first";
      const needs = names(entry.needs, at + ".needs", declared, undeclared);
      const wants = names(entry.wants, at + ".wants", declared, undeclared);
      const render = entry.render;
      if (typeof render !== "function") fail("invalid", at + ".render", "Expected a function");
      else parts.push(Object.freeze({ ...base, needs, uses: new Set([...needs, ...wants]),
        render: render as Stored["render"] }));
    });
  }
  read("destination", value.destinations, ".destinations", ["title"]);
  read("component", value.components, ".components", ["slot"]);
  read("theme", value.themes, ".themes", ["title", "options"]);
  return Object.freeze({ id, parts });
}

/** Shape only. createTheme owns token names, completeness and contrast. */
function themeOptions(value: unknown): ThemeOptions | undefined {
  if (!record(value) || Object.keys(value).some(key => key !== "mode" && key !== "tokens")) return;
  const { mode, tokens } = value;
  if (mode !== undefined && !THEME_MODES.includes(mode as string)) return;
  if (tokens === undefined) return Object.freeze({ mode }) as ThemeOptions;
  if (!record(tokens)) return;
  const copy = { ...tokens };
  if (Object.values(copy).some(v => typeof v !== "string" && !Number.isFinite(v))) return;
  return Object.freeze({ mode, tokens: Object.freeze(copy) }) as ThemeOptions;
}

type Offered = OfferedDestination | OfferedComponent | OfferedTheme;

/** Create once per mounted shell. Change registrations from setup or an event
 * handler, never while drawing. Disposing the owner retires every part. */
export function createExperiences<S extends object>(options: ExperienceOptions<S>) {
  const known: ReadonlySet<string> = new Set<string>(options.capabilities);
  const reserved: ReadonlySet<string> = new Set(options.reserved);
  const maxDestinations = options.maxDestinations ?? 4;
  // One signal, so a change of several experiences is one redraw.
  const state = signal<Readonly<{ installed: readonly Installed[]; failed: ReadonlySet<Stored> }>>(
    { installed: [], failed: new Set() });
  let alive = true;
  cleanup(() => { alive = false; });

  const granted = computed(() => {
    const services = new Map<string, unknown>();
    const now = options.grants();
    // Own properties only: a name such as "constructor" must grant nothing.
    if (now) for (const [name, service] of Object.entries(now))
      if (service !== undefined && service !== null) services.set(name, service);
    return services;
  });

  // Reuse the public object while a part stays on offer, so an unrelated
  // change neither remounts it nor moves focus. A part that comes back after a
  // withdrawal gets a new object, which leaves its old commands retired. NSH
  // runs this on every change, so a grant that leaves and returns is seen.
  let offered = new Map<Stored, Offered>();
  const projection = computed(() => {
    const { installed, failed } = state();
    const services = granted();
    const next = new Map<Stored, Offered>();
    for (const experience of installed)
      for (const part of experience.parts)
        if (!failed.has(part) && part.needs.every(name => services.has(name)))
          next.set(part, offered.get(part) ?? offer(part, experience.id));
    offered = next;
    return next;
  });

  function offer(part: Stored, experience: string): Offered {
    if (part.kind === "theme")
      return Object.freeze({ id: part.id, title: part.title, experience, options: part.options! });
    const live = () => alive && projection().get(part) === entry;
    const context = Object.freeze({
      live,
      use: (name: string) => live() && part.uses.has(name) ? granted().get(name) : undefined,
    });
    function render() {
      if (!untracked(live)) return null;
      try {
        // The body mounts once. Its own bindings still follow what they read.
        return untracked(() => part.render!(context as never));
      } catch {
        // Withdraw this part alone. Do not log private values. Bindings that
        // fail later belong to an ErrorBoundary around the mount.
        queueMicrotask(() => {
          if (!alive || !untracked(live)) return;
          const { installed, failed } = untracked(state);
          state.set({ installed, failed: new Set(failed).add(part) });
        });
        return null;
      }
    }
    const base = { id: part.id, experience, render, live };
    const entry: OfferedDestination | OfferedComponent = part.kind === "component"
      ? Object.freeze({ ...base, slot: part.slot })
      : Object.freeze({ ...base, title: part.title, open: () => {
          if (untracked(live)) options.open?.(entry as OfferedDestination);
        } });
    return entry;
  }

  // Keep the list object too when its entries did not change.
  function listOf<T extends Offered>(kind: Kind): () => readonly T[] {
    let last: readonly T[] = Object.freeze([]);
    return computed(() => {
      const next: T[] = [];
      for (const [part, entry] of projection()) if (part.kind === kind) next.push(entry as T);
      if (next.length !== last.length || next.some((entry, i) => entry !== last[i])) last = Object.freeze(next);
      return last;
    });
  }
  const destinations = listOf<OfferedDestination>("destination");
  const components = listOf<OfferedComponent>("component");
  const themes = listOf<OfferedTheme>("theme");

  const holds = new WeakMap<ExperienceRegistration, Installed>();

  /** All of it or none of it. An experience that keeps its id keeps its place. */
  function change(request: Readonly<{
    remove?: readonly ExperienceRegistration[];
    add?: readonly unknown[];
  }>): ExperienceResult<readonly ExperienceRegistration[]> {
    const issues: ExperienceIssue[] = [];
    const refuse = (code: ExperienceIssue["code"], path: string, message: string) => {
      issues.push(Object.freeze({ code, path, message }));
    };
    const added = (request.add ?? []).map((manifest, i) => {
      const path = "add[" + i + "]";
      try {
        return parse(manifest, known, path, issues);
      } catch {
        refuse("invalid", path, "Could not read this experience");
        return { id: "", parts: [] };
      }
    });
    // Read the current set only now: reading a manifest can run its getters.
    const { installed, failed } = untracked(state);
    const removed = new Set<Installed>();
    (request.remove ?? []).forEach((hold, i) => {
      const item = holds.get(hold);
      if (alive && item && installed.includes(item)) removed.add(item);
      else refuse("retired", "remove[" + i + "]", "Already removed or replaced");
    });
    if (!alive) refuse("retired", "", "The shell is gone");

    const next: Installed[] = [];
    const placed = new Set<Installed>();
    for (const item of installed) {
      const successor = removed.has(item) ? added.find(a => a.id === item.id && !placed.has(a)) : item;
      if (successor) {
        next.push(successor);
        placed.add(successor);
      }
    }
    for (const item of added) if (!placed.has(item)) next.push(item);

    // The first owner keeps a name. Nothing is overridden or dropped silently.
    if (!issues.length) {
      const owners = new Map<string, string>();
      let count = 0;
      const claim = (name: string, owner: string, path: string) => {
        const holder = owners.get(name);
        if (holder !== undefined) refuse("collision", path, name + " belongs to " + holder);
        else owners.set(name, owner);
      };
      for (const item of [...next.filter(n => !added.includes(n)), ...added]) {
        const path = added.includes(item) ? "add[" + added.indexOf(item) + "]" : item.id;
        claim("experience " + item.id, item.id, path + ".id");
        for (const part of item.parts) {
          if (part.kind === "destination" && reserved.has(part.id))
            refuse("collision", path + "." + part.id, part.id + " is reserved by the shell");
          claim(part.kind + " " + part.id, item.id, path + "." + part.id);
          if (part.kind === "destination") count++;
        }
      }
      if (count > maxDestinations)
        refuse("limit", "destinations", "At most " + maxDestinations + " in total");
    }
    if (issues.length) return Object.freeze({ ok: false, issues: Object.freeze(issues) });

    const kept = new Set(next.flatMap(item => item.parts));
    state.set({ installed: Object.freeze(next), failed: new Set([...failed].filter(part => kept.has(part))) });
    return Object.freeze({ ok: true, value: Object.freeze(added.map(hold)) });
  }

  function hold(item: Installed): ExperienceRegistration {
    const registration: ExperienceRegistration = Object.freeze({
      id: item.id,
      replace: (manifest: unknown) => first(change({ remove: [registration], add: [manifest] })),
      unregister: () => change({ remove: [registration] }).ok,
    });
    holds.set(registration, item);
    return registration;
  }
  function first(result: ExperienceResult<readonly ExperienceRegistration[]>): ExperienceResult<ExperienceRegistration> {
    return result.ok ? Object.freeze({ ok: true, value: result.value[0]! }) : result;
  }

  return Object.freeze({
    register: (manifest: Experience<S>) => first(change({ add: [manifest] })),
    change,
    destinations,
    destination: (id: string) => destinations().find(entry => entry.id === id),
    components: (slot: string) => components().filter(entry => entry.slot === slot),
    themes,
    theme: (id: string) => themes().find(entry => entry.id === id),
  });
}
