/** API 5 catalog views. Only display data and current zero-argument offers
 * cross this boundary. Missing commands are unavailable. Keep targets keyed
 * by offer identity and discard the page when its accessor returns undefined.
 */
type Command = () => void;

export type ChannelGroup = Readonly<{ label: string; open?: Command }>;

export type ChannelItem = Readonly<{
  channel: string;
  title: string;
  state: string;
  startOffsetMinutes?: number;
  endOffsetMinutes?: number;
  nextTitle: string;
  tune?: Command;
  preview?: Command;
  record?: Command;
}>;

export type ChannelPage = Readonly<{
  group: string;
  groups: readonly ChannelGroup[];
  rows: readonly ChannelItem[];
  previous?: Command;
  next?: Command;
  back?: Command;
}>;

export type MediaItem = Readonly<{
  title: string;
  year?: number;
  ratingX10?: number;
  durationSecs?: number;
  /** Movies only. Start at the saved point if one exists. */
  resume?: Command;
}>;

export type MediaSection = Readonly<{
  state: string;
  items: readonly MediaItem[];
  more?: Command;
  retry?: Command;
}>;

export type RecordingItem = Readonly<{
  title: string;
  channel: string;
  startUnix: number;
  endUnix: number;
  status: string;
  resume?: Command;
}>;

export type RecordingSection = Readonly<{
  state: string;
  items: readonly RecordingItem[];
}>;

export type MediaPage = Readonly<{
  movies: MediaSection;
  shows: MediaSection;
  recordings: RecordingSection;
}>;

/** Scoped to one host grant. Read inside a reactive binding. */
export type Services = Readonly<{
  channels: () => ChannelPage | undefined;
  media: () => MediaPage | undefined;
}>;

export type ScreenService = Services;
