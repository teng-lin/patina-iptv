import { cleanup, computed, effect, setAccessibilityFocus, Text, View, type ViewRef } from "nsh";
import type { NotificationFrame, NotificationsPilotModule, PictureModeFrame } from "./native";

export function Toast(frame: NotificationFrame, activate?: (frame: NotificationFrame) => void) {
  if (!frame.mount) return null;
  const { button, style, targetSize } = frame;
  const { scale, bodySize, fontFamily, textColor, radius } = style;
  const body = { fontSize: bodySize, fontFamily, color: textColor };
  return (
    <View testID="tsx-toast" style={{ maxWidth: "100%", pointerEvents: "box-none" }}>
      {button && activate ? (
        <View
          testID="toast-bubble"
          style={{
            maxWidth: "100%", minHeight: targetSize, flexDirection: "row", alignItems: "center",
            paddingLeft: 14 * scale, paddingRight: 4 * scale, paddingVertical: 4 * scale,
            gap: 12 * scale, backgroundColor: "#000000E8", borderRadius: radius, pointerEvents: "box-none",
          }}
        >
          <Text style={{ ...body, flexShrink: 1, paddingVertical: 8 * scale }}>{frame.text}</Text>
          <View
            testID="toast-action"
            role="button"
            accessible
            accessibilityLabel={button.label}
            accessibilityState={{ selected: button.selected }}
            focusable={button.focusable}
            onPress={() => activate(frame)}
            hoverStyle={{ backgroundColor: button.hover }}
            style={{
              minWidth: targetSize, minHeight: targetSize, paddingHorizontal: 10 * scale,
              borderRadius: radius, backgroundColor: button.background, alignItems: "center",
              justifyContent: "center", cursor: "pointer",
            }}
          >
            <Text style={{ ...body, color: button.foreground, fontWeight: "500" }}>{button.label}</Text>
          </View>
        </View>
      ) : (
        <Text
          testID="toast-bubble"
          style={{
            ...body, maxWidth: "100%", paddingHorizontal: 18 * scale, paddingVertical: 12 * scale,
            borderRadius: radius, backgroundColor: "#000000C0",
          }}
        >
          {frame.text}
        </Text>
      )}
    </View>
  );
}

export function pictureMode(read: () => PictureModeFrame, api: NotificationsPilotModule) {
  const identity = computed(() => read().mount ? `${read().mount}/${read().revision}/${read().trialId}` : "");
  return () => {
    const id = identity();
    return id ? <PictureMode read={read} current={() => identity() === id} api={api} /> : null;
  };
}

function PictureMode(props: {
  read: () => PictureModeFrame;
  current: () => boolean;
  api: NotificationsPilotModule;
}) {
  const read = props.read;
  const { mount, revision } = read();
  const scale = () => read().style.scale;
  const font = () => read().style.fontFamily;
  const focus = computed(() => read().focus);
  const buttons: (ViewRef | null)[] = [null, null];
  let pending: number | undefined;
  const focusButton = () => {
    if (pending !== undefined) cancelAnimationFrame(pending);
    const index = focus();
    pending = requestAnimationFrame(() => {
      const button = buttons[index];
      if (props.current() && focus() === index && button) setAccessibilityFocus(button);
    });
  };
  effect(focusButton);
  cleanup(() => {
    if (pending !== undefined) cancelAnimationFrame(pending);
  });

  const button = (index: 0 | 1, label: () => string, choose: (mount: number, revision: number) => void) => {
    const highlighted = () => focus() === index && read().showFocus;
    return (
      <View
        ref={(node) => { buttons[index] = node; }}
        role="button"
        accessible
        accessibilityLabel={label()}
        accessibilityState={{ selected: focus() === index }}
        onPress={() => {
          if (!props.current()) return;
          choose(mount, revision);
        }}
        style={{
          minHeight: read().targetSize, maxWidth: "100%", paddingHorizontal: 20 * scale(),
          alignItems: "center", justifyContent: "center", borderRadius: read().style.radius,
          backgroundColor: highlighted() ? read().focusColor : read().restingColor,
        }}
      >
        <Text style={{
          fontFamily: font(), fontWeight: "500", fontSize: read().buttonSize, textAlign: "center",
          color: highlighted() ? read().focusText : read().style.textColor, maxWidth: "100%",
        }}>{label()}</Text>
      </View>
    );
  };
  return (
    <View testID="tsx-picture-mode-trial" style={{ width: 560 * scale(), maxWidth: "95%" }}>
      <View testID="keep-picture-mode" style={{
        padding: 24 * scale(), borderRadius: 16 * scale(), backgroundColor: read().panel,
      }}>
        <Text style={{ fontFamily: font(), fontSize: read().titleSize, color: read().style.textColor }}>
          {read().title}
        </Text>
        <Text style={{ fontFamily: font(), fontSize: read().style.bodySize, color: read().detailColor }}>
          {read().detail}
        </Text>
        <View style={{ flexDirection: "row", gap: 12 * scale() }}>
          {button(0, () => read().revert, props.api.revertPictureMode)}
          {button(1, () => read().keep, props.api.keepPictureMode)}
        </View>
      </View>
    </View>
  );
}
