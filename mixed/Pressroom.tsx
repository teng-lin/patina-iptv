// Reusable Pressroom news-guide view for the host desktop rail.
// Uses only "nsh" and local ViewSDK/ScreenSDK types (no patina-sdk, no native
// modules, no catalog grants, no Back button, no Escape capture).
import {
  cleanup,
  computed,
  effect,
  platform,
  Scroll,
  Text,
  View,
  windowSize,
  type JSX,
  type ViewRef,
  type WheelEvent,
} from "nsh";
import type { Palette } from "./ScreenSDK";
import type { Command, Guide } from "./ViewSDK";

export type PressroomFrame = Pick<
  Guide,
  | "theme"
  | "time"
  | "rows"
  | "state"
  | "emptyMessage"
  | "emptyAction"
  | "rowUp"
  | "rowDown"
  | "rowsUp"
  | "rowsDown"
  | "covered"
> &
  Readonly<{
    listName?: string;
    focusable?: (key: string) => {
      ref: (node: ViewRef | null) => void;
      onFocus: () => void;
    };
    channel?: string;
    title?: string;
    description?: string;
    source?: string;
    columnsOpen?: boolean;
    columnsWidth?: number;
    closeColumns?: Command;
    wheelRows?: (steps: number) => void;
  }>;

type Station = PressroomFrame["rows"][number];
type Theme = Palette &
  Readonly<{
    onAccent: string;
    surface: string;
    border: string;
    hover: string;
    pressed: string;
    radius: number;
    gap: number;
    inset: number;
    bodySize: number;
    titleSize: number;
    target: number;
  }>;

const line = { numberOfLines: 1, textOverflow: "ellipsis" } as const;
const defaults = { radius: 8, gap: 8, inset: 16, bodySize: 16, titleSize: 24, target: 48 } as const;
const nameOf = (channel: string) => (channel.trim() ? channel : "Unnamed station");
const scheduled = (row?: Station) => row?.state === "title" && !!row.title;

function status(row?: Station) {
  if (!row?.select) return "UNAVAILABLE";
  if (row.playing) return "PLAYING";
  if (scheduled(row)) return row.live ? "LIVE" : "SCHEDULED";
  return row.state === "loading" ? "LOADING" : "NO LISTING";
}

function opaque(value: unknown): value is string {
  return typeof value === "string" && /^#(?:[\da-f]{3}|[\da-f]{6})$/i.test(value);
}

function channelByte(hex: string, index: number): number {
  const pair = hex.length === 4 ? hex[index + 1]!.repeat(2) : hex.slice(1 + 2 * index, 3 + 2 * index);
  return parseInt(pair, 16);
}

function luminance(hex: string): number {
  const linear = (index: number) => {
    const c = channelByte(hex, index) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * linear(0) + 0.7152 * linear(1) + 0.0722 * linear(2);
}

function contrast(a: string, b: string): number {
  const x = luminance(a) + 0.05;
  const y = luminance(b) + 0.05;
  return Math.max(x, y) / Math.min(x, y);
}

function mix(from: string, to: string, amount: number): string {
  return (
    "#" +
    [0, 1, 2]
      .map((i) => {
        const value = channelByte(from, i) * (1 - amount) + channelByte(to, i) * amount;
        return Math.round(value).toString(16).padStart(2, "0");
      })
      .join("")
  );
}

function ink(background: string): string {
  return contrast(background, "#000") >= contrast(background, "#fff") ? "#000000" : "#ffffff";
}

function readable(color: string, background: string, minimum = 4.5): string {
  if (contrast(color, background) >= minimum) return color;
  const end = ink(background);
  for (let step = 1; step < 16; step++) {
    const candidate = mix(color, end, step / 16);
    if (contrast(candidate, background) >= minimum) return candidate;
  }
  return end;
}

function deriveTheme(palette: Palette): Theme {
  const background = opaque(palette.background) ? palette.background : "#101010";
  const text = readable(opaque(palette.text) ? palette.text : ink(background), background);
  const accent = readable(opaque(palette.accent) ? palette.accent : text, background, 3);
  const muted = readable(
    opaque(palette.muted) ? palette.muted : mix(background, text, 0.7),
    background,
  );
  const onAccent = readable(ink(accent), accent);
  const border = readable(mix(background, text, 0.5), background, 3);
  const legible = (fill: string) =>
    contrast(text, fill) >= 4.5 &&
    contrast(muted, fill) >= 4.5 &&
    contrast(border, fill) >= 3 &&
    contrast(accent, fill) >= 3;
  let range = 0.16;
  while (range > 0.005 && !legible(mix(background, text, range))) range /= 2;
  const shade = (amount: number) => {
    const fill = mix(background, text, amount * range);
    return legible(fill) ? fill : background;
  };
  return Object.freeze({
    background,
    text,
    muted,
    accent,
    onAccent,
    border,
    surface: shade(0.3),
    hover: shade(0.65),
    pressed: shade(1),
    ...defaults,
  });
}

function createTheme(read: () => Palette): () => Theme {
  const palette = computed<Palette>((previous) => {
    const { background, text, muted, accent } = read();
    return previous &&
      previous.background === background &&
      previous.text === text &&
      previous.muted === muted &&
      previous.accent === accent
      ? previous
      : { background, text, muted, accent };
  });
  return computed<Theme>((previous) => {
    const result = deriveTheme(palette());
    if (
      previous &&
      (Object.keys(result) as (keyof Theme)[]).every((k) => previous[k] === result[k])
    ) {
      return previous;
    }
    return result;
  });
}

type FocusBinding = ReturnType<NonNullable<PressroomFrame["focusable"]>>;

type ActionProps = Readonly<{
  theme: () => Theme;
  testID: string;
  label: () => string;
  command: () => Command | undefined;
  focused?: () => boolean;
  selected?: () => boolean;
  focusable?: () => FocusBinding | undefined;
  children?: JSX.Element;
}>;

function OfferButton(props: {
  command: () => Command | undefined;
  label: () => string;
  selected?: () => boolean;
  focusable?: () => FocusBinding | undefined;
  testID: string;
  children?: JSX.Element;
}) {
  return (
    <View style={{ flex: 1, minWidth: 0, minHeight: 0 }}>
      <View accessibilityElementsHidden style={{ flex: 1, pointerEvents: "none" }}>
        {props.children}
      </View>
      <Each of={[props.command()]} key={(command) => command}>
        {(item) => {
          const offered = item();
          const spot = props.focusable?.();
          let live = true;
          cleanup(() => {
            live = false;
          });
          const press = () => {
            if (live && offered && props.command() === offered) offered();
          };
          return (
            <View
              testID={props.testID}
              accessible
              focusable={!!offered}
              role="button"
              accessibilityLabel={props.label()}
              accessibilityState={{ disabled: !offered, selected: props.selected?.() }}
              ref={spot?.ref}
              onFocus={spot?.onFocus}
              onPress={offered ? press : undefined}
              style={{ position: "absolute", top: 0, bottom: 0, left: 0, right: 0 }}
            />
          );
        }}
      </Each>
    </View>
  );
}

function ActionBox(props: ActionProps & { kind: "button" | "channel" }) {
  const theme = props.theme;
  const button = props.kind === "button";
  const enabled = () => !!props.command();
  const selected = () => !!props.selected?.();
  return (
    <View
      testID={props.testID + "-surface"}
      hoverStyle={enabled() ? { backgroundColor: theme().hover } : undefined}
      activeStyle={enabled() ? { backgroundColor: theme().pressed } : undefined}
      focusWithinStyle={{ outlineWidth: 2, outlineColor: theme().accent, outlineOffset: -2 }}
      style={{
        flex: 1,
        minWidth: 0,
        minHeight: 0,
        overflow: "hidden",
        backgroundColor: theme().surface,
        borderRadius: theme().radius,
      }}
    >
      <OfferButton
        testID={props.testID}
        label={props.label}
        command={props.command}
        selected={props.selected}
        focusable={props.focusable}
      >
        {props.children ?? (
          <View
            style={{
              flex: 1,
              minWidth: 0,
              justifyContent: "center",
              paddingHorizontal: button ? theme().gap : theme().inset,
            }}
          >
            <Text
              style={{
                fontSize: theme().bodySize,
                fontWeight: button || selected() ? "700" : "500",
                color: enabled() ? theme().text : theme().muted,
                textAlign: button ? "center" : "left",
                numberOfLines: button ? 1 : 2,
                textOverflow: "ellipsis",
              }}
            >
              {props.label()}
            </Text>
          </View>
        )}
      </OfferButton>
      <View
        accessibilityElementsHidden
        style={{
          position: "absolute",
          left: 0,
          right: 0,
          top: 0,
          bottom: 0,
          pointerEvents: "none",
          borderRadius: theme().radius,
          borderWidth: props.focused?.() ? 3 : 1,
          borderColor: props.focused?.() || selected() ? theme().accent : theme().border,
        }}
      />
    </View>
  );
}

function revealRow(focused: () => boolean) {
  let node: ViewRef | null = null;
  let placed = false;
  let disposed = false;
  let pending: number | undefined;
  function cancel() {
    if (pending !== undefined) cancelAnimationFrame(pending);
    pending = undefined;
  }
  function reveal() {
    if (!disposed && focused() && placed) {
      node?.reveal({ horizontal: "nearest", vertical: "nearest", animated: false });
    }
  }
  effect(reveal);
  cleanup(() => {
    cancel();
    disposed = true;
    node = null;
  });
  return {
    ref(next: ViewRef | null) {
      if (disposed || node === next) return;
      cancel();
      node = next;
      placed = false;
    },
    onLayout() {
      if (!node) return;
      placed = true;
      if (!focused()) return;
      reveal();
      if (pending === undefined) {
        pending = requestAnimationFrame(() => {
          pending = undefined;
          reveal();
        });
      }
    },
  };
}

function clockMinutes(label: string) {
  const time = label.slice(label.lastIndexOf("·") + 1).trim();
  const match = /^(\d{1,2}):(\d{2})\s*(am|pm)?$/i.exec(time);
  if (!match) return;
  const hour = Number(match[1]);
  const minute = Number(match[2]);
  const period = match[3]?.toLowerCase();
  if (minute > 59 || (period ? hour < 1 || hour > 12 : hour > 23)) return;
  return minute + 60 * (period ? (hour % 12) + (period === "pm" ? 12 : 0) : hour);
}

type Scale = {
  theme: () => Theme;
  time: () => string;
  compact: () => boolean;
  testID?: string;
};

function axis(props: Scale) {
  const minutes = clockMinutes(props.time());
  const lead = (minutes ?? 0) % 30;
  const span = props.compact() ? 60 : 90;
  const percent = (value: number): `${number}%` => `${(100 * value) / span}%`;
  function tick(offset: number) {
    if (minutes === undefined) return offset === 0 ? props.time() : "";
    const value = (minutes - lead + offset) % 1440;
    return String(Math.floor(value / 60)).padStart(2, "0") + ":" + String(value % 60).padStart(2, "0");
  }
  function clip(part: Station["next"] | undefined, floor = 0) {
    const a = part?.startOffsetMinutes;
    const b = part?.endOffsetMinutes;
    if (
      !part?.title.trim() ||
      a === undefined ||
      b === undefined ||
      !Number.isFinite(a) ||
      !Number.isFinite(b)
    ) {
      return;
    }
    const start = Math.max(floor, a + lead);
    const end = Math.min(span, b + lead);
    if (end > start) return { start, end, title: part.title, time: part.timeSpan };
  }
  return { lead, span, percent, tick, clip };
}

function subId(props: Scale, suffix: string) {
  return props.testID ? props.testID + "-" + suffix : undefined;
}

function TimelineRuler(props: Scale) {
  const scale = computed(() => axis(props));
  return (
    <View
      testID={props.testID}
      style={{
        flex: 1,
        minWidth: 0,
        height: props.theme().bodySize + 12,
        pointerEvents: "none",
        overflow: "hidden",
      }}
    >
      {() => {
        const { span, percent, tick } = scale();
        return Array.from({ length: span / 30 }, (_, i) => (
          <View
            testID={subId(props, "tick-" + i)}
            style={{ position: "absolute", left: percent(i * 30), width: percent(30), top: 0 }}
          >
            <Text
              style={{
                ...line,
                color: props.theme().text,
                fontSize: props.theme().bodySize,
                fontWeight: "600",
              }}
            >
              {tick(i * 30)}
            </Text>
          </View>
        ));
      }}
      <View
        testID={subId(props, "cursor")}
        style={{
          position: "absolute",
          bottom: 0,
          height: 5,
          width: 5,
          borderRadius: 3,
          left: scale().percent(scale().lead),
          backgroundColor: props.theme().accent,
        }}
      />
    </View>
  );
}

function TimelineRow(props: Scale & { row: () => Station | undefined }) {
  const scale = computed(() => axis(props));
  const focused = computed(() => !!props.row()?.focused);
  return (
    <View
      testID={props.testID}
      style={{
        flex: 1,
        height: "100%",
        minWidth: 0,
        pointerEvents: "none",
        overflow: "hidden",
        justifyContent: "center",
      }}
    >
      {() => {
        const { span, percent } = scale();
        return Array.from({ length: span / 30 }, (_, i) => (
          <View
            style={{
              position: "absolute",
              top: 0,
              bottom: 0,
              width: 1,
              left: percent(30 * i),
              backgroundColor: props.theme().border,
            }}
          />
        ));
      }}
      {() => {
        const row = props.row();
        if (!row) return null;
        const { clip, percent } = scale();
        const current = row.state === "title" ? clip(row) : undefined;
        const untimed =
          row.state === "title" &&
          row.startOffsetMinutes === undefined &&
          row.endOffsetMinutes === undefined &&
          row.title.trim();
        const next = clip(row.next, current?.end);
        function cell(kind: "current" | "next", part: ReturnType<typeof clip>) {
          if (!part) return null;
          const duration = part.end - part.start;
          const selected = () => kind === "current" && focused();
          return (
            <View
              testID={subId(props, kind)}
              style={{
                position: "absolute",
                top: 3,
                bottom: 3,
                left: percent(part.start),
                width: percent(duration),
                overflow: "hidden",
                justifyContent: "center",
                backgroundColor: selected() ? props.theme().accent : props.theme().surface,
                borderLeftWidth: 1,
                borderColor: props.theme().border,
              }}
            >
              {duration >= 8 ? (
                <Text
                  style={{
                    ...line,
                    marginHorizontal: props.theme().gap,
                    color: selected() ? props.theme().onAccent : props.theme().text,
                    fontSize: props.theme().bodySize,
                    fontWeight: "600",
                  }}
                >
                  {part.title}
                </Text>
              ) : null}
              {duration >= 15 && !props.compact() && part.time ? (
                <Text
                  style={{
                    ...line,
                    marginHorizontal: props.theme().gap,
                    color: selected() ? props.theme().onAccent : props.theme().muted,
                    fontSize: props.theme().bodySize,
                  }}
                >
                  {part.time}
                </Text>
              ) : null}
            </View>
          );
        }
        return (
          <>
            {cell("current", current)}
            {cell("next", next)}
            {!current && !next ? (
              <Text
                style={{
                  ...line,
                  marginHorizontal: props.theme().gap,
                  fontSize: props.theme().bodySize,
                  color: props.theme().muted,
                }}
              >
                {untimed || "Schedule unavailable"}
              </Text>
            ) : null}
          </>
        );
      }}
      <View
        testID={subId(props, "cursor")}
        style={{
          position: "absolute",
          top: 0,
          height: 7,
          width: 2,
          left: scale().percent(scale().lead),
          backgroundColor: props.theme().accent,
        }}
      />
    </View>
  );
}

function createPressroomInput(read: () => PressroomFrame) {
  let live = true;
  let carry = 0;
  let last = 0;
  let units: WheelEvent["deltaMode"] | undefined;
  let axisKind: "row" | "page" | undefined;

  const owner = () => (platform.idiom === "phone" || platform.idiom === "pad" ? "native" : "guide");
  const route = computed(() => {
    const f = read();
    return f.covered || f.columnsOpen || !f.rows.length || f.emptyMessage ? "blocked" : owner();
  });

  function cancel() {
    carry = 0;
  }

  const context = computed(() => {
    const f = read();
    return [route(), f.columnsWidth ?? 0, f.listName ?? ""].join("/");
  });
  effect(() => {
    context();
    cancel();
  });
  effect(() => {
    const f = read();
    if (!carry) return;
    const row = carry > 0 ? f.rowDown : f.rowUp;
    const page = carry > 0 ? f.rowsDown : f.rowsUp;
    if ((axisKind === "row" && !row) || (axisKind === "page" && (row || !page))) cancel();
  });
  cleanup(() => {
    live = false;
    cancel();
  });

  function handle(e: WheelEvent) {
    const { x, y } = e.delta;
    if (
      e.modifiers.control ||
      e.modifiers.platform ||
      e.modifiers.shift ||
      !Number.isFinite(x) ||
      !Number.isFinite(y) ||
      Math.abs(x) > Math.abs(y) ||
      !y
    ) {
      return cancel();
    }
    const f = read();
    const row = y > 0 ? f.rowDown : f.rowUp;
    const next = row ?? (y > 0 ? f.rowsDown : f.rowsUp);
    if (!next) return cancel();
    const kind: "row" | "page" = row ? "row" : "page";
    const now = Date.now();
    if (
      now < last ||
      now - last > 220 ||
      axisKind !== kind ||
      units !== e.deltaMode ||
      carry * y < 0
    ) {
      cancel();
    }
    last = now;
    axisKind = kind;
    units = e.deltaMode;
    const unit = units === "lines" ? 1 : 28;
    const total = carry + y;
    const steps = Math.trunc(total / unit);
    carry = total % unit;
    if (!steps) return;
    if (kind === "row" && typeof f.wheelRows === "function") {
      f.wheelRows(Math.max(-9, Math.min(9, steps)));
    } else {
      next();
    }
  }

  const wheel = computed<((event: WheelEvent) => void) | undefined>(() => {
    context();
    if (route() !== "guide") return undefined;
    const listener = (event: WheelEvent) => {
      if (live && wheel() === listener) handle(event);
    };
    return listener;
  });

  return Object.freeze({ wheel, scrollable: () => live && route() === "native", cancel });
}

/**
 * Reusable Pressroom view mounted once per visit. Reads `read()` only inside
 * reactive bindings and derives all colors from `read().theme`.
 */
export function Pressroom(read: () => PressroomFrame): JSX.Element {
  const theme = createTheme(() => read().theme);
  const input = createPressroomInput(read);
  const time = computed(() => read().time);
  const count = computed(() => read().rows.length);
  const covered = computed(() => read().covered);
  const focusIndex = computed(() => read().rows.findIndex((row) => row.focused));
  const inset = computed(() => (read().columnsOpen ? Math.max(0, read().columnsWidth ?? 0) : 0));
  const width = computed(() => windowSize().width - inset());
  const compact = computed(() => width() < 900 || windowSize().height < 600);
  const narrow = computed(() => width() < 500);
  const padding = () => (compact() ? theme().gap : theme().inset);
  const stationWidth = () =>
    narrow() ? Math.min(140, width() * 0.38) : compact() ? 188 : Math.min(350, width() * 0.27);
  const focus = () => read().rows[focusIndex()];
  const closeColumns = () => {
    const frame = read();
    return !frame.covered && frame.columnsOpen ? frame.closeColumns : undefined;
  };
  const rowsUp = () => {
    const frame = read();
    return !frame.covered && frame.rows.length ? frame.rowsUp : undefined;
  };
  const rowsDown = () => {
    const frame = read();
    return !frame.covered && frame.rows.length ? frame.rowsDown : undefined;
  };
  const refresh = () => {
    const frame = read();
    return !frame.covered && !frame.rows.length ? frame.emptyAction.run : undefined;
  };
  const showEmptyAction = () => {
    const frame = read();
    return !frame.covered && !frame.rows.length && !!(frame.emptyAction.run || frame.emptyAction.label.trim());
  };

  const rowIndices = computed<readonly number[]>((previous) => {
    const n = count();
    if (previous && previous.length === n) return previous;
    return Array.from({ length: n }, (_, i) => i);
  });

  const anchors = new Map<number, ReturnType<typeof revealRow>>();

  function renderRow(index: number) {
    const item = () => read().rows[index];
    const focused = computed(() => !!item()?.focused);
    const playing = computed(() => !!item()?.playing);
    const channel = computed(() => nameOf(item()?.channel ?? ""));
    const title = computed(() => item()?.title ?? "");
    const select = () => {
      const frame = read();
      return frame.covered ? undefined : frame.rows[index]?.select;
    };
    const menu = () => {
      const frame = read();
      return frame.covered ? undefined : frame.rows[index]?.menu;
    };
    const focusId = () => item()?.rowKey?.trim() || String(index);
    const hasMenu = computed(() => !!menu());
    const label = () => [channel(), status(item()), title()].filter(Boolean).join(" · ");
    const initials = computed(() =>
      Array.from(channel().trim()).slice(0, 2).join("").toUpperCase(),
    );
    const anchor = revealRow(() => !covered() && focused());
    anchors.set(index, anchor);
    cleanup(() => {
      if (anchors.get(index) === anchor) anchors.delete(index);
    });

    return (
      <View
        testID={"press-row-" + index}
        ref={anchor.ref}
        onLayout={anchor.onLayout}
        style={{
          height: theme().target + (compact() ? 12 : 24),
          flexShrink: 0,
          flexDirection: "row",
          gap: theme().gap,
          marginBottom: theme().gap / 2,
        }}
      >
        <ActionBox
          kind="channel"
          theme={theme}
          command={select}
          focused={focused}
          selected={playing}
          focusable={() => read().focusable?.("news-select-" + focusId())}
          testID={"news-select-" + index}
          label={label}
        >
          <View style={{ flex: 1, flexDirection: "row", gap: theme().gap }}>
            <View
              style={{
                width: stationWidth(),
                paddingLeft: theme().gap,
                flexDirection: "row",
                alignItems: "center",
                gap: theme().gap,
              }}
            >
              {() =>
                narrow() ? null : (
                  <View
                    testID={"press-logo-" + index}
                    style={{
                      width: compact() ? theme().target : theme().target * 1.5,
                      height: theme().target - theme().gap,
                      overflow: "hidden",
                      borderRadius: theme().radius,
                      backgroundColor: theme().background,
                      alignItems: "center",
                      justifyContent: "center",
                    }}
                  >
                    <Text style={{ ...line, fontSize: theme().bodySize, color: theme().muted }}>
                      {initials}
                    </Text>
                    {item()?.logo?.()}
                  </View>
                )
              }
              <View style={{ flex: 1, minWidth: 0, gap: theme().gap / 4 }}>
                <Text
                  style={{
                    ...line,
                    fontWeight: "800",
                    color: theme().text,
                    fontSize: theme().bodySize,
                  }}
                >
                  {channel}
                </Text>
                <Text style={{ ...line, fontSize: theme().bodySize - 2, color: theme().muted }}>
                  {() => status(item())}
                </Text>
              </View>
            </View>
            <TimelineRow
              theme={theme}
              time={time}
              compact={compact}
              row={item}
              testID={"press-airtime-" + index}
            />
          </View>
        </ActionBox>
        <View style={{ width: theme().target }}>
          {() =>
            hasMenu() ? (
              <ActionBox
                kind="button"
                theme={theme}
                command={menu}
                focusable={() => read().focusable?.("news-menu-" + focusId())}
                label={() => channel() + " options"}
                testID={"news-menu-" + index}
              >
                <View style={{ flex: 1, alignItems: "center", justifyContent: "center" }}>
                  <Text style={{ fontSize: theme().bodySize, color: theme().text }}>•••</Text>
                </View>
              </ActionBox>
            ) : null
          }
        </View>
      </View>
    );
  }

  return (
    <View testID="press-root" style={{ flex: 1, minHeight: 0 }}>
      {() =>
        covered() ? null : (
          <View
            testID="press-page"
            style={{
              flex: 1,
              minHeight: 0,
              marginLeft: inset(),
              backgroundColor: theme().background,
              padding: padding(),
              gap: theme().gap,
            }}
          >
            <View
              style={{
                flexDirection: "row",
                height: theme().target,
                alignItems: "center",
                gap: theme().gap,
              }}
            >
              <View
                testID="press-mark"
                style={{ width: 6, height: theme().titleSize, backgroundColor: theme().accent }}
              />
              <Text
                role="header"
                style={{
                  ...line,
                  flex: 1,
                  fontSize: theme().titleSize,
                  fontWeight: "900",
                  color: theme().text,
                }}
              >
                Pressroom
              </Text>
              {() => {
                const list = read().listName?.trim();
                return list ? (
                  <Text
                    testID="press-list"
                    style={{
                      ...line,
                      fontSize: theme().bodySize,
                      color: theme().muted,
                      flexShrink: 1,
                    }}
                  >
                    {list}
                  </Text>
                ) : null;
              }}
              {() =>
                rowsUp() ? (
                  <View style={{ height: theme().target, width: theme().target }}>
                    <ActionBox
                      kind="button"
                      theme={theme}
                      testID="news-rows-up"
                      command={rowsUp}
                      focusable={() => read().focusable?.("news-rows-up")}
                      label={() => "Previous page"}
                    >
                      <View style={{ flex: 1, alignItems: "center", justifyContent: "center" }}>
                        <Text style={{ fontSize: theme().bodySize, color: theme().text }}>▲</Text>
                      </View>
                    </ActionBox>
                  </View>
                ) : null
              }
              {() =>
                rowsDown() ? (
                  <View style={{ height: theme().target, width: theme().target }}>
                    <ActionBox
                      kind="button"
                      theme={theme}
                      testID="news-rows-down"
                      command={rowsDown}
                      focusable={() => read().focusable?.("news-rows-down")}
                      label={() => "Next page"}
                    >
                      <View style={{ flex: 1, alignItems: "center", justifyContent: "center" }}>
                        <Text style={{ fontSize: theme().bodySize, color: theme().text }}>▼</Text>
                      </View>
                    </ActionBox>
                  </View>
                ) : null
              }
              {() =>
                closeColumns() ? (
                  <View style={{ height: theme().target, width: theme().target * 1.6 }}>
                    <ActionBox
                      kind="button"
                      theme={theme}
                      testID="press-close"
                      command={closeColumns}
                      focusable={() => read().focusable?.("press-close")}
                      label={() => "Close"}
                    />
                  </View>
                ) : null
              }
            </View>
            {() =>
              count() ? (
                <View testID="press-focus" style={{ gap: theme().gap / 2 }}>
                  <View style={{ flexDirection: "row", alignItems: "center", gap: theme().gap }}>
                    <Text style={{ ...line, color: theme().muted, fontSize: theme().bodySize }}>
                      {time}
                    </Text>
                    <Text
                      style={{
                        ...line,
                        flex: 1,
                        fontWeight: "700",
                        fontSize: theme().bodySize,
                        color: theme().text,
                      }}
                    >
                      {() => nameOf(focus()?.channel ?? read().channel ?? "")}
                    </Text>
                  </View>
                  <Text
                    style={{
                      ...line,
                      color: theme().text,
                      fontWeight: "800",
                      fontSize: theme().titleSize,
                    }}
                  >
                    {() =>
                      focus()
                        ? focus()?.title || "Schedule unavailable"
                        : read().title || "Schedule unavailable"
                    }
                  </Text>
                  {() => {
                    if (compact()) return null;
                    const detail = scheduled(focus()) ? read().description : read().source;
                    return detail ? (
                      <Text style={{ ...line, color: theme().muted, fontSize: theme().bodySize }}>
                        {detail}
                      </Text>
                    ) : null;
                  }}
                </View>
              ) : null
            }
            {() =>
              count() ? (
                <View style={{ flexDirection: "row", alignItems: "center", gap: theme().gap }}>
                  <Text
                    style={{
                      width: stationWidth(),
                      fontSize: theme().bodySize - 2,
                      color: theme().muted,
                    }}
                  >
                    STATION
                  </Text>
                  <TimelineRuler
                    theme={theme}
                    time={time}
                    compact={compact}
                    testID="press-ruler"
                  />
                  <View style={{ width: theme().target }} />
                </View>
              ) : null
            }
            <Scroll
              scrollable={input.scrollable()}
              style={{ flex: 1, minHeight: 0 }}
              onLayout={() => anchors.get(focusIndex())?.onLayout()}
            >
              <View onWheel={input.wheel()} style={{ flexShrink: 0 }}>
                <Each of={rowIndices()} key={(index) => index}>
                  {(index) => renderRow(index())}
                </Each>
              </View>
              {() =>
                count() ? null : (
                  <View style={{ gap: theme().gap, padding: padding() }}>
                    <Text style={{ fontSize: theme().bodySize, color: theme().text }}>
                      {() => read().emptyMessage || "No stations available"}
                    </Text>
                    {() =>
                      showEmptyAction() ? (
                        <View style={{ height: theme().target }}>
                          <ActionBox
                            kind="button"
                            theme={theme}
                            testID="news-empty"
                            command={refresh}
                            focusable={() => read().focusable?.("news-empty")}
                            label={() => read().emptyAction.label || "Refresh"}
                          />
                        </View>
                      ) : null
                    }
                  </View>
                )
              }
            </Scroll>
          </View>
        )
      }
    </View>
  );
}
