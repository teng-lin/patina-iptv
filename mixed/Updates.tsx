import { cleanup, computed, effect, nativeModule, screenReaderEnabled, setAccessibilityFocus, Text, View, type ViewRef } from "nsh";
import type { UpdatesFrame } from "./native";

const { UpdatesPilot, NativeUpdatesScroll } = nativeModule<typeof import("./native")>("patina/desktop");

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
          const p = read();
          return p.buttons.map((button) => (
            <View testID={`app-update-action-${button.action}`} accessible role="button" accessibilityLabel={button.label} accessibilityState={{ disabled: !button.enabled, selected: button.focused }} disabled={!button.enabled}
              onPress={() => UpdatesPilot.send({ surface: p.surface, mount: p.mount, actionVersion: button.actionVersion, action: button.action })}
              style={{
                maxWidth: "100%", minHeight: p.layout.buttonHeight,
                paddingHorizontal: p.layout.buttonPadding,
                alignItems: "center", justifyContent: "center", borderRadius: p.buttonRadius,
                opacity: button.enabled ? 1 : 0.4,
                backgroundColor: button.focused ? p.focusedBg : p.buttonBg,
              }}>
              <Text style={{ maxWidth: "100%", textAlign: "center", fontFamily: p.fontFamily,
                fontWeight: "500", fontSize: p.layout.buttonSize,
                color: button.focused ? p.focusedText : p.textColor }}>{button.label}</Text>
            </View>
          ));
        }}
      </View>
    </View>
  );
}
