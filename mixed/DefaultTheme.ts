// Shared colors, resting opacity, row radius and panel dimensions come from Rust via default_ui.py.

export const SETTINGS_LAYOUT = {
  panelWidth: 860,
  pagesWidth: 230,
  footerHeight: 72,
  panelPaddingX: 20,
  panelPaddingY: 16,
  panelGap: 10,
  columnsGap: 14,
  rowRadius: 6,
  swatchSize: 16,
  roundButtonSize: 32,
} as const;

// The top-left Back control, drawn alike on every page: only an arrow, with
// the destination or action as its accessibility label. Rust draws the same
// button (ui_kit::back_chevron, TOUCH and corner_back_left).
export const BACK_ICON = "data:image/svg+xml," + encodeURIComponent(
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="#FFFFFF" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 4.5L7.5 12l7.5 7.5"/></svg>',
);
export const BACK_ICON_STYLE = { width: 26, height: 26 } as const;
export const BACK_BUTTON_STYLE = {
  width: 48,
  height: 48,
  flexShrink: 0,
  alignItems: "center",
  justifyContent: "center",
  borderRadius: 24,
  backgroundColor: "rgba(255, 255, 255, 0.086)",
} as const;

/** A page with 48 by 24 padding still draws its corner arrow at 20, 16. */
export const backRowOffset = (scale = 1) =>
  ({ marginLeft: 20 - 48 * scale, marginTop: 16 - 24 * scale });

export const PATINA_THEME = {
  scrim: "rgba(0, 0, 0, 0.56)",
  restingBg: "rgba(255, 255, 255, 0.086)",
  focusedCell: "#C8DDEB",
  focusedText: "#171C20",
  focusedSecondary: "#3B4A54",
  focusedDisabled: "#5C6B75",
  brightText: "#F5F3EE",
  listText: "#E8EDF0",
  secondaryText: "#C4CFD6",
  disabledText: "#7C8790",
  error: "#F0B5AC",
  errorFocused: "#753A32",
  vpnConnected: "#ACD7AE",
  vpnConnectedFocused: "#224A27",
} as const;

/** The Back arrow with a remote's focus on it. */
export const BACK_ICON_FOCUSED = BACK_ICON.replace(
  encodeURIComponent("#FFFFFF"), encodeURIComponent(PATINA_THEME.focusedText),
);

export function valueColor(value: string, focused: boolean, disabled: boolean, accentLight: string): string {
  if (value.startsWith("✓")) {
    return focused ? PATINA_THEME.vpnConnectedFocused : PATINA_THEME.vpnConnected;
  }
  if (value.startsWith("✕")) {
    return focused ? PATINA_THEME.errorFocused : PATINA_THEME.error;
  }
  if (focused) {
    return disabled ? PATINA_THEME.focusedDisabled : PATINA_THEME.focusedText;
  }
  return disabled ? PATINA_THEME.disabledText : accentLight;
}
