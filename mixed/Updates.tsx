import { cleanup, computed, effect, nativeModule, screenReaderEnabled, setAccessibilityFocus, Text, View, type ViewRef } from "nsh";
import type { UpdatesButton, UpdatesFrame } from "./native";

const { UpdatesPilot, NativeUpdatesScroll } = nativeModule<typeof import("./native")>("patina/desktop");

function ActionButton(props: { read: () => UpdatesFrame; surface: number; mount: number; item: () => UpdatesButton }) {
  // Capture the original action and semantic version once for this keyed row.
  // The enclosing <Each> keys rows by `${b.action}:${b.actionVersion}`, so
  // disabling (actionVersion -> 0), reenabling (fresh actionVersion), or a
  // replaced target retires this view and mounts a fresh one, while unchanged
  // actions stay mounted even when sibling buttons are added or removed.
  const initial = props.item();
  const { surface, mount } = props;
  const action = initial.action;
  const actionVersion = initial.actionVersion;
  const label = computed(() => props.item().label);
  const enabled = computed(() => props.item().enabled);
  const focused = computed(() => props.item().focused);
  return (
    <View
      testID={`app-update-action-${action}`}
      accessible
      role="button"
      accessibilityLabel={label()}
      accessibilityState={{
        disabled: !enabled(),
        selected: focused(),
      }}
      disabled={!enabled()}
      onPress={actionVersion > 0
        ? () => UpdatesPilot.send({ surface, mount, actionVersion, action })
        : undefined}
      style={{
        maxWidth: "100%",
        minHeight: props.read().layout.buttonHeight,
        paddingHorizontal: props.read().layout.buttonPadding,
        alignItems: "center",
        justifyContent: "center",
        borderRadius: props.read().buttonRadius,
        opacity: enabled() ? 1 : 0.4,
        backgroundColor: focused() ? props.read().focusedBg : props.read().buttonBg,
      }}
    >
      <Text
        style={{
          maxWidth: "100%",
          textAlign: "center",
          fontFamily: props.read().fontFamily,
          fontWeight: "500",
          fontSize: props.read().layout.buttonSize,
          color: focused() ? props.read().focusedText : props.read().textColor,
        }}
      >
        {label()}
      </Text>
    </View>
  );
}

export function updatesFor(read: () => UpdatesFrame) {
  const opening = computed(() => {
    const p = read();
    return p.mount ? `${p.surface}:${p.mount}` : "";
  });
  return () => opening() ? <Updates read={read} /> : null;
}

function Updates(props: { read: () => UpdatesFrame }) {
  const read = () => props.read();
  const initial = read();
  const surface = initial.surface;
  let opening = initial.mount;
  let title: ViewRef | null = null;
  let wasPromptOpen = initial.promptOpen;
  let focusRequest = 0;
  cleanup(() => cancelAnimationFrame(focusRequest));
  effect(() => {
    const p = read();
    if (p.mount !== opening) {
      cancelAnimationFrame(focusRequest);
      opening = p.mount;
      wasPromptOpen = p.promptOpen;
      return;
    }
    const restore = wasPromptOpen && !p.promptOpen && !p.covered && screenReaderEnabled();
    wasPromptOpen = p.promptOpen;
    if (restore) {
      cancelAnimationFrame(focusRequest);
      const mount = p.mount;
      focusRequest = requestAnimationFrame(() => {
        const current = read();
        if (title && current.mount === mount && !current.promptOpen && !current.covered) setAccessibilityFocus(title);
      });
    }
  });

  const secondary = () => ({
    fontFamily: read().fontFamily,
    color: read().secondaryColor,
    textAlign: "left" as const,
  });

  return (
    <View testID="app-update-panel" style={{
      width: "100%", height: "100%", alignItems: "stretch",
      paddingHorizontal: read().layout.padding,
      paddingVertical: read().layout.paddingY,
      gap: read().layout.gap,
      borderRadius: read().layout.radius,
      backgroundColor: read().panelBg,
    }}>
      <Text ref={(node) => { title = node; }} role="header" style={{
        width: "100%", flexShrink: 0, fontFamily: read().fontFamily,
        fontSize: read().layout.titleSize, color: read().textColor, textAlign: "left",
      }}>{read().title}</Text>
      <Text testID="app-update-status" style={{ ...secondary(), flexShrink: 0, fontSize: read().layout.statusSize }}>{read().status}</Text>
      <Text style={{ ...secondary(), flexShrink: 0, fontSize: read().layout.bodySize }}>{read().details}</Text>
      <Text role="header" style={{ ...secondary(), flexShrink: 0, marginTop: read().layout.headingMargin, fontSize: read().layout.headingSize }}>{read().notesTitle}</Text>
      <NativeUpdatesScroll surface={read().surface} mount={read().mount} style={{flex: 1, width: "100%", minHeight: 0}}
        notes={<View testID="tsx-update-notes" style={{width: "100%"}}>
          <Text style={{ ...secondary(), width: "100%", fontSize: read().layout.bodySize }}>{read().notes}</Text>
        </View>}
      />
      <View style={{ width: "100%", flexDirection: "row", flexWrap: "wrap", justifyContent: "flex-start", gap: read().layout.buttonGap }}>
        <Each
          of={read().buttons}
          key={(b: UpdatesButton) => `${b.action}:${b.actionVersion}`}
        >
          {(item) => <ActionButton read={read} surface={surface} mount={initial.mount} item={item} />}
        </Each>
      </View>
    </View>
  );
}
