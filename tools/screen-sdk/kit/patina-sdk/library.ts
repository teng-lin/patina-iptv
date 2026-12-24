import { cleanup, computed, untracked } from "nsh";
import type { Browse, Command, Detail, Recordings } from "./ViewSDK";

type Screen = Browse | Detail | Recordings;

function entries(screen: Screen) {
  if (screen.kind === "recordings") return screen.items;
  return screen.page === "browse" ? screen.cards : screen.episodes;
}

// Drawn fields only. Commands never pass through a memo compared by value.
function same<T extends object>(a: T, b: T) {
  return (Object.keys(a) as (keyof T)[]).every(key => Object.is(a[key], b[key]));
}

function readHead(s: Screen) {
  const recorded = s.kind === "recordings" ? s : undefined;
  const shelf = s.kind !== "recordings" && s.page === "browse" ? s : undefined;
  return {
    kind: s.kind,
    page: s.kind === "recordings" ? s.kind : s.page,
    title: "heroTitle" in s ? s.heroTitle : s.title,
    status: s.status,
    error: recorded?.error ?? "",
    emptyMessage: shelf?.emptyText ?? recorded?.emptyMessage ?? "",
    loading: !!shelf?.loading,
    count: entries(s).length,
    actionCount: "actions" in s ? s.actions.length : 0,
  };
}

function readRow(s: Screen, index: number) {
  const value = entries(s)[index];
  const recorded = s.kind === "recordings" ? s.items[index] : undefined;
  return {
    visible: !!value,
    title: value ? ("label" in value ? value.label : value.title) : "",
    focused: !!value?.focused,
    busy: !!recorded?.busy,
    playing: !!recorded?.playing,
    status: recorded?.statusLabel ?? "",
    completed: value && "completed" in value ? value.completed : undefined,
    positionSecs: value && "positionSecs" in value ? value.positionSecs ?? undefined : undefined,
    durationSecs: value?.durationSecs ?? undefined,
  };
}

/**
 * One screen owner, one immutable public object per offer. The caller supplies
 * a stable read within each offer. Bind command selectors to keyed targets.
 * The host remains responsible for authorization and command retirement.
 */
export function createLibrary(read: () => Screen) {
  let live = true;
  cleanup(() => { live = false; });

  // A new offer gets new handles even when a host reuses a function. Check
  // the live reader at dispatch, before any derived view has to redraw.
  const projection = computed(() => {
    const screen = read();
    const handles = new Map<Command, Command>();
    function guard(command?: Command): Command | undefined {
      if (!command) return undefined;
      let handle = handles.get(command);
      if (!handle) {
        handle = () => {
          // Also reject a saved A after an observed A → B → A round trip
          // even if the host reuses the original immutable object.
          if (live && untracked(read) === screen && untracked(projection).guard === guard) {
            command();
          }
        };
        handles.set(command, handle);
      }
      return handle;
    }
    return { screen, guard };
  });
  const current = () => live ? projection() : undefined;
  const screen = () => current()?.screen;
  const browse = () => {
    const s = screen();
    return s && s.kind !== "recordings" && s.page === "browse" ? s : undefined;
  };
  const recordings = () => {
    const s = screen();
    return s?.kind === "recordings" ? s : undefined;
  };
  const rows = () => {
    const s = screen();
    return s && entries(s);
  };
  const actions = () => {
    const s = screen();
    return s && "actions" in s ? s.actions : undefined;
  };

  // Own the memos here, not in the first (possibly transient) row caller. An
  // offer wakes only bindings of a row or heading whose drawn fields changed.
  const headMemo = computed(() => readHead(projection().screen), { equals: same });
  const count = computed(() => headMemo().count);
  const focusIndex = computed(() => entries(projection().screen).findIndex(item => item.focused));
  const rowMemos = computed(() => Array.from({ length: count() }, (_, index) =>
    computed(() => readRow(projection().screen, index), { equals: same })));
  const head = () => live ? headMemo() : undefined;

  // Slots follow the currently visible page. Capture a command from a
  // selector when offering a hit, never resolve a slot inside a late press.
  function row(index: number) {
    const item = () => rows()?.[index];
    const drawn = () => live ? rowMemos()[index]?.() : undefined;
    return {
      visible: () => !!drawn()?.visible,
      title: () => drawn()?.title ?? "",
      focused: () => !!drawn()?.focused,
      busy: () => !!drawn()?.busy,
      playing: () => !!drawn()?.playing,
      status: () => drawn()?.status ?? "",
      completed: () => drawn()?.completed,
      positionSecs: () => drawn()?.positionSecs,
      durationSecs: () => drawn()?.durationSecs,
      select: () => current()?.guard(item()?.select),
      play: () => {
        const value = item();
        return value && "run" in value ? current()?.guard(value.run) : undefined;
      },
      options: () => current()?.guard(recordings()?.items[index]?.options),
    };
  }

  return {
    kind: () => head()?.kind,
    page: () => head()?.page,
    title: () => head()?.title ?? "",
    status: () => head()?.status ?? "",
    error: () => head()?.error ?? "",
    emptyMessage: () => head()?.emptyMessage ?? "",
    loading: () => !!head()?.loading,
    count: () => head()?.count ?? 0,
    focusIndex: () => live ? focusIndex() : -1,
    row,
    actionCount: () => head()?.actionCount ?? 0,
    actionLabel: (index: number) => actions()?.[index]?.label ?? "",
    destructive: (index: number) => !!actions()?.[index]?.destructive,
    action: (index: number) => current()?.guard(actions()?.[index]?.run),
    close: () => current()?.guard(screen()?.close.run),
    previousPage: () => current()?.guard(screen()?.previousPage),
    nextPage: () => current()?.guard(screen()?.nextPage),
    retry: () => current()?.guard(browse()?.retry.run),
    loadMore: () => current()?.guard(browse()?.loadMore.run),
    emptyAction: () => current()?.guard(browse()?.emptyAction.run),
    returnToPlayer: () => current()?.guard(recordings()?.returnToPlayer?.run),
  };
}
