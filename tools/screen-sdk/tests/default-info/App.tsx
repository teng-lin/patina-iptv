import { mount, View } from "nsh";
import { DefaultInfo, type DefaultInfoProps } from "patina-sdk";

const sizes = { detailSize: 14, titleSize: 18, badgeSize: 12 };
const header = {
  channel: "Field 2", channelLines: 1, title: "Doubles", titleLines: 2,
  game: "East vs West", kickoff: "Starts soon", badges: ["HD", ""], showBadges: true,
};
const footer = { next: "Next singles", rates: "24 fps" };
const render = (props: DefaultInfoProps) => DefaultInfo(props);

mount(() => (
  <View style={{ flex: 1 }}>
    {render({ ...sizes, header, footer: { next: "Suppressed" } })}
    {render({ ...sizes, header: null, footer })}
    {render({ ...sizes, header: {
      ...header, channel: "Field 3", title: "Relay", game: null, kickoff: null,
      badges: ["UHD"], showBadges: false,
    } })}
    {render(sizes)}
  </View>
));
