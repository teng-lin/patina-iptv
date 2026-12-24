// The two guides the gallery offers, reduced to what the News route sees of them.
import { Text } from "nsh";

const guide = (label: string, accent: string) => ({
  api: 5,
  extensionTheme: { accent, text: "#F0F0F0", muted: "#A0A0A0", background: "#101010" },
  views: { guide: () => Text({ children: label }) },
  mountedGuide: () => Text({ children: label }),
});
export const cinema: unknown = guide("Cinema guide", "#C08040");
export const uhf: unknown = guide("UHF guide", "#4080C0");
