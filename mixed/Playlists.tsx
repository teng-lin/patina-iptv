import { nativeModule, Text, View } from "nsh";

import type { DefaultPlaylistsAction } from "./DefaultPlaylists";
import { presentation } from "./Presentation";
import type {
  PlaylistsActionItem,
  PlaylistsDetailField,
  PlaylistsFrame,
} from "./native";
import { revealAfterLayout } from "./SettingsPageView";
import { PATINA_THEME, SETTINGS_LAYOUT } from "./settingsTheme";

const { PlaylistsPilot } = nativeModule<typeof import("./native")>("patina/desktop");

function bindAction(panel: PlaylistsFrame, action: number, disabled = false) {
  const { surface, mount, version, covered } = panel;
  return () => {
    if (!action || covered || disabled) return;
    PlaylistsPilot.send({ surface, mount, version, action });
  };
}

function actionProps(panel: PlaylistsFrame, item: PlaylistsActionItem): DefaultPlaylistsAction {
  const reveal = revealAfterLayout(item.focused ? "nearest" : undefined);
  return {
    testID: item.id,
    title: item.title,
    active: item.active,
    focused: item.focused,
    destructive: item.destructive,
    disabled: item.disabled,
    ref: reveal.ref,
    onLayout: reveal.onLayout,
    onPress: bindAction(panel, item.action, item.disabled),
  };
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
      onPress={bindAction(panel, field.action)}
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

  return presentation().DefaultPlaylistsHeader({
    title: panel.title,
    closeLabel: panel.closeLabel,
    headerDisabled,
    onClose: bindAction(panel, panel.close, headerDisabled),
    statusSummary: panel.statusSummary,
    hint: panel.hint,
    actions: panel.actions.map((item) => actionProps(panel, item)),
  });
}

export function PlaylistsModal(panel: PlaylistsFrame) {
  if (!panel.open || !panel.sheetKind) return null;

  // Keep provider text and masked fields in host-owned views.
  const { sheetDetail } = panel;
  const fields = panel.sheetKind === "details" && panel.sheetFields.length > 0
    ? panel.sheetFields.map((field) => detailField(panel, field))
    : undefined;
  return presentation().DefaultPlaylistsModal({
    sheetKind: panel.sheetKind,
    sheetSidePanel: panel.sheetSidePanel,
    sheetTestId: panel.sheetTestId,
    sheetTitle: panel.sheetTitle,
    sheetSubtitle: panel.sheetSubtitle,
    sheetNotice: panel.sheetNotice,
    sheetNoticeError: panel.sheetNoticeError,
    sheetWarning: panel.sheetWarning,
    sheetActions: panel.sheetActions.map((item) => actionProps(panel, item)),
    onDismiss: bindAction(panel, panel.sheetDismiss),
    renderDetail: sheetDetail ? () => (
      <Text style={{ fontSize: 14, color: PATINA_THEME.secondaryText }}>
        {sheetDetail}
      </Text>
    ) : undefined,
    renderFields: fields ? () => (
      <View testID="playlist-details-fields" style={{ gap: 6, width: "100%" }}>
        {fields}
      </View>
    ) : undefined,
  });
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
