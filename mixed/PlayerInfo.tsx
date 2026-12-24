import type { PlayerInfoFrame } from "./native";
import { presentation } from "./Presentation";

export function playerInfoChrome(frame: PlayerInfoFrame) {
  const { header, footer } = frame;
  return presentation().DefaultInfo({
    detailSize: frame.detailSize,
    titleSize: frame.titleSize,
    badgeSize: frame.badgeSize,
    header: header && {
      channel: header.channel,
      channelLines: header.channelLines,
      title: header.title,
      titleLines: header.titleLines,
      game: header.game,
      kickoff: header.kickoff,
      badges: header.badges.slice(),
      showBadges: header.showBadges,
    },
    footer: footer && { next: footer.next, rates: footer.rates },
  });
}
