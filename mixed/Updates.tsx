import { cleanup, computed, effect, nativeModule, screenReaderEnabled, setAccessibilityFocus, Text, View, type ViewRef } from "nsh";
import type { UpdatesFrame } from "./native";

const { UpdatesPilot, NativeUpdatesScroll } = nativeModule<typeof import("./native")>("patina/desktop");

function ActionButton(props: { read: () => UpdatesFrame; surface: number; mount: number; action: number }) {
  const button = computed(() => props.read().buttons.find((b) => b.action === props.action));
  // Keep the button view mounted while its semantic action version is unchanged
  // so background check completions, progress ticks, or focus updates do not
  // recreate the node mid-press, while still retiring stale views when the
  // action is disabled/reenabled or its semantic target changes.
  const version = computed(() => {
    const current = button();
    return current ? current.actionVersion : -1;
  });
  return () => {
    const actionVersion = version();
    if (actionVersion < 0) return null;
    const { surface, mount, action } = props;
    return (
      <View
        testID={`app-update-action-${action}`}
        accessible
        role="button"
        accessibilityLabel={button()?.label ?? ""}
        accessibilityState={{
          disabled: !(button()?.enabled ?? false),
          selected: button()?.focused ?? false,
        }}
        disabled={!(button()?.enabled ?? false)}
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
          opacity: button()?.enabled ? 1 : 0.4,
          backgroundColor: button()?.focused ? props.read().focusedBg : props.read().buttonBg,
        }}
      >
        <Text
          style={{
            maxWidth: "100%",
            textAlign: "center",
            fontFamily: props.read().fontFamily,
            fontWeight: "500",
            fontSize: props.read().layout.buttonSize,
            color: button()?.focused ? props.read().focusedText : props.read().textColor,
          }}
        >
          {button()?.label ?? ""}
        </Text>
      </View>
    );
  };
}

export function updatesFor(read: () => UpdatesFrame) {
  const opening = computed(() => read().mount);
  return () => opening() ? <Updates read={read} /> : null;
}

function Updates(props: { read: () => UpdatesFrame }) {
  const read = () => props.read();
  let opening = read().mount;
  let title: ViewRef | null = null;
  let wasPromptOpen = read().promptOpen;
  let focusRequest = 0;
  const actionListKey = computed(() => {
    const p = read();
    return `${p.surface}:${p.mount}:${p.buttons.map((b) => b.action).join(",")}`;
  });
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
        {() => {
          const [surfacePart, mountPart, listPart] = actionListKey().split(":");
          if (!listPart) return null;
          const surface = Number(surfacePart);
          const mount = Number(mountPart);
          return listPart.split(",").map((id) => (
            <ActionButton read={read} surface={surface} mount={mount} action={Number(id)} />
          ));
        }}
      </View>
    </View>
  );
}
