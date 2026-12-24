import { cleanup, computed, mount, signal, Text, View } from "nsh";
import { createRetainedRows, type RetainedRow, type RowId } from "./patina-sdk/rows";

type Mode = "recycled" | "index" | "unsafe" | "anonymous" | "duplicate" | "token";

type DemoRow = Readonly<{
  id: RowId;
  n: number;
  rev: number;
  focused: boolean;
  channel: string;
  title: string;
  select: () => void;
  menu: () => void;
}>;

const ROWS = 9;
const state = signal({ top: 40, focus: 3, rev: 0, covered: false });
const pageState = signal<{ mode: Mode; gen: number }>({ mode: "recycled", gen: 0 });
const log = signal("idle");
const rowMounts = signal(0);

function step(dTop: number, dFocus: number, covered?: boolean) {
  const s = state();
  state.set({
    top: s.top + dTop,
    focus: s.focus + dFocus,
    rev: s.rev + 1,
    covered: covered ?? s.covered,
  });
}

function makeRow(n: number, focused: boolean, rev: number, m: Mode, i: number): DemoRow {
  const rawId: RowId = (n * 7919) % 100003;
  const id: RowId =
    m === "index"
      ? undefined
      : m === "anonymous" && i === 3
        ? ""
        : m === "duplicate" && i === 3
          ? ((state().top + 2) * 7919) % 100003
          : rawId;
  return {
    id,
    n,
    rev,
    focused,
    channel: "Channel " + n,
    title: "Program " + n + " " + ".".repeat((n % 5) + 1),
    select: () => log.set("select:" + n + "@" + rev),
    menu: () => log.set("menu:" + n + "@" + rev),
  };
}

const frame = computed(() => {
  const s = state();
  const m = pageState().mode;
  return {
    covered: s.covered,
    rows: Array.from({ length: ROWS }, (_, i) =>
      makeRow(s.top + i, i === s.focus, s.rev, m, i),
    ),
  };
});

function RowBand(props: {
  item: () => RetainedRow<DemoRow>;
  unsafe: boolean;
}) {
  rowMounts.set(rowMounts() + 1);
  const row = () => props.item().row;
  const idx = computed(() => props.item().index);
  const offerKey = computed(() => props.item().offerKey);
  const channel = computed(() => row().channel);
  const title = computed(() => row().title);
  const focused = computed(() => row().focused);

  return (
    <View
      style={{
        flexDirection: "row",
        height: 48,
        backgroundColor: focused() ? "#68EFCB" : "#1A283C",
      }}
    >
      <View style={{ flex: 1, minWidth: 0, justifyContent: "center", pointerEvents: "none" }}>
        <Text style={{ fontSize: 14, color: focused() ? "#090C13" : "#FFFFFF", numberOfLines: 1 }}>
          {channel()}
        </Text>
        <Text style={{ fontSize: 12, color: focused() ? "#204842" : "#B7C2D2", numberOfLines: 1 }}>
          {title() + (focused() ? " [focused]" : "")}
        </Text>
      </View>

      {props.unsafe ? (
        <View
          testID={"hit-" + idx()}
          accessible
          role="button"
          accessibilityLabel={channel()}
          onPress={() => row().select()}
          onTouchEnd={() => row().select()}
          style={{ position: "absolute", left: 0, right: 48, top: 0, bottom: 0 }}
        />
      ) : (
        <Each of={[offerKey()]} key={(k) => k}>
          {(keySig) => {
            const capturedKey = keySig();
            const captured = row().select;
            let live = true;
            cleanup(() => {
              live = false;
            });
            const fire = () => {
              if (live && offerKey() === capturedKey) captured();
            };
            return (
              <View
                testID={"hit-" + idx()}
                accessible
                role="button"
                accessibilityLabel={channel()}
                onPress={fire}
                onTouchEnd={fire}
                style={{ position: "absolute", left: 0, right: 48, top: 0, bottom: 0 }}
              />
            );
          }}
        </Each>
      )}

      <View style={{ width: 48, height: 48, justifyContent: "center" }}>
        {props.unsafe ? (
          <View
            testID={"menu-" + idx()}
            accessible
            role="button"
            accessibilityLabel={"Menu " + channel()}
            onPress={() => row().menu()}
            onTouchEnd={() => row().menu()}
            style={{ width: 48, height: 48 }}
          />
        ) : (
          <Each of={[offerKey()]} key={(k) => k}>
            {(keySig) => {
              const capturedKey = keySig();
              const captured = row().menu;
              let live = true;
              cleanup(() => {
                live = false;
              });
              const fire = () => {
                if (live && offerKey() === capturedKey) captured();
              };
              return (
                <View
                  testID={"menu-" + idx()}
                  accessible
                  role="button"
                  accessibilityLabel={"Menu " + channel()}
                  onPress={fire}
                  onTouchEnd={fire}
                  style={{ width: 48, height: 48 }}
                />
              );
            }}
          </Each>
        )}
      </View>
    </View>
  );
}

function Page(props: { mode: Mode }) {
  const retained = createRetainedRows(frame, {
    id: (r) => r.id,
    // A per-row revision says nothing about which row it belongs to.
    offer: props.mode === "token" ? () => 1 : undefined,
  });

  return (
    <View testID={"page-" + props.mode} style={{ flex: 1 }}>
      <Each of={retained.rows()} key={(r) => r.viewKey}>
        {(item) => <RowBand item={item} unsafe={props.mode === "unsafe"} />}
      </Each>
    </View>
  );
}

const ctrl = (id: string, onPress: () => void) => (
  <View testID={id} accessible role="button" onPress={onPress} style={{ width: 20, height: 24 }} />
);

mount(() => (
  <View style={{ width: 360, height: 560 }}>
    <View style={{ flexDirection: "row", height: 24 }}>
      {ctrl("slide-down", () => step(1, 0))}
      {ctrl("slide-up", () => step(-1, 0))}
      {ctrl("page-down", () => step(ROWS, 0))}
      {ctrl("focus-down", () => step(0, 1))}
      {ctrl("focus-up", () => step(0, -1))}
      {ctrl("republish", () => step(0, 0))}
      {ctrl("cover-on", () => step(0, 0, true))}
      {ctrl("cover-off", () => step(0, 0, false))}
      {ctrl("arm-slide", () => { setTimeout(() => step(1, 0), 120); })}
      {ctrl("arm-cover", () => { setTimeout(() => step(0, 0, true), 120); })}
      {ctrl("arm-republish", () => { setTimeout(() => step(0, 0), 120); })}
      {(["recycled", "index", "unsafe", "anonymous", "duplicate", "token"] as Mode[]).map((m) =>
        ctrl("mode-" + m, () => {
          log.set("idle");
          rowMounts.set(0);
          state.set({ top: 40, focus: 3, rev: 0, covered: false });
          pageState.set({ mode: m, gen: pageState().gen + 1 });
        }),
      )}
    </View>
    <Text testID="log" style={{ height: 20 }}>{"log:" + log()}</Text>
    <Text testID="mounts" style={{ height: 20 }}>{"mounts:" + rowMounts()}</Text>
    <Text testID="rev" style={{ height: 20 }}>{"rev:" + state().rev}</Text>
    <Each of={[pageState()]} key={(p) => p.gen}>
      {(p) => <Page mode={p().mode} />}
    </Each>
  </View>
));
