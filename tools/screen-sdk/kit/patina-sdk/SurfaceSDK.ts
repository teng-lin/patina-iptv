// Experimental v3. All values are snapshots of one visible surface. Do not
// retain commands. Selection, policy and playback belong to the host.
export type GuideRow = Readonly<{
  channel: string;
  title: string;
  timeSpan: string;
  state: string;
  live: boolean;
  focused: boolean;
}>;
export type MediaCard = Readonly<{
  title: string;
  isSeries: boolean;
  focused: boolean;
  completed: boolean;
  positionSecs?: number | null;
  durationSecs?: number | null;
  select?: () => void;
}>;
export type Capture = Readonly<{
  title: string;
  channelName: string;
  statusKind: string;
  statusLabel: string;
  dateLabel: string;
  timeSpan: string;
  /** Planned span, never evidence of how much was captured. */
  durationSecs: number;
  capturedMib?: number | null;
  reason: string;
  focused: boolean;
  busy: boolean;
  playing: boolean;
}>;
export type Surface = Readonly<{
  accent: string;
  text: string;
  muted: string;
  background: string;
}> & (
  | Readonly<{
      kind: "guide";
      time: string;
      rows: readonly GuideRow[];
      next: Readonly<{ title: string; timeSpan: string }>;
    }>
  | Readonly<{
      kind: "movies" | "shows";
      cards: readonly MediaCard[];
    }>
  | Readonly<{
      kind: "recordings";
      total: number;
      active: number;
      offset: number;
      items: readonly Capture[];
    }>
);
