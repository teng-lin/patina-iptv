import { liveSender } from "./slotCommands";
import { View } from "nsh";
import type { GuideHeaderFrame, RecordingsFrame, VodBrowseFrame } from "./native";
import type { Surface } from "./SurfaceSDK";
import { PATINA_THEME } from "./settingsTheme";

type Renderer = (frame: Surface) => ReturnType<typeof View> | null;
let render: Renderer | undefined;
// A null catalog declines one surface. A throw retires the whole API 3 renderer.
let catalogs = new Map<number, object>();

export function installSurface(module: unknown) {
  const candidate = module as { api?: number; render?: Renderer };
  if (candidate?.api === 3 && typeof candidate.render === "function") {
    catalogs = new Map();
    render = candidate.render;
  }
}

const theme = {
  accent: PATINA_THEME.focusedCell,
  text: PATINA_THEME.listText,
  muted: PATINA_THEME.secondaryText,
  background: "#141C21",
};

function slot(frame: Surface) {
  const active = catalogs;
  try {
    const child = render?.(Object.freeze(frame));
    return child ? <View testID={"surface-" + frame.kind}>{child}</View> : null;
  } catch {
    // Isolate a synchronous render failure for the rest of this launch.
    if (active === catalogs) {
      render = undefined;
      catalogs.clear();
    }
    return null;
  }
}

export function guideSlot(f: GuideHeaderFrame) {
  if (!render || !f.visible || !f.lineup?.length) return null;
  return slot({
    ...theme,
    accent: f.accentColor || theme.accent,
    kind: "guide",
    time: f.lineupTime,
    next: Object.freeze({ title: f.lineupNext.title, timeSpan: f.lineupNext.timeSpan }),
    rows: Object.freeze(f.lineup.map(({ channel, title, timeSpan, state, live, focused }) =>
      Object.freeze({ channel, title, timeSpan, state, live, focused }))),
  });
}

export function catalogSlot(f: VodBrowseFrame, send: (action: number) => void) {
  if (!render || f.part !== "tools" || !f.catalog?.length) return null;
  const surface = f.surface;
  const registration = catalogs.get(surface) ?? {};
  catalogs.set(surface, registration);
  const select = liveSender(send, () => catalogs.get(surface) === registration);
  const child = slot({
    ...theme,
    kind: f.catalog[0].isSeries ? "shows" : "movies",
    cards: Object.freeze(f.catalog.map(({ title, isSeries, focused, completed, positionSecs, durationSecs, action }) =>
      Object.freeze({ title, isSeries, focused, completed, positionSecs, durationSecs,
        select: action ? () => select(action) : undefined }))),
  });
  if (!child && catalogs.get(surface) === registration) catalogs.delete(surface);
  return child;
}

export function recordingSlot(f: RecordingsFrame) {
  if (!render || !f.open || f.confirm || !f.items?.length) return null;
  return slot({
    ...theme,
    kind: "recordings", offset: f.itemsOffset, total: f.total, active: f.active,
    items: Object.freeze(f.items.map(({ title, channelName, statusKind, statusLabel, dateLabel,
      timeSpan, durationSecs, capturedMib, reason, focused, busy, playing }) =>
      Object.freeze({ title, channelName, statusKind, statusLabel, dateLabel,
        timeSpan, durationSecs, capturedMib, reason, focused, busy, playing }))),
  });
}
