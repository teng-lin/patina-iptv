import { cleanup, nativeModule, untracked } from "nsh";
import type { CatalogFrame, MediaCatalogFrame } from "./native";
import { createPlayback } from "./playback";
import type { ChannelPage, MediaPage, MediaSection, Services } from "./ServiceSDK";

export type ServiceGrant = Readonly<{
  current: () => boolean;
  channels: boolean;
  media: boolean;
  tune: boolean;
  preview: boolean;
  resume: boolean;
  record: boolean;
}>;

type Frame = Pick<CatalogFrame, "surface" | "mount" | "version" | "visible">;
type Send = (command: Omit<Frame, "visible"> & { action: number }) => void;
type Offer = (action: number) => (() => void) | undefined;

function valid(value: number, minimum = 1) {
  return Number.isInteger(value) && value >= minimum && value <= 0xffffffff;
}

/**
 * One facade per registration, window and grant. The host permanently retires
 * current() on withdrawal, including cover and replacement between reads.
 * Native Sessions independently checks the stamp and target at dispatch.
 */
export function createServices(
  scope: () => ServiceGrant | undefined,
  channels: () => CatalogFrame,
  media: () => MediaCatalogFrame,
): Services {
  const grant = untracked(scope);
  const playback = createPlayback(scope);
  let live = true;
  let windowSurface: number | undefined;
  cleanup(() => { live = false; });

  function authorized() {
    if (!live || !grant) return false;
    if (scope() !== grant || !grant.current()) live = false;
    return live;
  }

  function page<F extends Frame, P>(
    permission: "channels" | "media",
    read: () => F,
    send: Send,
    project: (frame: F, offer: Offer, lease: ServiceGrant) => P,
  ): () => P | undefined {
    // Reading the native accessor here tracks the consumer. NSH computed()
    // eagerly runs its initializer, which would subscribe to both catalogs.
    let last: { mount: number; version: number; value: P } | undefined;
    function current() {
      if (grant?.[permission] !== true || !authorized()) return;
      const frame = read();
      const { surface, mount, version } = frame;
      if (frame.visible !== true || !valid(surface, 0) || !valid(mount) || !valid(version)
          || (last && mount !== last.mount)) {
        // An initially empty pilot may become available. An observed
        // withdrawal after publication needs a new grant.
        if (last) live = false;
        return;
      }
      // The pilots have independent mounts but must belong to one window.
      if (windowSurface !== undefined && surface !== windowSurface) {
        live = false;
        return;
      }
      windowSurface = surface;
      return frame;
    }

    function snapshot(): P | undefined {
      const frame = current();
      if (!frame || !grant) return;
      const { surface, mount, version } = frame;
      if (last?.version === version) return last.value;
      const offer: Offer = action => {
        if (!valid(action)) return;
        return () => {
          // Re-read before dispatch, even before a pending redraw. The
          // page identity also rejects a saved A after an observed A-B-A.
          if (untracked(snapshot) === value) send({ surface, mount, version, action });
        };
      };
      const value = project(frame, offer, grant);
      last = { mount, version, value };
      return value;
    }
    return snapshot;
  }

  const channelPage = page<CatalogFrame, ChannelPage>(
    "channels", channels,
    command => nativeModule<typeof import("./native")>("patina/desktop").CatalogPilot.send(command),
    (frame, offer, lease) => Object.freeze({
      group: frame.group,
      groups: Object.freeze(frame.groups.map(group => Object.freeze({
        label: group.label, open: offer(group.action),
      }))),
      rows: Object.freeze(frame.rows.map(row => Object.freeze({
        channel: row.channel, title: row.title, state: row.state,
        startOffsetMinutes: row.startOffsetMinutes ?? undefined,
        endOffsetMinutes: row.endOffsetMinutes ?? undefined,
        nextTitle: row.nextTitle,
        ...playback.commands(lease, {
          tune: offer(row.tune), preview: offer(row.preview), record: offer(row.record),
        }),
      }))),
      previous: offer(frame.previous), next: offer(frame.next), back: offer(frame.back),
    }),
  );

  const mediaPage = page<MediaCatalogFrame, MediaPage>(
    "media", media,
    command => nativeModule<typeof import("./native")>("patina/desktop").MediaCatalogPilot.send(command),
    (frame, offer, lease) => {
      const resume = (code: number) => playback.commands(lease, { resume: offer(code) });
      const section = (source: MediaCatalogFrame["movies"], movies: boolean): MediaSection =>
        Object.freeze({
          state: source.state,
          items: Object.freeze(source.items.map(item => Object.freeze({
            title: item.title, year: item.year ?? undefined,
            ratingX10: item.ratingX10 ?? undefined, durationSecs: item.durationSecs ?? undefined,
            ...(movies ? resume(item.resume) : undefined),
          }))),
          more: offer(source.more), retry: offer(source.retry),
        });
      return Object.freeze({
        movies: section(frame.movies, true),
        shows: section(frame.shows, false),
        recordings: Object.freeze({
          state: frame.recordings.state,
          items: Object.freeze(frame.recordings.items.map(item => Object.freeze({
            title: item.title, channel: item.channel, status: item.status,
            startUnix: item.startUnix, endUnix: item.endUnix, ...resume(item.resume),
          }))),
        }),
      });
    },
  );
  return Object.freeze({ channels: channelPage, media: mediaPage });
}
