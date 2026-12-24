import { computed, reduceMotion } from "nsh";
import type { Palette } from "./ScreenSDK";

export type Theme = Palette & Readonly<{
  onAccent: string;
  surface: string;
  border: string;
  hover: string;
  pressed: string;
  danger: string;
  // Optional on legacy themes. createTheme resolves all five foreground marks.
  focusRing?: string;
  playing?: string;
  selected?: string;
  live?: string;
  nowIndicator?: string;
  radius: number;
  gap: number;
  inset: number;
  bodySize: number;
  titleSize: number;
  target: number;
  motionMs: number;
}>;

export type ThemeOptions = Readonly<{
  mode?: "inherit" | "extend" | "replace";
  tokens?: Partial<Theme>;
}>;

const defaults = {
  radius: 8, gap: 8, inset: 16, bodySize: 16, titleSize: 24, target: 48, motionMs: 0,
};
const colors = [
  "background", "text", "muted", "accent", "onAccent", "surface", "border",
  "hover", "pressed", "danger",
] as const;

function opaque(value: unknown): value is string {
  return typeof value === "string" && /^#(?:[\da-f]{3}|[\da-f]{6})$/i.test(value);
}

function channel(hex: string, index: number): number {
  const pair = hex.length === 4 ? hex[index + 1].repeat(2) : hex.slice(1 + 2 * index, 3 + 2 * index);
  return parseInt(pair, 16);
}

// WCAG relative luminance uses linear sRGB, not the encoded channel values.
function luminance(hex: string): number {
  function linear(index: number) {
    const c = channel(hex, index) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  }
  return 0.2126 * linear(0) + 0.7152 * linear(1) + 0.0722 * linear(2);
}

function contrast(a: string, b: string): number {
  const x = luminance(a) + 0.05;
  const y = luminance(b) + 0.05;
  return Math.max(x, y) / Math.min(x, y);
}

function mix(from: string, to: string, amount: number): string {
  return "#" + [0, 1, 2].map(i => {
    const value = channel(from, i) * (1 - amount) + channel(to, i) * amount;
    return Math.round(value).toString(16).padStart(2, "0");
  }).join("");
}

function ink(background: string): string {
  return contrast(background, "#000") >= contrast(background, "#fff") ? "#000000" : "#ffffff";
}

// Preserve readable host colors verbatim. Move a failing color towards the
// higher-contrast endpoint, checking the actual rounded result each time.
function readable(color: string, background: string, minimum = 4.5): string {
  if (contrast(color, background) >= minimum) return color;
  const end = ink(background);
  for (let step = 1; step < 16; step++) {
    const candidate = mix(color, end, step / 16);
    if (contrast(candidate, background) >= minimum) return candidate;
  }
  return end;
}

function inRange(value: unknown, low: number, high: number): value is number {
  return typeof value === "number" && Number.isFinite(value) && value >= low && value <= high;
}

function validSizes(t: Partial<Theme>): boolean {
  return inRange(t.radius, 0, 128) && inRange(t.gap, 0, 128) && inRange(t.inset, 0, 256)
    && inRange(t.bodySize, 14, 64) && inRange(t.titleSize, t.bodySize, 128)
    && inRange(t.target, 48, 256) && inRange(t.motionMs, 0, 1000);
}

function legible(t: Theme, fill: string): boolean {
  return contrast(t.text, fill) >= 4.5 && contrast(t.muted, fill) >= 4.5
    && contrast(t.danger, fill) >= 4.5 && contrast(t.border, fill) >= 3
    && contrast(t.accent, fill) >= 3;
}

function complete(t: Partial<Theme>): t is Theme {
  if (!colors.every(key => opaque(t[key])) || !validSizes(t)) return false;
  const theme = t as Theme;
  return contrast(theme.onAccent, theme.accent) >= 4.5
    && [theme.background, theme.surface, theme.hover, theme.pressed].every(fill => legible(theme, fill));
}

// Resolve after the fills so an override never changes an existing surface.
// The fallback colors already pass legible() against every fill.
function withMarks(theme: Theme, tokens: Partial<Theme>, strict: boolean): Required<Theme> | undefined {
  const marks = {
    focusRing: theme.accent, playing: theme.accent, selected: theme.text,
    live: theme.danger, nowIndicator: theme.accent,
  };
  const fills = [theme.background, theme.surface, theme.hover, theme.pressed];
  for (const key of Object.keys(marks) as (keyof typeof marks)[]) {
    const value = tokens[key];
    if (value === undefined) continue;
    if (opaque(value) && fills.every(fill => contrast(value, fill) >= 3)) marks[key] = value;
    else if (strict) return undefined;
  }
  return { ...theme, ...marks };
}

function derive(palette: Palette, overrides: Partial<Theme>): Theme {
  function color(key: typeof colors[number], fallback: string) {
    const value = overrides[key];
    return opaque(value) ? value : fallback;
  }
  function base(key: keyof Palette, fallback: string) {
    return color(key, opaque(palette[key]) ? palette[key] : fallback);
  }
  const background = base("background", "#101010");
  const text = readable(base("text", ink(background)), background);
  const accent = readable(base("accent", text), background, 3);
  const theme = {
    background, text, accent,
    muted: readable(base("muted", mix(background, text, 0.7)), background),
    onAccent: readable(color("onAccent", ink(accent)), accent),
    danger: readable(color("danger", readable("#e34242", background, 6)), background),
    border: readable(color("border", mix(background, text, 0.5)), background, 3),
    surface: background, hover: background, pressed: background,
    ...defaults,
  };
  // Limit fill changes before sacrificing contrast on text or focus outlines.
  let range = 0.16;
  while (range > 0.005 && !legible(theme, mix(background, text, range))) range /= 2;
  for (const [key, amount] of [["surface", 0.3], ["hover", 0.65], ["pressed", 1]] as const) {
    const value = overrides[key];
    if (opaque(value) && legible(theme, value)) theme[key] = value;
    else {
      const fill = mix(background, text, amount * range);
      if (legible(theme, fill)) theme[key] = fill;
    }
  }
  const sizes = { ...defaults };
  for (const key of Object.keys(defaults) as (keyof typeof defaults)[]) {
    const value = overrides[key];
    if (value !== undefined) sizes[key] = value;
  }
  if (overrides.titleSize === undefined && typeof sizes.bodySize === "number" && sizes.bodySize > sizes.titleSize) {
    sizes.titleSize = sizes.bodySize;
  }
  return validSizes(sizes) ? { ...theme, ...sizes } : theme;
}

// Copy only public fields. Never freeze or retain a caller's options object.
function copyTokens(source: Partial<Theme>): Partial<Theme> {
  const { background, text, muted, accent, onAccent, surface, border, hover, pressed, danger,
    focusRing, playing, selected, live, nowIndicator,
    radius, gap, inset, bodySize, titleSize, target, motionMs } = source;
  return { background, text, muted, accent, onAccent, surface, border, hover, pressed, danger,
    focusRing, playing, selected, live, nowIndicator,
    radius, gap, inset, bodySize, titleSize, target, motionMs };
}

/**
 * Create once per mount. Read the result in reactive bindings. Opaque #RGB
 * and #RRGGBB only. Inherit ignores tokens. Extend derives dependent colors
 * again. Replacement is atomic and falls back to inheritance on any error.
 * Sizes are logical points. Motion is opt-in and respects system settings.
 */
export function createTheme(read: () => Palette, options?: () => ThemeOptions): () => Required<Theme> {
  const palette = computed<Palette>(previous => {
    const { background, text, muted, accent } = read();
    return previous && previous.background === background && previous.text === text
      && previous.muted === muted && previous.accent === accent
      ? previous : { background, text, muted, accent };
  });
  return computed<Required<Theme>>(previous => {
    const config = options?.();
    const mode = config?.mode;
    const tokens = mode === "extend" || mode === "replace" ? copyTokens(config?.tokens ?? {}) : {};
    const replacement = mode === "replace" && complete(tokens)
      ? withMarks(tokens, tokens, true) : undefined;
    const overrides = mode === "extend" ? tokens : {};
    const theme = replacement ?? withMarks(derive(palette(), overrides), overrides, false)!;
    const result = theme.motionMs && reduceMotion() ? { ...theme, motionMs: 0 } : theme;
    if (previous && (Object.keys(result) as (keyof Theme)[]).every(k => previous[k] === result[k])) {
      return previous;
    }
    return Object.freeze(result);
  });
}
