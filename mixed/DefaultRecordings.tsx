import { Image, Text, View } from "nsh";
import {
  BACK_BUTTON_STYLE, BACK_ICON, BACK_ICON_FOCUSED, BACK_ICON_STYLE, PATINA_THEME,
} from "./DefaultTheme";

export interface DefaultRecordingsAction {
  id: string;
  title: string;
  disabled: boolean;
  destructive: boolean;
  selected: boolean;
  onPress: () => void;
}

export interface DefaultRecordingsSectionStyle {
  actionHeight: number;
  horizontalInset: number;
  playingGap: number;
  playingIconSize: number;
  retiredVerticalInset: number;
  retiredGap: number;
  fontFamily: string;
  bodySize: number;
  labelSize: number;
  captionSize: number;
  panelColor: string;
  windowColor: string;
  textColor: string;
  secondaryColor: string;
  playIconMarkup: string;
}

export type DefaultRecordingsProps =
  | {
      confirm: {
        title: string;
        recordingTitle: string;
        playingWarning: string;
        cancelLabel: string;
        confirmLabel: string;
        confirmSelected: boolean;
        onCancel: () => void;
        onConfirm: () => void;
      };
    }
  | {
      closeLabel: string;
      closeFocused?: boolean;
      onClose: () => void;
      statusSummary: string;
      renderSlot?: () => ReturnType<typeof View> | null;
      error: string;
      focusedTitle: string;
      focusedStatus: string;
      actions: readonly DefaultRecordingsAction[];
      nowPlaying?: {
        title: string;
        returnLabel: string;
        onReturn: () => void;
      } | null;
      retiredNotice?: {
        title: string;
        description: string;
        lines: string;
      } | null;
      sectionStyle: DefaultRecordingsSectionStyle;
    };

export function DefaultRecordings(panel: DefaultRecordingsProps) {
  const button = (
    id: string,
    title: string,
    onPress: () => void,
    opts?: { disabled?: boolean; destructive?: boolean; selected?: boolean },
  ) => {
    const selected = Boolean(opts?.selected);
    const backgroundColor = selected
      ? opts?.destructive
        ? PATINA_THEME.error
        : PATINA_THEME.focusedCell
      : opts?.destructive
        ? "#5A2424"
        : "#1B2631";
    const color = opts?.disabled
      ? "#8094A8"
      : selected
        ? opts?.destructive
          ? PATINA_THEME.errorFocused
          : PATINA_THEME.focusedText
        : /* token:listText */ "#E8EDF0";

    return (
      <View
        testID={id}
        accessible
        role="button"
        accessibilityLabel={title}
        accessibilityState={
          opts?.selected === undefined ? undefined : { selected }
        }
        disabled={opts?.disabled}
        onPress={onPress}
        style={{
          backgroundColor,
          padding: 8,
          borderRadius: 6,
        }}
      >
        <Text
          style={{
            fontSize: 15,
            color,
          }}
        >
          {title}
        </Text>
      </View>
    );
  };

  const actionButton = (item: DefaultRecordingsAction) =>
    button(item.id, item.title, item.onPress, {
      disabled: item.disabled,
      destructive: item.destructive,
      selected: item.selected,
    });

  if ("confirm" in panel) {
    const confirm = panel.confirm;
    return (
      <View
        testID="recording-delete-confirmation"
        style={{
          width: 460,
          maxWidth: "100%",
          backgroundColor: "#141D26",
          borderRadius: 12,
          borderWidth: 1,
          borderColor: "#243240",
          padding: 20,
          gap: 12,
        }}
      >
        <Text style={{ fontSize: 18, color: /* token:listText */ "#E8EDF0" }}>{confirm.title}</Text>
        {confirm.recordingTitle ? (
          <Text style={{ fontSize: 15, color: "#CBD5E1" }}>
            {confirm.recordingTitle}
          </Text>
        ) : null}
        {confirm.playingWarning ? (
          <Text style={{ fontSize: 14, color: "#94A3B8" }}>
            {confirm.playingWarning}
          </Text>
        ) : null}
        <View
          style={{ flexDirection: "row", justifyContent: "flex-end", gap: 12 }}
        >
          {button(
            "recording-delete-cancel",
            confirm.cancelLabel,
            confirm.onCancel,
            {
              selected: !confirm.confirmSelected,
            },
          )}
          {button(
            "recording-delete-confirm",
            confirm.confirmLabel,
            confirm.onConfirm,
            {
              destructive: true,
              selected: confirm.confirmSelected,
            },
          )}
        </View>
      </View>
    );
  }

  const nowPlaying = panel.nowPlaying;
  const retiredNotice = panel.retiredNotice;
  const section = panel.sectionStyle;

  return (
    <>
      <View
        testID="recordings-pilot-header"
        style={{
          gap: 10,
          paddingHorizontal: 20,
          paddingVertical: 16,
          backgroundColor: "#141D26",
          borderBottomWidth: 1,
          borderColor: "#243240",
        }}
      >
        <View style={{ flexDirection: "row", alignItems: "center", gap: 12 }}>
          <View
            testID="recordings-close"
            accessible
            role="button"
            accessibilityLabel={panel.closeLabel}
            accessibilityState={{ selected: Boolean(panel.closeFocused) }}
            onPress={panel.onClose}
            style={
              panel.closeFocused
                ? { ...BACK_BUTTON_STYLE, backgroundColor: PATINA_THEME.focusedCell }
                : BACK_BUTTON_STYLE
            }
          >
            <Image
              src={panel.closeFocused ? BACK_ICON_FOCUSED : BACK_ICON}
              style={BACK_ICON_STYLE}
            />
          </View>
          <Text
            testID="recordings-status-summary"
            style={{ fontSize: 17, color: /* token:listText */ "#E8EDF0" }}
          >
            {panel.statusSummary}
          </Text>
        </View>

        {panel.renderSlot?.()}
        {panel.error ? (
          <Text
            testID="recordings-error"
            style={{ fontSize: 15, color: "#F28B82" }}
          >
            {panel.error}
          </Text>
        ) : null}

        {panel.focusedTitle ? (
          <View testID="recordings-pilot-focused" style={{ gap: 8 }}>
            <Text style={{ fontSize: 16, color: /* token:listText */ "#E8EDF0" }}>
              {panel.focusedTitle} · {panel.focusedStatus}
            </Text>
            <View style={{ flexDirection: "row", gap: 8 }}>
              {panel.actions.map(actionButton)}
            </View>
          </View>
        ) : null}
      </View>
      {nowPlaying ? (
        <View
          testID="recording-return-to-player"
          accessible
          role="button"
          accessibilityLabel={nowPlaying.returnLabel}
          onPress={nowPlaying.onReturn}
          style={{
            backgroundColor: section.panelColor,
            minHeight: section.actionHeight,
            paddingHorizontal: section.horizontalInset,
            flexDirection: "row",
            alignItems: "center",
            justifyContent: "center",
            gap: section.playingGap,
          }}
        >
          <Text
            style={{
              fontFamily: section.fontFamily,
              fontSize: section.bodySize,
              color: section.textColor,
            }}
          >
            {nowPlaying.returnLabel}
          </Text>
          <Image
            testID="recording-return-icon"
            accessible={false}
            src={`data:image/svg+xml,${encodeURIComponent(section.playIconMarkup)}`}
            style={{
              width: section.playingIconSize,
              height: section.playingIconSize,
              flexShrink: 0,
            }}
          />
          <Text
            style={{
              fontFamily: section.fontFamily,
              fontSize: section.bodySize,
              color: section.secondaryColor,
              flexShrink: 1,
              numberOfLines: 1,
            }}
          >
            {nowPlaying.title}
          </Text>
        </View>
      ) : null}

      {retiredNotice ? (
        <View
          testID="retired-schedules"
          style={{
            backgroundColor: section.windowColor,
            paddingHorizontal: section.horizontalInset,
            paddingVertical: section.retiredVerticalInset,
            gap: section.retiredGap,
          }}
        >
          <Text
            testID="retired-schedules-title"
            style={{
              fontFamily: section.fontFamily,
              fontSize: section.labelSize,
              color: section.textColor,
              numberOfLines: 1,
            }}
          >
            {retiredNotice.title}
          </Text>
          <Text
            testID="retired-schedules-description"
            style={{
              fontFamily: section.fontFamily,
              fontSize: section.captionSize,
              color: section.secondaryColor,
            }}
          >
            {retiredNotice.description}
          </Text>
          <Text
            style={{
              fontFamily: section.fontFamily,
              fontSize: section.captionSize,
              color: section.secondaryColor,
            }}
          >
            {retiredNotice.lines}
          </Text>
        </View>
      ) : null}
    </>
  );
}
