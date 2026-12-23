import { cleanup, computed, untracked } from "nsh";

const actions = ["tune", "preview", "record", "resume"] as const;
type Action = typeof actions[number];
export type PlaybackCommands = Readonly<Partial<Record<Action, () => void>>>;
export type PlaybackGrant = Readonly<Partial<Record<Action, boolean>> & {
  // The host permanently retires this lease on removal, cover or replacement.
  current: () => boolean;
}>;
type Offer = PlaybackCommands & { readonly grant: PlaybackGrant };
type Stamp = { surface: number; mount: number; version: number };
type Codes = Readonly<Partial<Record<Action, number>>>;

function positive(n: number | undefined): n is number {
  return n !== undefined && Number.isInteger(n) && n > 0 && n <= 0xffffffff;
}

// Host only. Pass the row from this very frame. Native Sessions also checks the
// stamp and resolves the action against the original window and target.
export function playbackOffer(
  grant: PlaybackGrant | undefined,
  frame: Stamp & { visible: boolean },
  row: Codes | undefined,
  send: (command: Stamp & { action: number }) => void,
): Offer | undefined {
  const { surface, mount, version } = frame;
  if (!grant || !row || frame.visible !== true || !Number.isInteger(surface)
      || surface < 0 || surface > 0xffffffff || !positive(mount) || !positive(version)) return;
  const offer: Partial<Record<Action, () => void>> = {};
  for (const name of actions) {
    const action = row[name];
    if (positive(action)) {
      offer[name] = () => send({ surface, mount, version, action });
    }
  }
  if (Object.keys(offer).length) return Object.freeze({ grant, ...offer });
}

export function createPlayback(readGrant: () => PlaybackGrant | undefined) {
  let live = true;
  cleanup(() => { live = false; });

  // For a catalog already projecting rows in one computed. Its own stamped
  // closures revalidate the frame. No per-row lifecycle allocation here.
  function commands(
    grant: PlaybackGrant,
    offer: PlaybackCommands,
    current: () => boolean = () => true,
  ): PlaybackCommands | undefined {
    if (!live || readGrant() !== grant || !grant.current()) return;
    const out: Partial<Record<Action, () => void>> = {};
    for (const name of actions) {
      const run = offer[name];
      if (grant[name] !== true || typeof run !== "function") continue;
      out[name] = () => {
        if (live && untracked(() => readGrant() === grant && grant.current()
            && grant[name] === true && current())) run();
      };
    }
    if (Object.keys(out).length) return Object.freeze(out);
  }

  function bind(readOffer: () => Offer | undefined): () => PlaybackCommands | undefined {
    let mounted = true;
    cleanup(() => { mounted = false; });
    const projection = computed((): PlaybackCommands | undefined => {
      const grant = readGrant();
      if (!grant?.current()) return;
      const offer = readOffer();
      if (offer?.grant !== grant) return;
      const result = commands(grant, offer, () => mounted && projection() === result);
      return result;
    });
    return () => live && mounted ? projection() : undefined;
  }
  return Object.freeze({ bind, commands });
}
