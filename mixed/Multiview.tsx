import { nativeModule } from "nsh";
import type { MultiviewControlsFrame, MultiviewMenuFrame } from "./native";
import { presentation } from "./Presentation";

const { MultiviewPilot } = nativeModule<typeof import("./native")>("patina/desktop");

// Rust places this content in the toolbar, hint, or current tile's action row.
export function MultiviewControls(frame: MultiviewControlsFrame) {
  const { mount, version, size, radius, textSize, background, mutedText, hint, limit } = frame;
  return presentation().DefaultMultiviewControls({
    size, radius, textSize, background, mutedText, hint, limit,
    buttons: hint ? [] : frame.buttons.map(({ id, label, text, icon, action }) => ({
      testID: id,
      label,
      text,
      icon,
      onPress: () => { void MultiviewPilot.sendControl({ mount, version, action }); },
    })),
  });
}

export function MultiviewMenu(frame: MultiviewMenuFrame) {
  if (!frame.mount) return null;
  const { mount, version, rowHeight, rowGap, rowInset, radius, textSize } = frame;
  const send = (action: number) => MultiviewPilot.send({ mount, version, action });
  return presentation().DefaultMultiviewMenu({
    rowHeight, rowGap, rowInset, radius, textSize,
    rows: frame.labels.map((label, action) => ({
      label,
      focused: action === frame.focused,
      onPress: () => { void send(action); },
    })),
  });
}
