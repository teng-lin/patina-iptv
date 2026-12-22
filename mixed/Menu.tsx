import { nativeModule, Scroll, Text, View } from "nsh";
import type {
  DescriptionCommand,
  DescriptionFrame,
  MenuCommand,
  MenuFrame,
  MenuRowFrame,
} from "./native";
import { revealAfterLayout } from "./SettingsPageView";
import { PATINA_THEME } from "./settingsTheme";

const FONT = "Roboto, sans-serif";
const SECONDARY = "#FFFFFFC4";
const DISABLED = "#FFFFFF66";
const { MenuPilot } = nativeModule<typeof import("./native")>("patina/desktop");

type SendMenu = (command: MenuCommand) => void;
type RecordDescription = (command: DescriptionCommand) => void;

function rowTextColor(row: MenuRowFrame): string {
  if (row.focused) return PATINA_THEME.focusedText;
  if (row.isHeading || row.info) return SECONDARY;
  return row.enabled ? PATINA_THEME.listText : DISABLED;
}

function MenuRow(frame: MenuFrame, row: MenuRowFrame, send: SendMenu) {
  const label = row.subtitle ? `${row.title} · ${row.subtitle}` : row.title;
  const role = row.isHeading
    ? "header"
    : row.info
      ? "text"
      : row.hasCheckbox
        ? "checkbox"
        : "menuitem";
  const accessibilityState = row.hasCheckbox
    ? { selected: row.focused, checked: row.checked }
    : { selected: row.focused };
  const disabled = !row.isHeading && !row.info && !row.enabled;
  const reveal = revealAfterLayout(row.focused ? "center" : undefined);
  const onPress = row.hasAction
    ? () =>
        send({
          surface: frame.surface,
          mount: frame.mount,
          version: frame.version,
          action: row.action,
          context: false,
        })
    : undefined;
  const onContext =
    row.hasAction && row.hasContext
      ? () =>
          send({
            surface: frame.surface,
            mount: frame.mount,
            version: frame.version,
            action: row.action,
            context: true,
          })
      : undefined;
  const titleColor = rowTextColor(row);
  const subtitleColor = row.focused ? PATINA_THEME.focusedText : SECONDARY;

  return (
    <View
      ref={reveal.ref}
      onLayout={reveal.onLayout}
      accessible
      role={role}
      accessibilityLabel={label}
      accessibilityState={accessibilityState}
      disabled={disabled}
      onPress={onPress}
      onLongPress={onContext}
      onContextMenu={onContext}
      style={{
        minHeight: Math.round((row.subtitle ? 60 : 48) * frame.scale),
        justifyContent: "center",
        paddingHorizontal: 12 * frame.scale,
        paddingVertical: row.wraps ? 5 * frame.scale : 0,
        borderRadius: 6,
        backgroundColor: row.focused ? PATINA_THEME.focusedCell : "transparent",
      }}
    >
      <View style={{ flexDirection: "row", alignItems: "center" }}>
        {row.hasCheckbox ? (
          <View
            style={{
              width: 20,
              height: 20,
              marginRight: 12 * frame.scale,
              borderRadius: 4,
              borderWidth: 1,
              borderColor: titleColor,
              alignItems: "center",
              justifyContent: "center",
              backgroundColor: row.checked ? frame.accent : "transparent",
            }}
          >
            <Text style={{ fontSize: 13 * frame.scale, color: PATINA_THEME.brightText }}>
              {row.checked ? "✓" : ""}
            </Text>
          </View>
        ) : null}
        <Text
          style={{
            flex: 1,
            minWidth: 0,
            fontFamily: FONT,
            fontSize: row.isHeading ? frame.sectionTextSize : frame.itemTextSize,
            color: titleColor,
            numberOfLines: row.wraps ? 0 : 1,
          }}
        >
          {row.title}
        </Text>
      </View>
      {row.subtitle ? (
        <Text
          style={{
            fontFamily: FONT,
            fontSize: frame.captionTextSize,
            color: subtitleColor,
            numberOfLines: 0,
          }}
        >
          {row.subtitle}
        </Text>
      ) : null}
    </View>
  );
}

export function MenuBody(frame: MenuFrame, send: SendMenu) {
  if (!frame.open || frame.mount === 0) return null;
  return (
    <View style={{ flex: 1, minHeight: 0 }}>
      {frame.fixedHeading ? (
        <View
          style={{
            flexShrink: 0,
            paddingHorizontal: 12 * frame.scale,
            paddingVertical: 12 * frame.scale,
            backgroundColor: frame.altBg,
          }}
        >
          <Text
            testID="menu-title"
            role="header"
            accessibilityLabel={frame.fixedHeading}
            style={{
              fontFamily: FONT,
              fontSize: frame.titleTextSize,
              color: PATINA_THEME.listText,
              numberOfLines: 1,
            }}
          >
            {frame.fixedHeading}
          </Text>
        </View>
      ) : null}
      <View testID="menu-scroll-viewport" style={{ flex: 1, minHeight: 0, overflow: "hidden" }}>
        <Scroll style={{ flex: 1 }}>
          {frame.rows.map((row) => MenuRow(frame, row, send))}
        </Scroll>
      </View>
    </View>
  );
}

export function DescriptionBody(frame: DescriptionFrame, record: RecordDescription) {
  if (!frame.open || frame.mount === 0) return null;
  return (
    <View
      testID="tsx-description-card"
      style={{
        gap: 10,
        padding: 24,
        borderRadius: 12,
        backgroundColor: frame.panelBg,
      }}
    >
      <Text
        style={{
          fontFamily: FONT,
          fontWeight: "500",
          fontSize: frame.titleTextSize,
          color: PATINA_THEME.listText,
        }}
      >
        {frame.title}
      </Text>
      <Text
        style={{
          fontFamily: FONT,
          fontSize: frame.subtitleTextSize,
          color: SECONDARY,
        }}
      >
        {frame.subtitle}
      </Text>
      <Text
        style={{
          fontFamily: FONT,
          fontSize: frame.bodyTextSize,
          color: PATINA_THEME.listText,
        }}
      >
        {frame.body}
      </Text>
      {frame.canRecord ? (
        <View
          accessible
          role="button"
          accessibilityLabel={frame.recordLabel}
          onPress={() =>
            record({
              surface: frame.surface,
              mount: frame.mount,
              version: frame.version,
            })
          }
          style={{
            minHeight: Math.round(48 * frame.scale),
            paddingHorizontal: 20 * frame.scale,
            alignItems: "center",
            justifyContent: "center",
            borderRadius: 6,
            backgroundColor: PATINA_THEME.focusedCell,
          }}
        >
          <Text
            style={{
              fontFamily: FONT,
              fontWeight: "500",
              fontSize: frame.buttonTextSize,
              color: PATINA_THEME.focusedText,
            }}
          >
            {frame.recordLabel}
          </Text>
        </View>
      ) : null}
    </View>
  );
}

// Rust places each Menu, PlaylistMenu, and Description renderer with the frame
// of the active window and mount.
export function menuChromeRenderers() {
  const sendMenu: SendMenu = (command) => MenuPilot.sendMenu(command);
  const sendPlaylistMenu: SendMenu = (command) => MenuPilot.sendPlaylistMenu(command);
  const recordDescription: RecordDescription = (command) => MenuPilot.recordDescription(command);
  return {
    menu: (frame: MenuFrame) => (
      <View testID="tsx-menu" style={{ flex: 1, minHeight: 0 }}>
        {MenuBody(frame, sendMenu)}
      </View>
    ),
    playlistMenu: (frame: MenuFrame) => (
      <View testID="tsx-playlist-menu" style={{ flex: 1, minHeight: 0 }}>
        {MenuBody(frame, sendPlaylistMenu)}
      </View>
    ),
    description: (frame: DescriptionFrame) => (
      <View testID="tsx-description" style={{ width: "100%" }}>
        {DescriptionBody(frame, recordDescription)}
      </View>
    ),
  };
}
