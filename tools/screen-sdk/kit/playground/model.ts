import type { Guide } from "patina-sdk";

const sets = [
  { label: "Generated", count: 24 },
  { label: "Empty", count: 0 },
  { label: "Degraded", count: 12 },
  { label: "Large", count: 10000 },
];
const sizes = [[640, 360], [390, 600], [1280, 720]];
const names = [
  "Cedar", "Glasshouse", "Summit", "Kite",
  "Tidal", "Orbit", "Meridian",
];
const shows = [
  "Open Water", "Workshop", "Night Train",
  "City Finals", "The Long Road Home", "Deep Field",
];

const clock = (n: number) =>
  String(Math.floor(n / 60) % 24).padStart(2, "0") +
  ":" + String(n % 60).padStart(2, "0");

export function createLab(redraw: () => void) {
  let data = 0;
  let size = 0;
  let light = false;
  let covered = false;
  let focus = 0;
  let playing = -1;
  let step = 0;
  let revision = 0;
  let message = "Ready";

  function project(): Guide {
    const epoch = revision;

    const offer = (apply: () => void) =>
      covered ? undefined : () => {
        if (epoch === revision) change(apply);
      };

    const count = sets[data].count;
    const start = Math.max(0, Math.min(focus - 4, count - 9));

    const rows = Array.from(
      { length: Math.min(9, count) },
      (_, i) => {
        const n = start + i;
        const gap = data === 2 && n % 3 === 0;
        const channel = names[n % names.length] + " " + (n + 1);
        // Vary programme boundaries across the large lineup. Offsets are
        // relative to the cursor, including when an interval crosses midnight.
        const duration = data === 3 ? [20, 45, 60, 90][n % 4] : 30;
        const elapsed = step * 30;
        const slot = Math.floor(elapsed / duration);
        const startOffset = slot * duration - elapsed;
        const endOffset = startOffset + duration;
        const time = 1080 + slot * duration;
        const span = (t: number) => clock(t) + " – " + clock(t + duration);
        const title = gap ? "" : shows[(n + slot) % shows.length];

        const next = gap
          ? { title: "", timeSpan: "" }
          : {
              title: shows[(n + slot + 1) % shows.length],
              timeSpan: span(time + duration),
              startOffsetMinutes: endOffset,
              endOffsetMinutes: endOffset + duration,
            };

        return {
          channel,
          title,
          next,
          timeSpan: gap ? "" : span(time),
          state: gap ? "gap" : "title",
          startOffsetMinutes: gap ? undefined : startOffset,
          endOffsetMinutes: gap ? undefined : endOffset,
          live: !gap && slot === 0,
          playing: n === playing,
          focused: n === focus,

          select: data === 2 && n % 3 === 1
            ? undefined
            : offer(() => {
                playing = focus = n;
                message = "Selected " + channel;
              }),

          menu: gap ? undefined : offer(() => {
            message = "Options · " + channel;
          }),
        };
      },
    );

    const r = rows[focus - start];

    const control = (label: string, fn?: () => void) => ({
      label,
      focused: false,
      selected: false,
      destructive: false,
      run: fn ? offer(fn) : undefined,
    });

    const move = (delta: number) =>
      count ? offer(() => jump(delta)) : undefined;

    return {
      kind: "guide",
      rows,
      covered,
      keys: !covered && count > 0,
      time: clock(1080 + step * 30),

      theme: light
        ? {
            background: "#FAFAFA",
            text: "#141720",
            muted: "#465568",
            accent: "#074F9D",
          }
        : {
            background: "#0E1522",
            text: "#FAFBFF",
            muted: "#C0CCE0",
            accent: "#81E6CA",
          },

      channel: r?.channel ?? "",
      title: r?.title ?? "",
      timeSpan: r?.timeSpan ?? "",
      next: r?.next ?? { title: "", timeSpan: "" },
      source: "Studio " + (1 + Math.floor(focus / 1000)),
      description: r?.title ? "Synthetic programme · " + r.title : "",
      state: count ? "ready" : "empty",
      emptyMessage: count ? "" : "No scheduled channels",
      emptyAction: control("Restore", count ? undefined : () => reset(0)),
      menu: control("Menu"),
      groups: control("Groups"),
      now: control("Now", () => { step = 0; }),
      columnsOpen: false,
      columnsWidth: 0,

      preview: {
        x: 0, y: 0, width: 0, height: 0,
        playing: playing >= 0,
        focused: false,
      },

      rowUp: move(-1),
      rowDown: move(1),
      rowsUp: move(-9),
      rowsDown: move(9),
      earlier: count && step ? offer(() => { step--; }) : undefined,
      later: count && step < 47 ? offer(() => { step++; }) : undefined,
    };
  }

  let frame = project();

  function change(fn: () => void) {
    revision++;
    message = "Ready";
    fn();
    frame = project();
    redraw();
  }

  function jump(delta: number) {
    focus = Math.max(
      0,
      Math.min(sets[data].count - 1, focus + delta),
    );
  }

  function reset(index: number) {
    data = index;
    focus = step = 0;
    playing = -1;
    covered = false;
  }

  return {
    read: () => frame,
    dimensions: () => sizes[size],

    status: () => [
      sets[data].label,
      sizes[size].join("×"),
      light ? "Light" : "Dark",
      covered ? "Covered" : frame.channel || "Empty",
      message,
    ].join(" · "),

    controls: [
      {
        id: "data", label: "Data",
        run: () => change(() => reset((data + 1) % sets.length)),
      },
      {
        id: "size", label: "Size",
        run: () => change(() => { size = (size + 1) % sizes.length; }),
      },
      {
        id: "theme", label: "Theme",
        run: () => change(() => { light = !light; }),
      },
      {
        id: "cover", label: "Cover",
        run: () => change(() => { covered = !covered; }),
      },
      { id: "earlier", label: "−30 min", run: () => frame.earlier?.() },
      { id: "later", label: "+30 min", run: () => frame.later?.() },
      ...[-Infinity, -1, 1, Infinity].map((delta, i) => ({
        id: ["first", "prev", "next", "last"][i],
        label: ["First", "Up", "Down", "Last"][i],
        run: () => {
          if (!covered && sets[data].count) change(() => jump(delta));
        },
      })),
    ],
  };
}
