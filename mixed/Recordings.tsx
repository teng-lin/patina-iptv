import { libraryView } from "./FullViews";
import { action, palette, screen, slotSender } from "./ScreenSlot";
import { recordingSlot } from "./SurfaceSlot";
import { Image, nativeModule, Text, View } from "nsh";

import type { RecordingsActionItem, RecordingsFrame } from "./native";
import { PATINA_THEME } from "./settingsTheme";

const { RecordingsPilot } =
  nativeModule<typeof import("./native")>("patina/desktop");

export function Recordings(panel: RecordingsFrame) {
  if (!panel.open) return null;

  const send = (action: number) =>
    RecordingsPilot.send({
      surface: panel.surface,
      mount: panel.mount,
      version: panel.version,
      action,
    });

  const button = (
    id: string,
    title: string,
    action: number,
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
        : "#E8EDF0";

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
        onPress={() => send(action)}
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

  const actionButton = (item: RecordingsActionItem) =>
    button(item.id, item.title, item.action, {
      disabled: item.disabled,
      destructive: item.destructive,
      selected: item.selected,
    });

  if (panel.confirm) {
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
        <Text style={{ fontSize: 18, color: "#E8EDF0" }}>{confirm.title}</Text>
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
            confirm.cancelAction,
            {
              selected: !confirm.confirmSelected,
            },
          )}
          {button(
            "recording-delete-confirm",
            confirm.confirmLabel,
            confirm.confirmAction,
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
          padding: 16,
          backgroundColor: "#141D26",
          borderBottomWidth: 1,
          borderColor: "#243240",
        }}
      >
        <View style={{ flexDirection: "row", alignItems: "center", gap: 12 }}>
          {button("recordings-close", panel.closeLabel, panel.close)}
          <Text
            testID="recordings-status-summary"
            style={{ fontSize: 17, color: "#E8EDF0" }}
          >
            {panel.statusSummary}
          </Text>
        </View>

        {recordingSlot(panel)}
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
            <Text style={{ fontSize: 16, color: "#E8EDF0" }}>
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
          onPress={() => send(nowPlaying.action)}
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

// Rust places this chrome with the frame of the current window and mount.
export function recordingsChrome(panel: RecordingsFrame) {
  if (panel.fullScreen && panel.open && !panel.confirm)
    return libraryView(panel, (action) =>
      RecordingsPilot.send({
        surface: panel.surface,
        mount: panel.mount,
        version: panel.version,
        action,
      }),
    );
  const list =
    panel.open && !panel.confirm && panel.items?.length
      ? screen("recordings", (draw) => {
          const send = slotSender("recordings", (code) =>
            RecordingsPilot.send({
              surface: panel.surface,
              mount: panel.mount,
              version: panel.version,
              action: code,
            }),
          );
          return draw(
            Object.freeze({
              kind: "recordings",
              theme: palette,
              offset: panel.itemsOffset,
              total: panel.total,
              active: panel.active,
              previousPage: action(send, panel.prevPage),
              nextPage: action(send, panel.nextPage),
              items: Object.freeze(
                panel.items.map(
                  ({
                    title,
                    channelName,
                    statusKind,
                    statusLabel,
                    dateLabel,
                    timeSpan,
                    durationSecs,
                    capturedMib,
                    reason,
                    focused,
                    busy,
                    playing,
                    action: code,
                    optionsAction,
                  }) =>
                    Object.freeze({
                      title,
                      channelName,
                      statusKind,
                      statusLabel,
                      dateLabel,
                      timeSpan,
                      durationSecs,
                      capturedMib,
                      reason,
                      focused,
                      busy,
                      playing,
                      select: action(send, code),
                      options: action(send, optionsAction),
                    }),
                ),
              ),
            }),
          );
        })
      : null;
  return (
    <View testID="tsx-recordings" style={list ? { flex: 1, minHeight: 0 } : {}}>
      {Recordings(panel)}
      {list}
    </View>
  );
}
