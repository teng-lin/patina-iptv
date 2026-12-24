import { Scroll, Text, View, type JSX, type ViewRef } from "nsh";
import { PATINA_THEME, SETTINGS_LAYOUT } from "./DefaultTheme";

export interface DefaultPlaylistsAction {
  testID: string;
  title: string;
  active: boolean;
  focused: boolean;
  destructive: boolean;
  disabled: boolean;
  ref?: (node: ViewRef | null) => void;
  onLayout?: () => void;
  onPress: () => void;
}

export interface DefaultPlaylistsHeaderProps {
  title: string;
  closeLabel: string;
  headerDisabled: boolean;
  onClose: () => void;
  statusSummary: string;
  hint: string;
  actions: readonly DefaultPlaylistsAction[];
}

export interface DefaultPlaylistsModalProps {
  sheetKind: string;
  sheetSidePanel: boolean;
  sheetTestId: string;
  sheetTitle: string;
  sheetSubtitle: string;
  sheetNotice: string;
  sheetNoticeError: boolean;
  sheetWarning: string;
  sheetActions: readonly DefaultPlaylistsAction[];
  onDismiss: () => void;
  renderDetail?: () => JSX.Element;
  renderFields?: () => JSX.Element;
}

function buttonRow(item: DefaultPlaylistsAction, fullWidth: boolean) {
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
      ref={item.ref}
      onLayout={item.onLayout}
      testID={item.testID}
      accessible
      role="button"
      accessibilityLabel={item.title}
      accessibilityState={{
        selected: item.active || item.focused,
        disabled: item.disabled,
      }}
      disabled={item.disabled}
      onPress={item.onPress}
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

export function DefaultPlaylistsHeader(panel: DefaultPlaylistsHeaderProps) {
  const { headerDisabled } = panel;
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
          onPress={panel.onClose}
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
          {panel.actions.map((item) => buttonRow(item, false))}
        </View>
      ) : null}
    </View>
  );
}

export function DefaultPlaylistsModal(panel: DefaultPlaylistsModalProps) {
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
        onPress={panel.onDismiss}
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
        {panel.renderDetail?.()}
        {isActions && panel.sheetNotice ? (
          <Text
            testID="playlist-sheet-notice"
            style={{ fontSize: 14, color: PATINA_THEME.error }}
          >
            {panel.sheetNotice}
          </Text>
        ) : null}

        {isDetails ? panel.renderFields?.() : null}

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
              {panel.sheetActions.map((item) => buttonRow(item, true))}
            </View>
          </Scroll>
        ) : (
          <View style={{ gap: 8, width: "100%" }}>
            {panel.sheetActions.map((item) => buttonRow(item, true))}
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
