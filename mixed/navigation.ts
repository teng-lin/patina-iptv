import { cleanup, effect, signal, untracked, type ViewRef } from "nsh";

/**
 * What the host grants. Native code owns Back, Escape and every modal: it holds
 * one ticket per window, drops it on Back, and refuses it under a prompt.
 */
export interface NavigationHost<R> {
  /**
   * Reactive. Names the window, mount, version and registration that may show
   * pages. A new value or undefined (covered) closes the whole history.
   */
  scope(): string | undefined;
  /** Reactive. Whether the destination is still installed and permitted. */
  allowed(route: R): boolean;
  /** Reactive. The ticket native code holds now, 0 for none. */
  ticket(): number;
  /**
   * Asks for a new ticket, never used before, in place of the held one, and
   * returns it, or 0 if it cannot ask. ticket() may report it now or later.
   * Pages close if it does not.
   */
  open(): number;
  /** Gives a ticket back. Another ticket must stay as it is. */
  close(ticket: number): void;
}

/** One visit to a destination. Its commands work only while it is on top. */
export interface Page<R> {
  readonly route: R;
  /** Reactive. Whether the user is on this page and native code agrees. */
  live(): boolean;
  /** Asks to show route above this page. False if that is not allowed now. */
  push(route: R): boolean;
  /** Asks to show route instead of this page. False if that is not allowed now. */
  replace(route: R): boolean;
  /** For the page's own Back button. Does what the native Back does. */
  back(): void;
  /**
   * Call while drawing a control and spread the result on it:
   * <View {...page.focusable(item.id)} onPress={…} />.
   * Coming back focuses the control that last had the keyboard focus. The key
   * names the content, so a redrawn control is still found, and a control that
   * is gone is not replaced by a neighbour. A page that is covered lets go of
   * the focus, so use this for every control that can take it.
   */
  focusable(key: string): { ref: (node: ViewRef | null) => void; onFocus: () => void };
}

/**
 * Where the pages are kept, bottom to top. The state of an nsh/base NavStack
 * fits, so a host that may import nsh/base can pass createNavStack([]).
 */
export interface PageStack<R> {
  routes: () => readonly Page<R>[];
  setRoutes(pages: Page<R>[]): void;
}

export interface Navigation<R> {
  /**
   * Reactive. The open pages, bottom to top. Draw them with <Each> keyed by the
   * page and hide all but the last, so lower pages keep their scroll position
   * and inputs. A host with a NavStack draws that instead, with popOnBack={false}.
   */
  pages(): readonly Page<R>[];
  /** Starts a new history, as a press in the rail does. False if not allowed now. */
  open(route: R): boolean;
  /** Closes every page. */
  closeAll(): void;
}

type Asked<R> = { ticket: number; pages: readonly Page<R>[]; returning: boolean };

/** The oldest pages go first, because each one stays mounted. */
const LIMIT = 16;
/** Milliseconds to wait for native code to accept a page before closing them all. */
const PATIENCE = 1000;

function pageStack<R>(): PageStack<R> {
  const routes = signal<readonly Page<R>[]>([]);
  return { routes, setRoutes: (next) => routes.set(next) };
}

/** Call once per window mount, outside anything that redraws. */
export function createNavigation<R>(
  host: NavigationHost<R>,
  pages: PageStack<R> = pageStack<R>(),
): Navigation<R> {
  const held = signal(0);
  // Plain copies, because cleanup must not read signals.
  let ticket = 0;
  let asked: Asked<R> | undefined;
  let deadline: ReturnType<typeof setTimeout> | undefined;
  // Asked for, then given up. Its answer may still pass by.
  const passing = new Set<number>();
  let scope: string | undefined;
  let disposed = false;
  let changing = false;
  const focuses = new WeakMap<Page<R>, { restore(): void; release(): void }>();

  const top = () => untracked(pages.routes).at(-1);

  function hold(next: number) {
    ticket = next;
    held.set(next);
  }

  function closeAll() {
    const old = [ticket, asked?.ticket ?? 0];
    changing = true;
    try {
      drop();
      passing.clear();
      hold(0);
      if (untracked(pages.routes).length) pages.setRoutes([]);
      for (const each of old) if (each) host.close(each);
    } finally {
      changing = false;
    }
  }

  function drop() {
    if (deadline !== undefined) clearTimeout(deadline);
    deadline = undefined;
    asked = undefined;
  }

  // Every page on top has its own ticket. A Back key held since the previous
  // page then belongs to a ticket that is gone, and does not close this one.
  // Native code answers later, so nothing is live until its frame shows it.
  function show(next: readonly Page<R>[], returning = false) {
    changing = true;
    try {
      if (asked) passing.add(asked.ticket);
      drop();
      held.set(0);
      if (returning) pages.setRoutes([...next]);
      const wanted = host.open();
      if (wanted) asked = { ticket: wanted, pages: next, returning };
    } finally {
      changing = false;
    }
    if (!asked) return closeAll();
    // An answer that was withdrawn before a frame showed it leaves no trace.
    deadline = setTimeout(closeAll, PATIENCE);
    follow();
  }

  function accept({ ticket: accepted, pages: next, returning }: Asked<R>) {
    const kept = next.filter((page) => host.allowed(page.route));
    drop();
    passing.clear();
    hold(accepted);
    if (kept.at(-1) !== next.at(-1)) return reveal(kept);
    // Hiding a view leaves it the keyboard focus, and Enter would press it.
    const before = top();
    if (before && before !== kept.at(-1)) focuses.get(before)?.release();
    pages.setRoutes(kept.slice(-LIMIT));
    if (returning) focuses.get(kept.at(-1)!)?.restore();
  }

  function reveal(next: readonly Page<R>[]) {
    if (next.length) show(next, true);
    else closeAll();
  }

  function enter(route: R, below: () => readonly Page<R>[]): boolean {
    return untracked(() => {
      const now = host.scope();
      if (disposed || changing || now === undefined || !host.allowed(route)) return false;
      if (now !== scope) closeAll();
      scope = now;
      show([...below(), createPage(route)]);
      return asked !== undefined || ticket !== 0;
    });
  }

  function createPage(route: R): Page<R> {
    const nodes = new Map<string, ViewRef>();
    let last: string | undefined;
    let frame: number | undefined;
    const cancel = () => {
      if (frame !== undefined) cancelAnimationFrame(frame);
      frame = undefined;
    };
    const page: Page<R> = {
      route,
      live: () => held() !== 0 && host.ticket() === held() && host.scope() === scope
        && pages.routes().at(-1) === page && host.allowed(route),
      push: (next) => untracked(page.live) && enter(next, () => pages.routes()),
      replace: (next) => untracked(page.live) && enter(next, () => pages.routes().slice(0, -1)),
      back() {
        if (!disposed && untracked(page.live)) reveal(untracked(pages.routes).slice(0, -1));
      },
      focusable(key) {
        let own: ViewRef | null = null;
        // A redrawn control may already have taken the key.
        const forget = () => {
          if (own && nodes.get(key) === own) nodes.delete(key);
          own = null;
        };
        cleanup(forget); // Removing a view does not call its ref again.
        return {
          ref(node) {
            forget();
            own = node;
            if (node) nodes.set(key, node);
          },
          onFocus() {
            if (!untracked(page.live)) return;
            cancel(); // The user's own choice wins.
            last = key;
          },
        };
      },
    };
    focuses.set(page, {
      release() {
        cancel();
        if (last !== undefined) nodes.get(last)?.blur();
      },
      restore() {
        cancel();
        const key = last;
        if (key === undefined) return;
        // The page can take focus only once it is shown again.
        frame = requestAnimationFrame(() => {
          frame = undefined;
          if (!disposed && untracked(page.live)) nodes.get(key)?.focus();
        });
      },
    });
    return page;
  }

  function follow() {
    const now = host.scope();
    const current = host.ticket();
    const routes = pages.routes();
    const kept = routes.filter((page) => host.allowed(page.route));
    if (disposed || changing || !(ticket || asked)) return;
    untracked(() => {
      if (now !== scope) closeAll();
      else if (asked && current === asked.ticket) accept(asked);
      else if (current !== ticket && !passing.has(current)) {
        // Another owner has the window, or Back dropped the ticket. Back during
        // a push takes the push back.
        ticket = 0;
        if (current !== 0) closeAll();
        else reveal(asked ? kept : kept.filter((page) => page !== top()));
      } else if (asked || kept.length === routes.length) return;
      else if (kept.at(-1) === top()) pages.setRoutes(kept);
      else reveal(kept);
    });
  }
  effect(follow);
  cleanup(() => {
    disposed = true;
    for (const each of [ticket, asked?.ticket ?? 0]) if (each) host.close(each);
    drop();
    ticket = 0;
  });

  return { pages: () => pages.routes(), open: (route) => enter(route, () => []), closeAll: () => { if (!disposed) closeAll(); } };
}
