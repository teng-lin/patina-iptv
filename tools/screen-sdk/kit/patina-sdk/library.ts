import { cleanup, computed, untracked } from "nsh";
import type { Browse, Command, Detail, Recordings } from "./ViewSDK";

type Screen = Browse | Detail | Recordings;

function entries(screen: Screen) {
  if (screen.kind === "recordings") return screen.items;
  return screen.page === "browse" ? screen.cards : screen.episodes;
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

  // Slots follow the currently visible page. Capture a command from a
  // selector when offering a hit, never resolve a slot inside a late press.
  function row(index: number) {
    const item = () => rows()?.[index];
    return {
      visible: () => !!item(),
      title: () => {
        const value = item();
        return value ? ("label" in value ? value.label : value.title) : "";
      },
      focused: () => !!item()?.focused,
      busy: () => !!recordings()?.items[index]?.busy,
      playing: () => !!recordings()?.items[index]?.playing,
      status: () => recordings()?.items[index]?.statusLabel ?? "",
      completed: () => {
        const value = item();
        return value && "completed" in value ? value.completed : undefined;
      },
      positionSecs: () => {
        const value = item();
        return value && "positionSecs" in value ? value.positionSecs ?? undefined : undefined;
      },
      durationSecs: () => item()?.durationSecs ?? undefined,
      select: () => current()?.guard(item()?.select),
      play: () => {
        const value = item();
        return value && "run" in value ? current()?.guard(value.run) : undefined;
      },
      options: () => current()?.guard(recordings()?.items[index]?.options),
    };
  }

  return {
    kind: () => screen()?.kind,
    page: () => {
      const s = screen();
      return s?.kind === "recordings" ? s.kind : s?.page;
    },
    title: () => {
      const s = screen();
      return s ? ("heroTitle" in s ? s.heroTitle : s.title) : "";
    },
    status: () => screen()?.status ?? "",
    error: () => recordings()?.error ?? "",
    emptyMessage: () => browse()?.emptyText ?? recordings()?.emptyMessage ?? "",
    loading: () => !!browse()?.loading,
    count: () => rows()?.length ?? 0,
    focusIndex: () => rows()?.findIndex(item => item.focused) ?? -1,
    row,
    actionCount: () => actions()?.length ?? 0,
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
