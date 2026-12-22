// Ordinary UI for the Remote/Keyboard bindings editor.
// OS key capture, D-pad/keyboard focus, Back, and binding persistence stay native in Rust.
import { nativeModule, Text, View } from "nsh";
import type { RemoteEditorCommand, RemoteEditorFrame, RemoteEditorRowFrame } from "./native";
import { PATINA_THEME } from "./settingsTheme";

const { RemoteEditorPilot } = nativeModule<typeof import("./native")>("patina/desktop");

type Send = (command: RemoteEditorCommand) => void;

export function RemoteEditor(frame: RemoteEditorFrame, send: Send) {
  if (!frame.open || !frame.mount) return null;
  const { surface, mount, version, scale } = frame;
  const fire = (action: number) => send({ surface, mount, version, action });

  const actionButton = (
    id: string | undefined,
    label: string,
    focused: boolean,
    action: number,
    hiddenFromA11y: boolean,
  ) => (
    <View
      testID={id}
      accessible
      role="button"
      accessibilityLabel={label}
      accessibilityElementsHidden={hiddenFromA11y}
      onPress={() => fire(action)}
      style={{
        minHeight: Math.round(48 * scale),
        paddingHorizontal: Math.round(16 * scale),
        justifyContent: "center",
        borderRadius: 6,
        backgroundColor: focused ? "#FFFFFF44" : "#FFFFFF1A",
      }}
    >
      <Text
        style={{
          color: PATINA_THEME.listText,
          fontFamily: "Roboto, sans-serif",
          fontSize: frame.rowTextSize,
          fontWeight: focused ? "600" : "400",
        }}
      >
        {label}
      </Text>
    </View>
  );

  return (
    <View testID="tsx-remote-editor" style={{ flex: 1, gap: Math.round(12 * scale) }}>
      <View
        accessibilityElementsHidden={frame.confirmOpen}
        style={{
          flexDirection: "row",
          alignItems: "center",
          justifyContent: "space-between",
          gap: Math.round(12 * scale),
        }}
      >
        <Text
          testID="tsx-remote-editor-title"
          style={{
            color: PATINA_THEME.listText,
            fontFamily: "Roboto, sans-serif",
            fontSize: frame.titleTextSize,
            fontWeight: "600",
          }}
        >
          {frame.title}
        </Text>
        <View
          testID="tsx-remote-editor-close"
          accessible
          role="button"
          accessibilityLabel={frame.closeLabel}
          onPress={() => fire(frame.closeAction)}
          style={{
            minHeight: Math.round(48 * scale),
            paddingHorizontal: Math.round(20 * scale),
            alignItems: "center",
            justifyContent: "center",
            borderRadius: 6,
            backgroundColor: "#FFFFFF2C",
          }}
        >
          <Text
            style={{
              color: PATINA_THEME.listText,
              fontFamily: "Roboto, sans-serif",
              fontSize: frame.rowTextSize,
              fontWeight: "500",
            }}
          >
            {frame.closeLabel}
          </Text>
        </View>
      </View>

      <Text
        accessibilityElementsHidden={frame.confirmOpen}
        style={{
          color: "#FFFFFF99",
          fontFamily: "Roboto, sans-serif",
          fontSize: frame.captionTextSize,
        }}
      >
        {frame.caption}
      </Text>

      <Text
        testID="tsx-remote-editor-status"
        accessibilityElementsHidden={frame.confirmOpen}
        style={{
          color: PATINA_THEME.listText,
          fontFamily: "Roboto, sans-serif",
          fontSize: frame.bodyTextSize,
        }}
      >
        {frame.status}
      </Text>

      <View style={{ gap: Math.round(8 * scale) }}>
        {frame.rows.map((row: RemoteEditorRowFrame) =>
          actionButton(row.id, row.label, row.focused, row.action, frame.confirmOpen),
        )}
      </View>

      {frame.confirmOpen ? (
        <View
          testID="tsx-remote-editor-confirm"
          style={{
            position: "absolute",
            top: 0,
            right: 0,
            bottom: 0,
            left: 0,
            alignItems: "center",
            justifyContent: "center",
            backgroundColor: "#000000BE",
          }}
        >
          <View
            style={{
              width: Math.round(600 * scale),
              padding: Math.round(24 * scale),
              gap: Math.round(12 * scale),
              borderRadius: 12,
              backgroundColor: "#1B2631",
            }}
          >
            <Text
              style={{
                color: PATINA_THEME.listText,
                fontFamily: "Roboto, sans-serif",
                fontSize: frame.titleTextSize,
                fontWeight: "600",
              }}
            >
              {frame.confirmQuestion}
            </Text>
            {actionButton(
              "tsx-remote-editor-confirm-cancel",
              frame.confirmCancelLabel,
              !frame.confirmAcceptFocused,
              frame.confirmCancelAction,
              false,
            )}
            {actionButton(
              "tsx-remote-editor-confirm-accept",
              frame.confirmAcceptLabel,
              frame.confirmAcceptFocused,
              frame.confirmAcceptAction,
              false,
            )}
          </View>
        </View>
      ) : null}
    </View>
  );
}

// Rust supplies one frame from the window that places this editor.
export function remoteEditorChrome(frame: RemoteEditorFrame) {
  return (
    <View testID="tsx-remote-editor-host" style={{ flex: 1 }}>
      {RemoteEditor(frame, (cmd) => RemoteEditorPilot.send(cmd))}
    </View>
  );
}
