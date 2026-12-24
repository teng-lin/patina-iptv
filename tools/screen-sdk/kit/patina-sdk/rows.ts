// Visual row reuse and separate offer-key retirement for mounted Patina views.
// Visual view keys are for node reuse ONLY: never resolve a command, logo, or
// permission from a viewKey. Host row ids must be opaque and scoped to a single
// lease; missing, empty, or duplicate ids get no identity and redraw safely.
import { computed, signal, untracked } from "nsh";

export type RowId = string | number | null | undefined;

export type RecycledKeys = {
  (ids: readonly RowId[], covered?: boolean): readonly number[];
  reset(): void;
};

/**
 * Keeps each identified row's visual view key across slides and hands a leaving
 * row's key to an entering row. Create once per mounted page or virtualized
 * slice. Returned keys are always distinct integers in [0, ids.length).
 *
 * Missing (null/undefined/""), or duplicated ids in a frame receive no identity
 * and deterministically take free view slots. Passing `covered = true` (or
 * calling `reset()`) retires all held identities.
 */
export function recycledKeys(): RecycledKeys {
  let held = new Map<RowId, number>();

  const assign = ((ids: readonly RowId[], covered = false): readonly number[] => {
    if (covered || ids.length === 0) {
      held.clear();
      return ids.map((_, index) => index);
    }

    const counts = new Map<RowId, number>();
    for (const id of ids) {
      if (id != null && id !== "") {
        counts.set(id, (counts.get(id) ?? 0) + 1);
      }
    }
    const known = (id: RowId): boolean =>
      id != null && id !== "" && counts.get(id) === 1;

    const next = new Map<RowId, number>();
    const taken = new Set<number>();
    for (const id of ids) {
      const view = known(id) ? held.get(id) : undefined;
      if (view !== undefined && view < ids.length) {
        next.set(id, view);
        taken.add(view);
      }
    }

    let free = 0;
    const keys = ids.map((id) => {
      const kept = known(id) ? next.get(id) : undefined;
      if (kept !== undefined) return kept;
      while (taken.has(free)) free++;
      taken.add(free);
      if (known(id)) next.set(id, free);
      return free;
    });

    held = next;
    return keys;
  }) as RecycledKeys;

  assign.reset = () => {
    held.clear();
  };

  return assign;
}

export type RetainedRow<T> = Readonly<{
  /** Visual reuse key for outer <Each>. Never use for actions or permissions. */
  viewKey: number;
  /** Separate offer key for press/menu targets; advances on offer or cover retirement. */
  offerKey: number;
  /** Current 0-based position in the visible slice. */
  index: number;
  /** Current row snapshot. */
  row: T;
}>;

export type RetainedRowsFrame<T> = Readonly<{
  rows: readonly T[];
  covered?: boolean;
}>;

export type RetainedRowsOptions<T> = Readonly<{
  /** Opaque host id for visual reuse; absent or duplicate ids fall back to free slots. */
  id?: (row: T, index: number) => RowId;
  /**
   * Optional per-row offer identity (for example a command reference or frame serial).
   * When omitted, every non-covered evaluation assigns fresh offer keys.
   * When provided, offerKey advances whenever the offer identity, row id, row
   * index, or cover epoch changes. Rows without an id cannot be told apart, so
   * their token must change with every command.
   */
  offer?: (row: T, index: number) => unknown;
}>;

export type RetainedRows<T> = Readonly<{
  rows: () => readonly RetainedRow<T>[];
  covered: () => boolean;
  /** Retires every current offer now. Call from setup or an event, never while drawing. */
  reset: () => void;
}>;

/**
 * Reactive visual-reuse and separate-offer-key helper for mounted pages and
 * virtualized row slices. Create once per mounted page. When `covered` is true,
 * held visual identities are retired, `rows()` returns an empty list, and
 * subsequent uncovered rows receive strictly newer offer keys.
 */
export function createRetainedRows<T>(
  read: () => RetainedRowsFrame<T>,
  options?: RetainedRowsOptions<T>,
): RetainedRows<T> {
  const assign = recycledKeys();
  const idOf = options?.id;
  const offerOf = options?.offer;

  let offerSeq = 0;
  let coverEpoch = 0;
  let wasCovered = false;
  let lastOffers = new Map<
    number,
    { id: RowId; token: unknown; index: number; epoch: number; offerKey: number }
  >();
  // Published rows are cached until something they read changes.
  const resets = signal(0);

  function retire() {
    assign.reset();
    lastOffers.clear();
    coverEpoch++;
  }

  function reset() {
    retire();
    resets.set(untracked(resets) + 1);
  }

  const covered = computed(() => Boolean(read().covered));

  const rows = computed<readonly RetainedRow<T>[]>(() => {
    resets();
    const frame = read();
    if (frame.covered) {
      if (!wasCovered) {
        wasCovered = true;
        retire();
      } else {
        assign.reset();
        lastOffers.clear();
      }
      return [];
    }
    if (wasCovered) {
      wasCovered = false;
      coverEpoch++;
    }

    const list = frame.rows;
    if (list.length === 0) {
      assign.reset();
      lastOffers.clear();
      return [];
    }

    const ids: RowId[] = idOf
      ? list.map((row, index) => idOf(row, index))
      : list.map(() => undefined);
    const viewKeys = assign(ids, false);

    const nextOffers = new Map<
      number,
      { id: RowId; token: unknown; index: number; epoch: number; offerKey: number }
    >();

    const out = list.map((row, index) => {
      const viewKey = viewKeys[index]!;
      let offerKey: number;
      if (offerOf) {
        const token = offerOf(row, index);
        const prev = lastOffers.get(viewKey);
        if (
          prev &&
          prev.epoch === coverEpoch &&
          prev.index === index &&
          // An entering row can take this view with an equal token.
          Object.is(prev.id, ids[index]) &&
          Object.is(prev.token, token)
        ) {
          offerKey = prev.offerKey;
        } else {
          offerKey = ++offerSeq;
        }
        nextOffers.set(viewKey, {
          id: ids[index],
          token,
          index,
          epoch: coverEpoch,
          offerKey,
        });
      } else {
        offerKey = ++offerSeq;
      }
      return Object.freeze({
        viewKey,
        offerKey,
        index,
        row,
      });
    });

    lastOffers = nextOffers;
    return out;
  });

  return Object.freeze({ rows, covered, reset });
}
