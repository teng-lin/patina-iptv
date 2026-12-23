import type { JSX, ViewRef } from "nsh";
export type DestinationFrame = Readonly<{
  title: string;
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
  source?: "lineup";
  items: readonly Readonly<{
    id: string;
    title: string;
    subtitle: string;
    url: string;
  }>[];
  render: (frame: DestinationFrame) => JSX.Element;
}>;
