import { cleanup, computed, untracked } from "nsh";
import type { Library, Shelf } from "./ScreenSDK";
import type { ChannelPage, MediaPage, Services } from "./ServiceSDK";
import type { MediaCard } from "./SurfaceSDK";
import type { Browse, Command, Detail, Guide, Recordings } from "./ViewSDK";

/**
 * Pure reactive Personalized Home sections backed exclusively by existing
 * authorized host frames (Guide, Browse/Detail, Recordings, Services,
 * DestinationFrame, and Sports Screen). Never requests or mints permissions.
 * Every command is guarded by its live offer token and retired immediately on
 * cover, frame replacement, withdrawal, or owner disposal.
 */

export type HomeSectionId = "recent" | "favorites" | "upcomingGames";
export type HomeSectionState = "ready" | "empty" | "loading" | "unavailable" | "covered";

/** Structural subset of mixed/DestinationSDK.ts DestinationFrame. */
export type HomeDestinationItem = Readonly<{
  title: string;
  subtitle: string;
  verb: string;
  favorite: boolean;
  activate?: Command;
  toggle?: Command;
  options?: Command;
}>;
export type HomeDestinationFrame = Readonly<{
  title: string;
  items: readonly HomeDestinationItem[];
  favoritesOnly?: boolean;
  filter?: Command;
}>;

/** Structural subset of mixed/SlotSDK.ts Game and Screen. */
export type HomeSportsGame = Readonly<{
  id: string;
  title: string;
  competition: string;
  active: boolean;
  live: boolean;
  followed: boolean;
  feedCount: number;
  startLabel: string;
  watch?: Command;
  details?: Command;
}>;
export type HomeSportsFrame = Readonly<{
  games: readonly HomeSportsGame[];
  back?: Command;
}>;

export type HomeSources = Readonly<{
  /** Full Guide frame (API 5). Supplies playing row, favorites state, cover flag, and optional services. */
  guide?: () => Guide | undefined;
  /** Optional explicit catalog services reader. Falls back to guide()?.services. */
  services?: () => Services | undefined;
  /** Authorized Movies Browse/Detail (API 5) or Shelf (API 4). */
  movies?: () => Browse | Detail | Shelf | undefined;
  /** Authorized Shows Browse/Detail (API 5) or Shelf (API 4). */
  shows?: () => Browse | Detail | Shelf | undefined;
  /** Authorized Recordings (API 5) or Library (API 4). */
  recordings?: () => Recordings | Library | undefined;
  /** Authorized Destination frame (structural match to mixed/DestinationSDK.ts). */
  destination?: () => HomeDestinationFrame | undefined;
  /** Authorized Sports frame (structural match to mixed/SlotSDK.ts Screen). */
  sports?: () => HomeSportsFrame | undefined;
  /** Optional explicit cover flag. Combined with guide()?.covered. */
  covered?: () => boolean;
}>;

export type HomeOptions = Readonly<{
  /** Maximum items per section (clamped to integer in [1, 100], default 12). */
  limit?: number;
  /** Include live followed games alongside upcoming followed games. Default false. */
  includeLiveFollowed?: boolean;
  /** Include the currently playing Guide row in recent/continue. Default true. */
  includePlayingGuide?: boolean;
}>;

export type RecentItem = Readonly<{
  id: string;
  offerKey: number;
  kind: "channel" | "movie" | "show" | "episode" | "recording";
  title: string;
  subtitle: string;
  badge: string;
  focused: boolean;
  playing: boolean;
  positionSecs?: number;
  durationSecs?: number;
  remainingSecs?: number;
  progress?: number;
  primary?: Command;
  secondary?: Command;
}>;

export type FavoriteItem = Readonly<{
  id: string;
  offerKey: number;
  kind: "channel" | "destination";
  title: string;
  subtitle: string;
  meta: string;
  live: boolean;
  playing: boolean;
  focused: boolean;
  primary?: Command;
  secondary?: Command;
  toggle?: Command;
}>;

export type UpcomingGameItem = Readonly<{
  id: string;
  offerKey: number;
  title: string;
  competition: string;
  startLabel: string;
  status: "upcoming" | "live";
  live: boolean;
  active: boolean;
  followed: true;
  feedCount: number;
  primary?: Command;
  watch?: Command;
  details?: Command;
}>;

export type HomeSection<T> = Readonly<{
  id: HomeSectionId;
  title: string;
  state: HomeSectionState;
  offerKey: number;
  items: readonly T[];
  open?: Command;
  openLabel?: string;
  more?: Command;
  retry?: Command;
  back?: Command;
}>;

export type Home = Readonly<{
  covered: () => boolean;
  recent: () => HomeSection<RecentItem>;
  favorites: () => HomeSection<FavoriteItem>;
  upcomingGames: () => HomeSection<UpcomingGameItem>;
  sections: () => readonly [
    HomeSection<RecentItem>,
    HomeSection<FavoriteItem>,
    HomeSection<UpcomingGameItem>,
  ];
  hasContent: () => boolean;
}>;

type Guard = (command?: Command) => Command | undefined;
type SectionProjection<T> = Readonly<{ token: object; section: HomeSection<T> }>;

const DEFAULT_LIMIT = 12;
const MAX_LIMIT = 100;
const EMPTY_LIST: readonly never[] = Object.freeze([]);

function clampLimit(value: number | undefined): number {
  if (typeof value !== "number" || !Number.isFinite(value)) return DEFAULT_LIMIT;
  const floored = Math.floor(value);
  if (floored < 1) return 1;
  return floored > MAX_LIMIT ? MAX_LIMIT : floored;
}

function positiveFinite(value: number | null | undefined): number | undefined {
  return typeof value === "number" && Number.isFinite(value) && value > 0 ? value : undefined;
}

function nonNegativeInt(value: number | undefined): number {
  return typeof value === "number" && Number.isFinite(value) && value > 0 ? Math.floor(value) : 0;
}

function progressMetrics(position?: number | null, duration?: number | null) {
  const positionSecs = positiveFinite(position);
  const durationSecs = positiveFinite(duration);
  if (positionSecs === undefined) return { positionSecs: undefined, durationSecs, remainingSecs: undefined, progress: undefined };
  if (durationSecs === undefined) return { positionSecs, durationSecs: undefined, remainingSecs: undefined, progress: undefined };
  const clamped = positionSecs > durationSecs ? durationSecs : positionSecs;
  return {
    positionSecs,
    durationSecs,
    remainingSecs: Math.max(0, durationSecs - clamped),
    progress: clamped / durationSecs,
  };
}

function isBrowse(frame: Browse | Detail | Shelf): frame is Browse {
  return "page" in frame && frame.page === "browse";
}

function isDetail(frame: Browse | Detail | Shelf): frame is Detail {
  return "page" in frame && frame.page === "detail";
}

function isFavoritesName(label: string | undefined): boolean {
  return typeof label === "string" && label.trim().toLowerCase() === "favorites";
}

function normalizeKey(kind: string, title: string): string {
  return kind + ":" + title.trim().toLowerCase();
}

function isResumableCard(card: MediaCard): boolean {
  return !card.completed && positiveFinite(card.positionSecs) !== undefined;
}

/**
 * Mount once per Personalized Home surface. Disposing the owner retires every
 * offered command across all three sections.
 */
export function createHome(sources: HomeSources, options?: HomeOptions): Home {
  const limit = clampLimit(options?.limit);
  const includeLiveFollowed = options?.includeLiveFollowed === true;
  const includePlayingGuide = options?.includePlayingGuide !== false;

  let live = true;
  let nextOfferKey = 0;
  cleanup(() => { live = false; });

  const covered = computed(() => !live || !!(sources.covered?.() || sources.guide?.()?.covered));
  const readServices = (): Services | undefined => sources.services?.() ?? sources.guide?.()?.services;

  function makeGuard(
    token: object,
    readProjection: () => SectionProjection<unknown>,
  ): Guard {
    const handles = new Map<Command, Command>();
    return (command?: Command): Command | undefined => {
      if (!command) return undefined;
      let handle = handles.get(command);
      if (!handle) {
        handle = () => {
          if (live && !untracked(covered) && untracked(readProjection).token === token) {
            command();
          }
        };
        handles.set(command, handle);
      }
      return handle;
    };
  }

  function coveredSection<T>(id: HomeSectionId, title: string): SectionProjection<T> {
    return Object.freeze({
      token: {},
      section: Object.freeze({
        id,
        title,
        state: "covered" as const,
        offerKey: ++nextOfferKey,
        items: EMPTY_LIST as readonly T[],
      }),
    });
  }

  const recentProjection: () => SectionProjection<RecentItem> = computed(() => {
    if (covered()) return coveredSection<RecentItem>("recent", "Continue Watching");

    const token = {};
    const offerKey = ++nextOfferKey;
    const guard = makeGuard(token, () => recentProjection());

    const guide = sources.guide?.();
    const movies = sources.movies?.();
    const shows = sources.shows?.();
    const recordings = sources.recordings?.();
    const media: MediaPage | undefined = readServices()?.media();

    const hasSource = !!(guide || movies || shows || recordings || media);
    const items: RecentItem[] = [];
    const seen = new Set<string>();

    const push = (item: RecentItem) => {
      if (items.length >= limit) return;
      const key = normalizeKey(item.kind, item.title);
      if (seen.has(key)) return;
      seen.add(key);
      items.push(Object.freeze(item));
    };

    if (includePlayingGuide && guide) {
      for (const row of guide.rows) {
        if (!row.playing) continue;
        const title = row.channel || row.title || "Live channel";
        push({
          id: "guide:" + (row.rowKey || title),
          offerKey,
          kind: "channel",
          title,
          subtitle: row.title || row.next.title || "",
          badge: row.live ? "Live" : "Playing",
          focused: !!row.focused,
          playing: true,
          primary: guard(row.select),
          secondary: guard(row.menu),
        });
      }
    }

    const collectMediaFrame = (frame: Browse | Detail | Shelf | undefined, prefix: "movies" | "shows") => {
      if (!frame) return;
      if (isDetail(frame)) {
        let addedEpisode = false;
        for (let i = 0; i < frame.episodes.length; i++) {
          const ep = frame.episodes[i]!;
          if (ep.completed || positiveFinite(ep.positionSecs) === undefined) continue;
          const metrics = progressMetrics(ep.positionSecs, ep.durationSecs);
          push({
            id: `${prefix}:ep:${i}:${ep.label}`,
            offerKey,
            kind: "episode",
            title: ep.label || frame.title,
            subtitle: frame.title,
            badge: "Continue",
            focused: !!ep.focused,
            playing: false,
            ...metrics,
            primary: guard(ep.run ?? ep.select),
          });
          addedEpisode = true;
        }
        if (!addedEpisode && !frame.completed && positiveFinite(frame.positionSecs) !== undefined) {
          const metrics = progressMetrics(frame.positionSecs, frame.durationSecs);
          const primaryAction = frame.actions.find(action => !action.destructive && !!action.run)?.run;
          push({
            id: `${prefix}:detail:${frame.title}`,
            offerKey,
            kind: frame.kind === "shows" ? "show" : "movie",
            title: frame.title,
            subtitle: frame.metadata,
            badge: "Continue",
            focused: false,
            playing: false,
            ...metrics,
            primary: guard(primaryAction),
          });
        }
        return;
      }

      for (let i = 0; i < frame.cards.length; i++) {
        const card = frame.cards[i]!;
        if (!isResumableCard(card)) continue;
        const metrics = progressMetrics(card.positionSecs, card.durationSecs);
        push({
          id: `${prefix}:card:${i}:${card.title}`,
          offerKey,
          kind: card.isSeries ? "show" : "movie",
          title: card.title,
          subtitle: card.isSeries ? "Series" : "Movie",
          badge: "Continue",
          focused: !!card.focused,
          playing: false,
          ...metrics,
          primary: guard(card.select),
        });
      }
    };

    collectMediaFrame(movies, "movies");
    collectMediaFrame(shows, "shows");

    if (recordings) {
      for (let i = 0; i < recordings.items.length; i++) {
        const rec = recordings.items[i]!;
        const isActive = rec.playing || rec.busy || !!rec.select;
        if (!isActive) continue;
        push({
          id: `recordings:${i}:${rec.title}`,
          offerKey,
          kind: "recording",
          title: rec.title,
          subtitle: rec.channelName || rec.timeSpan,
          badge: rec.playing ? "Playing" : rec.statusLabel || "Recording",
          focused: !!rec.focused,
          playing: !!rec.playing,
          durationSecs: positiveFinite(rec.durationSecs),
          primary: guard(rec.select),
          secondary: guard(rec.options),
        });
      }
    }

    if (media) {
      for (let i = 0; i < media.movies.items.length; i++) {
        const item = media.movies.items[i]!;
        if (!item.resume) continue;
        push({
          id: `service:movie:${i}:${item.title}`,
          offerKey,
          kind: "movie",
          title: item.title,
          subtitle: item.year ? String(item.year) : "Movie",
          badge: "Resume",
          focused: false,
          playing: false,
          durationSecs: positiveFinite(item.durationSecs),
          primary: guard(item.resume),
        });
      }
      for (let i = 0; i < media.recordings.items.length; i++) {
        const rec = media.recordings.items[i]!;
        push({
          id: `service:rec:${i}:${rec.title}`,
          offerKey,
          kind: "recording",
          title: rec.title,
          subtitle: rec.channel,
          badge: rec.status || "Recording",
          focused: false,
          playing: false,
          primary: guard(rec.resume),
        });
      }
    }

    const loading =
      !items.length &&
      ((!!movies && isBrowse(movies) && movies.loading) ||
        (!!shows && isBrowse(shows) && shows.loading) ||
        media?.movies.state === "loading" ||
        media?.recordings.state === "loading");

    const moreCmd =
      media?.movies.more ??
      (movies && isBrowse(movies) ? movies.loadMore.run : undefined) ??
      (shows && isBrowse(shows) ? shows.loadMore.run : undefined);
    const retryCmd =
      media?.movies.retry ??
      (movies && isBrowse(movies) ? movies.retry.run : undefined) ??
      (shows && isBrowse(shows) ? shows.retry.run : undefined);

    const state: HomeSectionState = items.length
      ? "ready"
      : loading
        ? "loading"
        : hasSource
          ? "empty"
          : "unavailable";

    return Object.freeze({
      token,
      section: Object.freeze({
        id: "recent" as const,
        title: "Continue Watching",
        state,
        offerKey,
        items: Object.freeze(items),
        more: guard(moreCmd),
        retry: guard(retryCmd),
      }),
    });
  });

  const favoritesProjection: () => SectionProjection<FavoriteItem> = computed(() => {
    if (covered()) return coveredSection<FavoriteItem>("favorites", "Favorites");

    const token = {};
    const offerKey = ++nextOfferKey;
    const guard = makeGuard(token, () => favoritesProjection());

    const destination = sources.destination?.();
    const guide = sources.guide?.();
    const channels: ChannelPage | undefined = readServices()?.channels();

    const hasSource = !!(destination || guide || channels);
    const items: FavoriteItem[] = [];
    const seen = new Set<string>();

    const push = (item: FavoriteItem) => {
      if (items.length >= limit) return;
      const key = normalizeKey(item.kind, item.title);
      if (seen.has(key)) return;
      seen.add(key);
      items.push(Object.freeze(item));
    };

    if (destination) {
      for (let i = 0; i < destination.items.length; i++) {
        const item = destination.items[i]!;
        if (!item.favorite) continue;
        push({
          id: `dest:${i}:${item.title}`,
          offerKey,
          kind: "destination",
          title: item.title,
          subtitle: item.subtitle,
          meta: item.verb,
          live: false,
          playing: false,
          focused: false,
          primary: guard(item.activate),
          secondary: guard(item.options),
          toggle: guard(item.toggle),
        });
      }
    }

    let guideSuppliedFavorites = false;
    if (guide) {
      if (guide.favorites?.selected) {
        guideSuppliedFavorites = true;
        for (let i = 0; i < guide.rows.length; i++) {
          const row = guide.rows[i]!;
          push({
            id: "guide-fav:" + (row.rowKey || `${i}:${row.channel}`),
            offerKey,
            kind: "channel",
            title: row.channel,
            subtitle: row.title,
            meta: row.next.title,
            live: !!row.live,
            playing: !!row.playing,
            focused: !!row.focused,
            primary: guard(row.select),
            secondary: guard(row.menu),
          });
        }
      } else if (guide.favorite === true) {
        const focusedRow = guide.rows.find(row => row.focused);
        if (focusedRow) {
          push({
            id: "guide-fav-focused:" + (focusedRow.rowKey || focusedRow.channel),
            offerKey,
            kind: "channel",
            title: focusedRow.channel,
            subtitle: focusedRow.title,
            meta: focusedRow.next.title,
            live: !!focusedRow.live,
            playing: !!focusedRow.playing,
            focused: true,
            primary: guard(focusedRow.select),
            secondary: guard(focusedRow.menu),
          });
        }
      }
    }

    if (channels && !guideSuppliedFavorites && isFavoritesName(channels.group)) {
      for (let i = 0; i < channels.rows.length; i++) {
        const row = channels.rows[i]!;
        push({
          id: `service-fav:${i}:${row.channel}`,
          offerKey,
          kind: "channel",
          title: row.channel,
          subtitle: row.title,
          meta: row.nextTitle,
          live: row.state === "live" || row.state === "title",
          playing: false,
          focused: false,
          primary: guard(row.tune ?? row.preview),
          secondary: guard(row.record),
        });
      }
    }

    const favGroup = channels?.groups.find(group => isFavoritesName(group.label));
    const openCmd =
      (guide?.favorites && !guide.favorites.selected ? guide.favorites.run : undefined) ??
      (destination && !destination.favoritesOnly ? destination.filter : undefined) ??
      favGroup?.open;
    const openLabel =
      (guide?.favorites && !guide.favorites.selected ? guide.favorites.label : undefined) ??
      favGroup?.label ??
      (openCmd ? "Favorites" : undefined);

    const state: HomeSectionState = items.length
      ? "ready"
      : hasSource
        ? "empty"
        : "unavailable";

    return Object.freeze({
      token,
      section: Object.freeze({
        id: "favorites" as const,
        title: "Favorites",
        state,
        offerKey,
        items: Object.freeze(items),
        open: guard(openCmd),
        openLabel,
      }),
    });
  });

  const upcomingGamesProjection: () => SectionProjection<UpcomingGameItem> = computed(() => {
    if (covered()) return coveredSection<UpcomingGameItem>("upcomingGames", "Upcoming Followed Games");

    const token = {};
    const offerKey = ++nextOfferKey;
    const guard = makeGuard(token, () => upcomingGamesProjection());

    const sports = sources.sports?.();
    if (!sports) {
      return Object.freeze({
        token,
        section: Object.freeze({
          id: "upcomingGames" as const,
          title: "Upcoming Followed Games",
          state: "unavailable" as const,
          offerKey,
          items: EMPTY_LIST as readonly UpcomingGameItem[],
        }),
      });
    }

    const items: UpcomingGameItem[] = [];
    for (const game of sports.games) {
      if (items.length >= limit) break;
      if (!game.followed) continue;
      if (game.live && !includeLiveFollowed) continue;
      const watch = guard(game.watch);
      const details = guard(game.details);
      items.push(Object.freeze({
        id: game.id,
        offerKey,
        title: game.title,
        competition: game.competition,
        startLabel: game.startLabel,
        status: game.live ? "live" : "upcoming",
        live: !!game.live,
        active: !!game.active,
        followed: true as const,
        feedCount: nonNegativeInt(game.feedCount),
        primary: game.live ? (watch ?? details) : (details ?? watch),
        watch,
        details,
      }));
    }

    const state: HomeSectionState = items.length ? "ready" : "empty";
    return Object.freeze({
      token,
      section: Object.freeze({
        id: "upcomingGames" as const,
        title: "Upcoming Followed Games",
        state,
        offerKey,
        items: Object.freeze(items),
        back: guard(sports.back),
      }),
    });
  });

  const recent = () => recentProjection().section;
  const favorites = () => favoritesProjection().section;
  const upcomingGames = () => upcomingGamesProjection().section;
  const sections = computed(() => Object.freeze([recent(), favorites(), upcomingGames()] as const));
  const hasContent = computed(() =>
    recent().items.length > 0 || favorites().items.length > 0 || upcomingGames().items.length > 0,
  );

  return Object.freeze({
    covered,
    recent,
    favorites,
    upcomingGames,
    sections,
    hasContent,
  });
}
