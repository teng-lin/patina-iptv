import { Text, View } from "nsh";
import { PATINA_THEME } from "./DefaultTheme";

export type DefaultRemoteEditorProps = Readonly<{
  title: string;
  closeLabel: string;
  onClose: () => void;
  caption: string;
  status: string;
  rows: readonly Readonly<{
    id: string;
    label: string;
    focused: boolean;
    onPress: () => void;
  }>[];
  confirm?: Readonly<{
    question: string;
    cancelLabel: string;
    acceptLabel: string;
    acceptFocused: boolean;
    onCancel: () => void;
    onAccept: () => void;
  }>;
  scale: number;
  titleTextSize: number;
  bodyTextSize: number;
  captionTextSize: number;
  rowTextSize: number;
}>;

export function DefaultRemoteEditor(props: DefaultRemoteEditorProps) {
  const { scale, confirm } = props;
  const actionButton = (
    id: string,
    label: string,
    focused: boolean,
    onPress: () => void,
    hiddenFromA11y: boolean,
  ) => (
    <View
      testID={id}
      accessible
      role="button"
      accessibilityLabel={label}
      accessibilityElementsHidden={hiddenFromA11y}
      onPress={onPress}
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
          fontSize: props.rowTextSize,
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
        accessibilityElementsHidden={!!confirm}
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
            fontSize: props.titleTextSize,
            fontWeight: "600",
          }}
        >
          {props.title}
        </Text>
        <View
          testID="tsx-remote-editor-close"
          accessible
          role="button"
          accessibilityLabel={props.closeLabel}
          onPress={props.onClose}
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
              fontSize: props.rowTextSize,
              fontWeight: "500",
            }}
          >
            {props.closeLabel}
          </Text>
        </View>
      </View>

      <Text
        accessibilityElementsHidden={!!confirm}
        style={{
          color: "#FFFFFF99",
          fontFamily: "Roboto, sans-serif",
          fontSize: props.captionTextSize,
        }}
      >
        {props.caption}
      </Text>

      <Text
        testID="tsx-remote-editor-status"
        accessibilityElementsHidden={!!confirm}
        style={{
          color: PATINA_THEME.listText,
          fontFamily: "Roboto, sans-serif",
          fontSize: props.bodyTextSize,
        }}
      >
        {props.status}
      </Text>

      <View style={{ gap: Math.round(8 * scale) }}>
        {props.rows.map(row =>
          actionButton(row.id, row.label, row.focused, row.onPress, !!confirm),
        )}
      </View>

      {confirm ? (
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
                fontSize: props.titleTextSize,
                fontWeight: "600",
              }}
            >
              {confirm.question}
            </Text>
            {actionButton(
              "tsx-remote-editor-confirm-cancel",
              confirm.cancelLabel,
              !confirm.acceptFocused,
              confirm.onCancel,
              false,
            )}
            {actionButton(
              "tsx-remote-editor-confirm-accept",
              confirm.acceptLabel,
              confirm.acceptFocused,
              confirm.onAccept,
              false,
            )}
          </View>
        </View>
      ) : null}
    </View>
  );
}
