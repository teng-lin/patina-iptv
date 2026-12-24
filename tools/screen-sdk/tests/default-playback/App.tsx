import { mount, signal, Text, View } from "nsh";
import { DefaultPlayBar, DefaultPlayBarHeader, type DefaultPlayBarButton } from "patina-sdk";

function Preview() {
  const events = signal("");
  const press = (id: string) => () => events.set(events() + "/" + id);
  const button = (id: string, title: string, textLabel?: string): DefaultPlayBarButton => ({
    id, title, textLabel, width: 56, opacity: 1, borderColor: "#fff", background: "#111",
    iconMarkup: '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><circle cx="8" cy="8" r="6"/></svg>',
    selected: false, disabled: false, busy: false, hasPopup: false, onPress: press(id),
  });
  return <View>
    <DefaultPlayBarHeader channel="Field" separator title="Match" next="Next highlights"
      status="LIVE" pausedVerification="Check" resolution="HD" fps="50 fps"
      statusBackground="#900" badgeBackground="#333" secondaryColor="#ddd"
      titleSize={16} detailSize={14} badgeSize={12} />
    <DefaultPlayBar buttonSize={48} buttonGap={4} groupGap={8} textSize={13}
      leadingWidth={124} trailingWidth={124} groups={[
        [{ volume: <View testID="volume" onPress={press("volume")} style={{ width: 44, height: 44 }} /> }],
        [{ ...button("browse", "Browse"), disabled: true }],
        [{ ...button("pause", "Pause playback"), selected: true, pressed: true }],
        [button("play-bar-record", "Stop recording", "12:30")],
        [button("games", "Live games", "Games")],
      ]} />
    <Text>{() => "Events" + events()}</Text>
  </View>;
}
mount(Preview);
