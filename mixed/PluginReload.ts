// Debug-only reload of a trusted local view inside the running app.
//
// `load(n)` asks the host for build n. A host started for reload answers once
// the author approves one. Every other host refuses, which ends the loop. The
// shell, native state and player are outside this module's reach.
type Module = Record<string, unknown>;
export type Hooks = { drawn: () => void; failed: () => void };
type Host = {
  load: (build: number) => Promise<unknown>;
  install: (module: unknown, hooks?: Hooks) => void;
  report: (build: number, outcome: string) => void;
};

// QuickJS keeps every module it has loaded until the app exits.
export const MAX_RELOADS = 64;
const VIEWS = ["movies", "shows", "recordings", "guide"] as const;

function record(value: unknown): value is Module {
  return typeof value === "object" && value !== null;
}

/** Why `module` cannot replace a running API 5 view, or undefined if it can. */
export function refusal(module: unknown): string | undefined {
  if (!record(module) || module.api !== 5) return "not API 5";
  const { sports, views } = module;
  if (record(sports) && typeof sports.render === "function") return;
  if (!record(views) || !VIEWS.some((name) => typeof views[name] === "function"))
    return "no views";
}

export function pluginReloader(host: Host, startup: unknown) {
  let active = startup;
  // The last package that drew before `active`. Only a render error uses it.
  let base: unknown;
  let drew = false;
  // Identifies the installed package, so a refused one can hand it back.
  let current = {};

  function replace(build: number, module: unknown) {
    const before = active;
    const beforeBase = base;
    const beforeDrew = drew;
    const beforeCurrent = current;
    if (drew || base === undefined) base = active;
    active = module;
    drew = false;
    const mine = {};
    current = mine;
    try {
      host.install(module, {
        drawn: () => { if (mine === current) drew = true; },
        failed: () => {
          if (mine !== current) return;
          current = {};
          active = base;
          base = undefined;
          drew = false;
          try {
            host.install(active);
          } catch {
            active = { api: 0 }; // Uninstalls, so the built-in views return.
            host.install(active);
            host.report(build, "failed to draw, built-in view restored");
            return;
          }
          host.report(build, "failed to draw, previous view restored");
        },
      });
    } catch {
      // Installing reads every field before it changes anything. The view kept
      // still holds its own hooks, which must go on working.
      current = beforeCurrent;
      active = before;
      base = beforeBase;
      drew = beforeDrew;
      host.report(build, "could not be installed, view kept");
      return;
    }
    // Render errors arrive in a later microtask, so this is reported first.
    host.report(build, "applied");
  }

  async function evaluate(build: number) {
    const module = await host.load(build);
    const reason = refusal(module);
    if (reason) host.report(build, reason + ", view kept");
    else replace(build, module);
  }

  /** Runs until the host has no more builds to offer. */
  return async function listen() {
    for (let build = 1; build <= MAX_RELOADS; build++) {
      try {
        await evaluate(build);
      } catch (error) {
        // NSH's own message for a chunk the host did not supply.
        if (error instanceof Error && error.message.startsWith("could not load chunk")) return;
        host.report(build, "failed to start, view kept");
      }
    }
    host.report(MAX_RELOADS, "was the last reload, restart to continue");
  };
}
