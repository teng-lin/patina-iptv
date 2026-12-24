import { mount, signal, Text, View } from "nsh";
import { DefaultRecordings } from "patina-sdk";

function Preview() {
  const result = signal("Idle");
  const deleting = signal(false);
  return (
    <View>
      <Text>{() => result()}</Text>
      {() => deleting() ? DefaultRecordings({
        confirm: {
          title: "Remove?", recordingTitle: "Field", playingWarning: "In use",
          cancelLabel: "Keep", confirmLabel: "Remove", confirmSelected: false,
          onCancel: () => deleting.set(false),
          onConfirm: () => result.set("Removed"),
        },
      }) : DefaultRecordings({
        closeLabel: "Exit", onClose: () => result.set("Closed"),
        statusSummary: "Two saved", error: "Offline",
        renderSlot: () => <Text>Slot content</Text>,
        focusedTitle: "Field", focusedStatus: "Saved",
        actions: [
          { id: "play", title: "Play", disabled: true, destructive: false,
            selected: false, onPress: () => result.set("Unexpected") },
          { id: "delete", title: "Delete", disabled: false, destructive: true,
            selected: true, onPress: () => deleting.set(true) },
        ],
        nowPlaying: { title: "Field", returnLabel: "Return", onReturn: () => result.set("Returned") },
        retiredNotice: { title: "Retired", description: "Past schedules", lines: "Hill" },
        sectionStyle: {
          actionHeight: 40, horizontalInset: 8, playingGap: 4, playingIconSize: 16,
          retiredVerticalInset: 8, retiredGap: 4, fontFamily: "sans-serif",
          bodySize: 16, labelSize: 15, captionSize: 14, panelColor: "#112233",
          windowColor: "#111111", textColor: "#ffffff", secondaryColor: "#cccccc",
          playIconMarkup: '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"/>',
        },
      })}
    </View>
  );
}
mount(Preview);
