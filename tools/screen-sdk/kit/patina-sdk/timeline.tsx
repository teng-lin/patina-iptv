import { computed, Text, View } from "nsh";
import type { Theme } from "./theme";
import type { Guide } from "./ViewSDK";

type Station = Guide["rows"][number];
type Scale = {
  theme: () => Theme;
  time: () => string;
  compact: () => boolean;
  testID?: string;
};

const line = { numberOfLines: 1, textOverflow: "ellipsis" } as const;

function clockMinutes(label: string) {
  // Across a date boundary the host prefixes the time with "weekday day · ".
  const time = label.slice(label.lastIndexOf("·") + 1).trim();
  const match = /^(\d{1,2}):(\d{2})\s*(am|pm)?$/i.exec(time);
  if (!match) return;
  const hour = Number(match[1]), minute = Number(match[2]);
  const period = match[3]?.toLowerCase();
  if (minute > 59 || (period ? hour < 1 || hour > 12 : hour > 23)) return;
  return minute + 60 * (period ? hour % 12 + (period === "pm" ? 12 : 0) : hour);
}

// The guide supplies signed offsets from its cursor, including across midnight.
// With an unknown clock keep relative positions but never invent absolute times.
function axis(props: Scale) {
  const minutes = clockMinutes(props.time());
  const lead = (minutes ?? 0) % 30;
  const span = props.compact() ? 60 : 90;
  const percent = (value: number): `${number}%` => `${100 * value / span}%`;
  function tick(offset: number) {
    if (minutes === undefined) return offset === 0 ? props.time() : "";
    const value = (minutes - lead + offset) % 1440;
    return String(Math.floor(value / 60)).padStart(2, "0") + ":" + String(value % 60).padStart(2, "0");
  }
  function clip(part: Station["next"] | undefined, floor = 0) {
    const a = part?.startOffsetMinutes, b = part?.endOffsetMinutes;
    if (!part?.title.trim() || a === undefined || b === undefined ||
        !Number.isFinite(a) || !Number.isFinite(b)) return;
    const start = Math.max(floor, a + lead), end = Math.min(span, b + lead);
    if (end > start) return { start, end, title: part.title, time: part.timeSpan };
  }
  return { lead, span, percent, tick, clip };
}

function id(props: Scale, suffix: string) {
  return props.testID ? props.testID + "-" + suffix : undefined;
}

/** Place in the same width as TimelineRow. Both use the guide's time getter. */
export function TimelineRuler(props: Scale) {
  const scale = computed(() => axis(props));
  return (
    <View testID={props.testID} style={{ flex: 1, minWidth: 0, height: props.theme().bodySize + 12,
      pointerEvents: "none", overflow: "hidden" }}>
      {() => {
        const { span, percent, tick } = scale();
        return Array.from({ length: span / 30 }, (_, i) => (
          <View testID={id(props, "tick-" + i)} style={{ position: "absolute",
            left: percent(i * 30), width: percent(30), top: 0 }}>
            <Text style={{ ...line, color: props.theme().text, fontSize: props.theme().bodySize,
              fontWeight: "600" }}>{tick(i * 30)}</Text>
          </View>
        ));
      }}
      <View testID={id(props, "cursor")} style={{ position: "absolute", bottom: 0, height: 5,
        width: 5, borderRadius: 3, left: scale().percent(scale().lead), backgroundColor: props.theme().nowIndicator ?? props.theme().accent }} />
    </View>
  );
}

/** Visual content only. The enclosing station owns selection and its accessible label. */
export function TimelineRow(props: Scale & { row: () => Station | undefined }) {
  const scale = computed(() => axis(props));
  const focused = computed(() => !!props.row()?.focused);
  return (
    <View testID={props.testID} style={{ flex: 1, height: "100%", minWidth: 0,
      pointerEvents: "none", overflow: "hidden", justifyContent: "center" }}>
      {() => {
        const { span, percent } = scale();
        return Array.from({ length: span / 30 }, (_, i) => (
          <View style={{ position: "absolute", top: 0, bottom: 0, width: 1,
            left: percent(30 * i), backgroundColor: props.theme().border }} />
        ));
      }}
      {() => {
        const row = props.row();
        if (!row) return null;
        const { clip, percent } = scale();
        const parts: { kind: string; part: NonNullable<ReturnType<typeof clip>> }[] = [];
        // Preserve positive gaps. Only truncate an actual overlap.
        function add(kind: string, item: Station["next"]) {
          const part = clip(item, parts[parts.length - 1]?.part.end);
          if (part) parts.push({ kind, part });
        }
        if (row.airings?.length) row.airings.forEach((airing, i) => {
          const start = airing.startOffsetMinutes;
          add(row.state === "title" && start === row.startOffsetMinutes ? "current"
            : start === row.next.startOffsetMinutes ? "next" : "airing-" + i, airing);
        });
        else {
          // An older Patina has only these two.
          if (row.state === "title") add("current", row);
          add("next", row.next);
        }
        // A legacy projection can supply a title without any positioning data.
        const untimed = row.state === "title" && row.startOffsetMinutes === undefined &&
          row.endOffsetMinutes === undefined && row.title.trim();
        function cell({ kind, part }: (typeof parts)[number]) {
          const duration = part.end - part.start;
          const selected = () => kind === "current" && focused();
          return (
            <View testID={id(props, kind)} style={{ position: "absolute", top: 3, bottom: 3,
              left: percent(part.start), width: percent(duration), overflow: "hidden",
              justifyContent: "center", backgroundColor: selected() ? props.theme().accent : props.theme().surface,
              borderLeftWidth: 1, borderColor: props.theme().border }}>
              {duration >= 8 ? <Text style={{ ...line, marginHorizontal: props.theme().gap,
                color: selected() ? props.theme().onAccent : props.theme().text,
                fontSize: props.theme().bodySize, fontWeight: "600" }}>{part.title}</Text> : null}
              {duration >= 15 && !props.compact() && part.time ?
                <Text style={{ ...line, marginHorizontal: props.theme().gap,
                  color: selected() ? props.theme().onAccent : props.theme().muted,
                  fontSize: props.theme().bodySize }}>{part.time}</Text> : null}
            </View>
          );
        }
        return <>
          {parts.map(cell)}
          {!parts.length ? <Text style={{ ...line, marginHorizontal: props.theme().gap,
            fontSize: props.theme().bodySize, color: props.theme().muted }}>{untimed || "Schedule unavailable"}</Text> : null}
        </>;
      }}
      <View testID={id(props, "cursor")} style={{ position: "absolute", top: 0, height: 7,
        width: 2, left: scale().percent(scale().lead), backgroundColor: props.theme().nowIndicator ?? props.theme().accent }} />
    </View>
  );
}
