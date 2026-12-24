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
