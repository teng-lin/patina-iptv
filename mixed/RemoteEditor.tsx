// Ordinary UI for the Remote/Keyboard bindings editor.
// OS key capture, D-pad/keyboard focus, Back, and binding persistence stay native in Rust.
import { nativeModule, View } from "nsh";
import type { RemoteEditorCommand, RemoteEditorFrame } from "./native";
import { presentation } from "./Presentation";

const { RemoteEditorPilot } = nativeModule<typeof import("./native")>("patina/desktop");

type Send = (command: RemoteEditorCommand) => void;

export function RemoteEditor(frame: RemoteEditorFrame, send: Send) {
  if (!frame.open || !frame.mount) return null;
  const { surface, mount, version, scale } = frame;
  const press = (action: number) => () => send({ surface, mount, version, action });

  return presentation().DefaultRemoteEditor({
    title: frame.title,
    closeLabel: frame.closeLabel,
    onClose: press(frame.closeAction),
    caption: frame.caption,
    status: frame.status,
    rows: frame.rows.map(row => ({
      id: row.id,
      label: row.label,
      focused: row.focused,
      onPress: press(row.action),
    })),
    confirm: frame.confirmOpen ? {
      question: frame.confirmQuestion,
      cancelLabel: frame.confirmCancelLabel,
      acceptLabel: frame.confirmAcceptLabel,
      acceptFocused: frame.confirmAcceptFocused,
      onCancel: press(frame.confirmCancelAction),
      onAccept: press(frame.confirmAcceptAction),
    } : undefined,
    scale,
    titleTextSize: frame.titleTextSize,
    bodyTextSize: frame.bodyTextSize,
    captionTextSize: frame.captionTextSize,
    rowTextSize: frame.rowTextSize,
  });
}

// Rust supplies one frame from the window that places this editor.
export function remoteEditorChrome(frame: RemoteEditorFrame) {
  return (
    <View testID="tsx-remote-editor-host" style={{ flex: 1 }}>
      {RemoteEditor(frame, (cmd) => RemoteEditorPilot.send(cmd))}
    </View>
  );
}
