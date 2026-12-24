import { libraryView } from "./FullViews";
import { action, palette, screen, slotSender } from "./ScreenSlot";
import { recordingSlot } from "./SurfaceSlot";
import { nativeModule, View } from "nsh";

import type { RecordingsFrame } from "./native";
import { presentation } from "./Presentation";

const { RecordingsPilot } =
  nativeModule<typeof import("./native")>("patina/desktop");

export function Recordings(panel: RecordingsFrame) {
  if (!panel.open) return null;

  const bind = (action: number) => () =>
    RecordingsPilot.send({
      surface: panel.surface,
      mount: panel.mount,
      version: panel.version,
      action,
    });

  const confirm = panel.confirm;
  if (confirm) {
    return presentation().DefaultRecordings({
      confirm: {
        title: confirm.title,
        recordingTitle: confirm.recordingTitle,
        playingWarning: confirm.playingWarning,
        cancelLabel: confirm.cancelLabel,
        confirmLabel: confirm.confirmLabel,
        confirmSelected: confirm.confirmSelected,
        onCancel: bind(confirm.cancelAction),
        onConfirm: bind(confirm.confirmAction),
      },
    });
  }

  const nowPlaying = panel.nowPlaying;
  return presentation().DefaultRecordings({
    closeLabel: panel.closeLabel,
    closeFocused: panel.closeFocused,
    onClose: bind(panel.close),
    statusSummary: panel.statusSummary,
    renderSlot: () => recordingSlot(panel),
    error: panel.error,
    focusedTitle: panel.focusedTitle,
    focusedStatus: panel.focusedStatus,
    actions: panel.focusedTitle
      ? panel.actions.map(
          ({ id, title, disabled, destructive, selected, action }) => ({
            id,
            title,
            disabled,
            destructive,
            selected,
            onPress: bind(action),
          }),
        )
      : [],
    nowPlaying: nowPlaying && {
      title: nowPlaying.title,
      returnLabel: nowPlaying.returnLabel,
      onReturn: bind(nowPlaying.action),
    },
    retiredNotice: panel.retiredNotice,
    sectionStyle: panel.sectionStyle,
  });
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
