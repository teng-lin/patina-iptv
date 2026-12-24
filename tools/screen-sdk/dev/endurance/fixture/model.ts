// The synthetic native side: a generated lineup and one player session. It
// accepts a command only with the current stamp, as native Sessions does.
import { signal } from "nsh";
import type { StatusStamp } from "./desktop";
import type { GuideHeaderFrame, PlayerStatusFrame } from "./native";

export const CHANNELS = 200;
const ROWS = 9;
const DOWN = 3, UP = 4, SELECT = 1000, MENU = 2000;
export const name = (n: number) => "Studio " + String(n + 1).padStart(3, "0");
const clock = (minutes: number) =>
  String(Math.floor(minutes / 60) % 24).padStart(2, "0") + ":" + String(minutes % 60).padStart(2, "0");

let focus = 0;
let version = 1;
export const counts = { moves: 0, tunes: 0, refused: 0, opens: 1, retries: 0, segments: 0, resumes: 0 };
let channel = 0;
let state: "playing" | "waiting" | "failed" = "playing";
let statusVersion = 1;

function project(): GuideHeaderFrame {
  const first = Math.max(0, Math.min(focus - 4, CHANNELS - ROWS));
  const lineup = Array.from({ length: ROWS }, (_, i) => {
    const n = first + i;
    return {
      rowKey: "row-" + n, channel: name(n), title: "Journal " + (n + 1), timeSpan: "18:00–19:00",
      state: "title", live: true, playing: n === channel, focused: n === focus,
      startOffsetMinutes: -20, endOffsetMinutes: 40,
      next: { startOffsetMinutes: 40, endOffsetMinutes: 100, title: "Evening " + (n + 1), timeSpan: "19:00–20:00" },
      select: SELECT + n, menu: MENU + n,
    };
  });
  return {
    surface: 0, mount: 1, version, visible: true, accentColor: "#81E6CA", rulerDateColor: "#FFFFFF",
    gameTitle: "", gameNotice: "", channelName: name(focus), favorite: false,
    programTitle: "Journal " + (focus + 1), sourceLabel: "Synthetic", timeSpan: "18:00–19:00",
    timeLeft: "", live: true, progressPct: 33, description: "Generated programme", menuLabel: "Menu",
    openMenu: 0, programTarget: 0, rulerDateTime: clock(1100), rulerNowLabel: "Now", rulerNow: 0,
    empty: false, emptyMessage: "", emptyActionId: "", emptyActionLabel: "", emptyActionFocused: false,
    emptyAction: 0, lineupKeys: true, lineupTime: clock(1100),
    lineupNext: { title: "Evening " + (focus + 1), timeSpan: "19:00–20:00" }, lineup,
    full: {
      active: true, covered: false, state: "ready", timeline: false, columnsOpen: false, columnsWidth: 0,
      previewX: 0, previewY: 0, previewWidth: 480, previewHeight: 270, playing: true, previewFocused: false,
      rowUp: focus ? UP : 0, rowDown: focus < CHANNELS - 1 ? DOWN : 0, listName: "All", allLabel: "", favoritesLabel: "",
    } as unknown as GuideHeaderFrame["full"],
  };
}

export const guide = signal(project());
function publish() {
  version++;
  guide.set(project());
}
export function move(by: number) {
  const next = Math.max(0, Math.min(CHANNELS - 1, focus + by));
  if (next === focus) return;
  focus = next;
  counts.moves++;
  publish();
}
export function dispatch(frame: GuideHeaderFrame, action: number) {
  if (frame.mount !== 1 || frame.version !== version) { counts.refused++; return; }
  if (action === DOWN || action === UP) move(action === DOWN ? 1 : -1);
  else if (action >= SELECT && action < SELECT + CHANNELS) {
    channel = focus = action - SELECT;
    counts.tunes++;
    counts.opens++;
    setPlayer("playing");
    publish();
  } else counts.refused++;
}

function statusFrame(): PlayerStatusFrame {
  return {
    open: state !== "playing", surface: 0, mount: 1, version: statusVersion, compact: false,
    panelBg: "#101820", textColor: "#FFFFFF", secondaryColor: "#BDD3EC",
    castBottom: 0, castPx: 8, castPy: 4, castFontSize: 14,
    waiting: state === "waiting" ? "Reconnecting" : null, waitingPx: 8, waitingPy: 4, waitingFontSize: 14,
    cardTitle: state === "failed" ? "Playback stopped" : null, cardMessage: "Synthetic interruption",
    cardGap: 8, cardPx: 16, cardPy: 12, cardTitleSize: 18, cardMessageSize: 14, cardDetailSize: 12,
    actionLabel: state === "failed" ? "Retry" : null, actionSelected: true, actionDisabled: false,
    actionBg: "#204050", actionBorder: "#FFFFFF", actionFontSize: 14, radius: 6, radiusLarge: 12,
  };
}
export const status = signal(statusFrame());
export const playing = signal(true);
function setPlayer(next: typeof state) {
  state = next;
  statusVersion++;
  status.set(statusFrame());
  playing.set(state === "playing");
}
/** A stall heals on the same connection. A drop needs the viewer's retry. */
export const interrupt = (drop: boolean) => setPlayer(drop ? "failed" : "waiting");
export const heal = () => { if (state === "waiting") setPlayer("playing"); };
export function retry(stamp: StatusStamp) {
  if (state !== "failed" || stamp.version !== statusVersion) { counts.refused++; return; }
  counts.retries++;
  counts.opens++;
  setPlayer("playing");
}
/** One second of app time. Media arrives only while the session plays. */
export const tick = () => { if (state === "playing") counts.segments++; };
export const snapshot = () => ({ ...counts, focus, channel, state });
