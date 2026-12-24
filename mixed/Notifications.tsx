import { cleanup, computed, effect, setAccessibilityFocus, Text, View, type ViewRef } from "nsh";
import type { NotificationFrame, NotificationsPilotModule, PictureModeFrame } from "./native";
import { presentation } from "./Presentation";
import { PassiveToastBubble } from "./ToastBubble";

export function Toast(frame: NotificationFrame, activate?: (frame: NotificationFrame) => void) {
  if (!frame.mount) return null;
  const { button, style, targetSize } = frame;
  const action = button && activate ? activate.bind(null, { ...frame }) : undefined;
  const { scale, bodySize, fontFamily, textColor, radius } = style;
  return (
    <View testID="tsx-toast" style={{ maxWidth: "100%", pointerEvents: "box-none" }}>
      {button && action ? (
        presentation().DefaultActionToast({
          text: frame.text, scale, bodySize, fontFamily, textColor, radius, targetSize,
          label: button.label, selected: button.selected, focusable: button.focusable,
          background: button.background, foreground: button.foreground, hover: button.hover,
          onPress: action,
        })
      ) : (
        PassiveToastBubble(frame.text, style, "toast-bubble")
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
