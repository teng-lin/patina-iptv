import type { ChannelPage } from "./ServiceSDK";
import type { JSX, ViewRef } from "nsh";
export type DestinationFrame = Readonly<{
  title: string;
  /** Available to a granted channel destination only while its ticket is live. */
  channels?: ChannelPage;
  theme: Readonly<{
    accent: string;
    text: string;
    muted: string;
    background: string;
  }>;
  items: readonly Readonly<{
    title: string;
    subtitle: string;
    verb: string;
    favorite: boolean;
    activate?: () => void;
    toggle: () => void;
    options?: () => void;
  }>[];
  favoritesOnly: boolean;
  filter: () => void;
  /** Shows another installed destination above this page. False if refused. Back returns here. */
  open?: (id: string) => boolean;
  /** Spread on a control so that Back gives it the keyboard focus again. */
  focusable?: (key: string) => {
    ref: (node: ViewRef | null) => void;
    onFocus: () => void;
  };
}>;
export type Destination = Readonly<{
  id: string;
  title: string;
  /** API 5 channelDestinations use "channels" on the main desktop rail.
   * --share-catalog enables the service. Handle missing channels gracefully. */
  source?: "lineup" | "channels";
  /** Request explicit station selection on this page only. */
  tune?: boolean;
  items: readonly Readonly<{
    id: string;
    title: string;
    subtitle: string;
    url: string;
  }>[];
  /** Opt in to page colors other than the viewer's, such as those of the guide
   * in the same package. Opaque #RGB or #RRGGBB. Otherwise the host's are used. */
  theme?: DestinationFrame["theme"];
  render: (frame: DestinationFrame) => JSX.Element;
  /** Opt in to one view for the whole visit instead of a new one per frame.
   * Call read inside bindings and never keep a frame. Hosts without this call
   * render, so supply both. */
  mounted?: (read: () => DestinationFrame) => JSX.Element | null;
}>;
