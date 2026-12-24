import { untracked, View } from "nsh";
import type { Destination, DestinationFrame } from "./DestinationSDK";
import { createExperiences, type Experience } from "./experience";
import type { Palette } from "./ScreenSDK";
import type { ChannelPage } from "./ServiceSDK";
import { createTheme, type Theme, type ThemeOptions } from "./theme";

/** What a host page can offer the parts of an experience. */
export type PageServices = Readonly<{
  /** Undefined unless the host shares the catalog and this page is on top.
   * The page stays mounted meanwhile, so draw without it too. */
  channels: () => ChannelPage | undefined;
  /** Shows another installed page above this one. Native Back returns. */
  open: (id: string) => boolean;
  /** Spread on a control so that Back gives it the keyboard focus again. */
  focusable: NonNullable<DestinationFrame["focusable"]>;
}>;

export type ChannelPagesOptions = Readonly<{
  /** Colors of the package's own guide. The host's colors by default. */
  palette?: Palette;
  /** Applied over those colors. */
  theme?: ThemeOptions;
  /** Ask for explicit station selection on these pages. */
  tune?: boolean;
  /** Draw the components of this slot above every page. */
  header?: string;
}>;

/**
 * Turn an experience into API 5 channelDestinations, so that its pages open
 * from Patina's rail and use native Back. The host owns history, permission and
 * retirement. build runs once here to read the pages and once per visit, so
 * keep it free of effects. Throws on an experience that cannot be offered.
 *
 *   export const channelDestinations = channelPages(theme => news(theme), { palette });
 */
export function channelPages(
  build: (theme: () => Theme) => Experience<PageServices>,
  options: ChannelPagesOptions = {},
): Readonly<Record<string, Destination>> {
  // Copy before use. A later edit must not change installed pages.
  const { palette, header, tune = false } = options;
  const config = options.theme && Object.freeze({
    ...options.theme, tokens: Object.freeze({ ...options.theme.tokens }),
  });
  const themed = (read: () => Palette) => createTheme(read, config && (() => config));
  // The host draws Back and the title with these, so make them readable too.
  const base = palette && untracked(createTheme(() => palette));
  const colors: Palette | undefined = base && Object.freeze({
    background: base.background, text: base.text, muted: base.muted, accent: base.accent,
  });

  function compose(read: () => Partial<DestinationFrame>, theme: () => Theme) {
    // The host withdraws the data and refuses old commands. Keep the offer
    // itself steady, or every page opened above this one would rebuild it.
    const services: Partial<PageServices> = {
      channels: () => read().channels,
      open: id => read().open?.(id) ?? false,
      focusable: untracked(read).focusable,
    };
    const shell = createExperiences<PageServices>({
      capabilities: ["channels", "open", "focusable"], grants: () => services,
    });
    const manifest = build(theme);
    const result = shell.register(manifest);
    if (!result.ok) throw new Error(result.issues.map(i => i.path + ": " + i.message).join("\n"));
    return { shell, manifest };
  }

  function page(id: string, read: () => DestinationFrame) {
    const theme = themed(() => read().theme);
    const { shell } = compose(read, theme);
    const view = shell.destination(id)?.render();
    // Let the host show its fallback and restore the previous package.
    if (!view) throw new Error("Page did not draw");
    return (
      <View testID={"page-" + id} style={{ flex: 1, minHeight: 0, backgroundColor: theme().background }}>
        <Each of={header ? shell.components(header) : []} key={part => part}>
          {part => <>{part().render()}</>}
        </Each>
        {view}
      </View>
    );
  }

  const blank: Palette = { background: "", text: "", muted: "", accent: "" };
  // This grants nothing. It validates the experience and lists its pages.
  const { manifest } = compose(() => ({}), themed(() => colors ?? blank));
  return Object.freeze(Object.fromEntries((manifest.destinations ?? []).map(({ id, title }) => [id, Object.freeze({
    id, title, source: "channels", tune, items: Object.freeze([]), theme: colors,
    render: (frame: DestinationFrame) => page(id, () => frame),
    mounted: (read: () => DestinationFrame) => page(id, read),
  } satisfies Destination)])));
}
