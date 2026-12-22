import { nativeModule, Scroll, Text, View } from "nsh";

import type {
  PlaylistsActionItem,
  PlaylistsDetailField,
  PlaylistsFrame,
} from "./native";
import { revealAfterLayout } from "./SettingsPageView";
import { PATINA_THEME, SETTINGS_LAYOUT } from "./settingsTheme";

const { PlaylistsPilot } = nativeModule<typeof import("./native")>("patina/desktop");

function sendAction(panel: PlaylistsFrame, action: number) {
  if (!action || panel.covered) return;
  PlaylistsPilot.send({
    surface: panel.surface,
    mount: panel.mount,
    version: panel.version,
    action,
  });
}

function buttonRow(panel: PlaylistsFrame, item: PlaylistsActionItem, fullWidth: boolean) {
  const reveal = revealAfterLayout(item.focused ? "nearest" : undefined);
  const bg = item.focused
    ? PATINA_THEME.focusedCell
    : item.destructive
      ? "#5A2424"
      : item.active
        ? "#2C4A63"
        : "#1B2631";
  const fg = item.disabled
    ? PATINA_THEME.disabledText
    : item.focused
      ? item.destructive
        ? PATINA_THEME.errorFocused
        : PATINA_THEME.focusedText
      : item.destructive
        ? PATINA_THEME.error
        : PATINA_THEME.listText;
  return (
    <View
      ref={reveal.ref}
      onLayout={reveal.onLayout}
      testID={item.id}
      accessible
      role="button"
      accessibilityLabel={item.title}
      accessibilityState={{
        selected: item.active || item.focused,
        disabled: item.disabled,
      }}
      disabled={item.disabled}
      onPress={() => {
        if (!item.disabled) sendAction(panel, item.action);
      }}
      style={{
        backgroundColor: bg,
        paddingVertical: 10,
        paddingHorizontal: 14,
        borderRadius: SETTINGS_LAYOUT.rowRadius,
        ...(fullWidth ? { width: "100%" } : {}),
      }}
    >
      <Text style={{ fontSize: 15, color: fg }}>{item.title}</Text>
    </View>
  );
}

function detailField(panel: PlaylistsFrame, field: PlaylistsDetailField) {
  const reveal = revealAfterLayout(field.focused ? "nearest" : undefined);
  const bg = field.focused ? PATINA_THEME.focusedCell : PATINA_THEME.restingBg;
  const labelColor = field.focused
    ? PATINA_THEME.focusedSecondary
    : PATINA_THEME.secondaryText;
  const valueColor = field.focused
    ? PATINA_THEME.focusedText
    : PATINA_THEME.listText;
  return (
    <View
      ref={reveal.ref}
      onLayout={reveal.onLayout}
      testID={field.id}
      accessible
      role="button"
      accessibilityLabel={`${field.label}: ${field.value}`}
      accessibilityState={{ selected: field.focused, disabled: panel.covered }}
      disabled={panel.covered}
      onPress={() => sendAction(panel, field.action)}
      style={{
        backgroundColor: bg,
        paddingVertical: 8,
        paddingHorizontal: 12,
        borderRadius: SETTINGS_LAYOUT.rowRadius,
        gap: 2,
        width: "100%",
      }}
    >
      <Text style={{ fontSize: 13, color: labelColor }}>{field.label}</Text>
      <Text style={{ fontSize: 15, color: valueColor }}>{field.value}</Text>
      {field.error ? (
        <Text
          style={{
            fontSize: 13,
            color: field.focused ? PATINA_THEME.errorFocused : PATINA_THEME.error,
          }}
        >
          {field.error}
        </Text>
      ) : null}
    </View>
  );
}

export function PlaylistsHeader(panel: PlaylistsFrame) {
  if (!panel.open || !panel.title) return null;

  const headerDisabled = panel.covered || !!panel.sheetKind;

  return (
    <View
      testID="playlists-pilot-header"
      style={{
        gap: 10,
        paddingBottom: 12,
        borderBottomWidth: 1,
        borderColor: "#243240",
      }}
    >
      <View style={{ flexDirection: "row", alignItems: "center", gap: 12 }}>
        <View
          testID="playlists-close"
          accessible
          role="button"
          accessibilityLabel={panel.closeLabel}
          accessibilityState={{ disabled: headerDisabled }}
          disabled={headerDisabled}
          onPress={() => {
            if (!headerDisabled) sendAction(panel, panel.close);
          }}
          style={{
            backgroundColor: "#1B2631",
            paddingVertical: 8,
            paddingHorizontal: 12,
            borderRadius: SETTINGS_LAYOUT.rowRadius,
          }}
        >
          <Text
            style={{
              fontSize: 15,
              color: headerDisabled ? PATINA_THEME.disabledText : PATINA_THEME.listText,
            }}
          >
            {panel.closeLabel}
          </Text>
        </View>
        <Text
          testID="playlists-pilot-title"
          role="header"
          style={{ fontSize: 22, color: PATINA_THEME.brightText }}
        >
          {panel.title}
        </Text>
        <Text
          testID="playlists-status-summary"
          style={{ fontSize: 15, color: PATINA_THEME.secondaryText }}
        >
          {panel.statusSummary}
        </Text>
      </View>

      {panel.hint ? (
        <Text
          testID="playlists-pilot-hint"
          style={{ fontSize: 14, color: PATINA_THEME.secondaryText }}
        >
          {panel.hint}
        </Text>
      ) : null}

      {panel.actions.length > 0 ? (
        <View
          testID="playlists-pilot-actions"
          style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}
        >
          {panel.actions.map((item) => buttonRow(panel, item, false))}
        </View>
      ) : null}
    </View>
  );
}

export function PlaylistsModal(panel: PlaylistsFrame) {
  if (!panel.open || !panel.sheetKind) return null;

  const isActions = panel.sheetKind === "actions";
  const isDetails = panel.sheetKind === "details";
  const cardStyle = panel.sheetSidePanel
    ? ({
        width: 400,
        maxWidth: "100%",
        height: "100%",
        paddingHorizontal: 14,
        paddingVertical: 18,
        gap: 8,
        backgroundColor: "#141D26",
      } as const)
    : ({
        width: 640,
        maxWidth: "92%",
        padding: 20,
        gap: 10,
        borderRadius: 10,
        backgroundColor: "#141D26",
      } as const);

  return (
    <View
      style={{
        position: "absolute",
        top: 0,
        left: 0,
        right: 0,
        bottom: 0,
        alignItems: panel.sheetSidePanel ? "flex-end" : "center",
        justifyContent: "center",
      }}
    >
      <View
        testID="playlists-sheet-backdrop"
        onPress={() => sendAction(panel, panel.sheetDismiss)}
        style={{
          position: "absolute",
          top: 0,
          left: 0,
          right: 0,
          bottom: 0,
          backgroundColor: PATINA_THEME.scrim,
        }}
      />
      <View
        testID={panel.sheetTestId}
        onPress={() => {}}
        style={cardStyle}
      >
        <Text
          role="header"
          style={{ fontSize: 20, color: PATINA_THEME.brightText }}
        >
          {panel.sheetTitle}
        </Text>
        {panel.sheetSubtitle ? (
          <Text style={{ fontSize: 15, color: PATINA_THEME.secondaryText }}>
            {panel.sheetSubtitle}
          </Text>
        ) : null}
        {panel.sheetDetail ? (
          <Text style={{ fontSize: 14, color: PATINA_THEME.secondaryText }}>
            {panel.sheetDetail}
          </Text>
        ) : null}
        {isActions && panel.sheetNotice ? (
          <Text
            testID="playlist-sheet-notice"
            style={{ fontSize: 14, color: PATINA_THEME.error }}
          >
            {panel.sheetNotice}
          </Text>
        ) : null}

        {isDetails && panel.sheetFields.length > 0 ? (
          <View testID="playlist-details-fields" style={{ gap: 6, width: "100%" }}>
            {panel.sheetFields.map((field) => detailField(panel, field))}
          </View>
        ) : null}

        {isDetails && panel.sheetWarning ? (
          <Text style={{ fontSize: 13, color: PATINA_THEME.secondaryText }}>
            {panel.sheetWarning}
          </Text>
        ) : null}

        {isActions ? (
          <Scroll
            testID="playlist-actions-list"
            style={panel.sheetSidePanel ? { flex: 1, width: "100%" } : { height: 360, width: "100%" }}
          >
            <View style={{ gap: 6, width: "100%" }}>
              {panel.sheetActions.map((item) => buttonRow(panel, item, true))}
            </View>
          </Scroll>
        ) : (
          <View style={{ gap: 8, width: "100%" }}>
            {panel.sheetActions.map((item) => buttonRow(panel, item, true))}
          </View>
        )}

        {isDetails && panel.sheetNotice ? (
          <Text
            testID="playlist-details-status"
            style={{
              fontSize: 14,
              color: panel.sheetNoticeError
                ? PATINA_THEME.error
                : PATINA_THEME.secondaryText,
            }}
          >
            {panel.sheetNotice}
          </Text>
        ) : null}
      </View>
    </View>
  );
}

// Rust supplies one frame from the window that places each playlists region.
export function playlistsHeaderChrome(panel: PlaylistsFrame) {
  return (
    <View testID="tsx-playlists" style={{ width: "100%" }}>
      {PlaylistsHeader(panel)}
    </View>
  );
}

export function playlistsModalChrome(panel: PlaylistsFrame) {
  return (
    <View
      testID="tsx-playlists-modal"
      style={{
        position: "absolute",
        top: 0,
        right: 0,
        bottom: 0,
        left: 0,
        pointerEvents: "box-none",
      }}
    >
      {PlaylistsModal(panel)}
    </View>
  );
}
