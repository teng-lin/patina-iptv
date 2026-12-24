import { mount, signal, View } from "nsh";
import { DefaultRemoteEditor } from "patina-sdk";

function Preview() {
  const status = signal("Ready");
  return (
    <View style={{ flex: 1 }}>
      {() => DefaultRemoteEditor({
        title: "Keyboard", caption: "Choose a binding", status: status(),
        scale: 1, titleTextSize: 20, rowTextSize: 16, bodyTextSize: 16, captionTextSize: 14,
        closeLabel: "Close", onClose: () => status.set("Closed"),
        rows: [
          { id: "play", label: "Play", focused: true, onPress: () => status.set("Listening") },
          { id: "reset", label: "Reset", focused: false, onPress: () => status.set("Confirm") },
        ],
        confirm: status() === "Confirm" ? {
          question: "Reset bindings?", cancelLabel: "Keep", acceptLabel: "Restore",
          acceptFocused: false,
          onCancel: () => status.set("Cancelled"),
          onAccept: () => status.set("Restored"),
        } : undefined,
      })}
    </View>
  );
}

mount(Preview);
