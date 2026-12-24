import { computed, untracked } from "nsh";
import type { CatalogFrame, MediaCatalogFrame, GuideHeaderFrame } from "./native";
import type { Services } from "./ServiceSDK";
import { createServices, type ServiceGrant } from "./CatalogServices";

export type CatalogSources = Readonly<{
  channels: () => CatalogFrame;
  media: () => MediaCatalogFrame;
}>;

// Native visibility and registration retire independently. A new grant gets
// a new facade even when the same package and channel are installed again.
export function guideServices(
  sources: CatalogSources | undefined,
  requested: readonly string[],
  frame: () => GuideHeaderFrame | undefined,
  current: () => boolean,
): () => Services | undefined {
  const wantsChannels = requested.includes("channels");
  const wantsMedia = requested.includes("media");
  if (!sources || !(wantsChannels || wantsMedia)) return () => undefined;
  const mounts = computed(() => {
    const f = frame();
    if (!f?.full.active || f.full.covered || f.full.columnsOpen || !f.visible) return;
    const c = wantsChannels ? sources.channels() : undefined;
    const m = wantsMedia ? sources.media() : undefined;
    const channelMount = c?.visible && c.surface === f.surface ? c.mount : 0;
    const mediaMount = m?.visible && m.surface === f.surface ? m.mount : 0;
    if (channelMount || mediaMount) return { surface: f.surface, guide: f.mount, channelMount, mediaMount };
  });
  // Ignore version-only changes without granting the other window's pilot.
  const identity = computed(() => {
    const m = mounts();
    if (m) return [m.surface, m.guide, m.channelMount, m.mediaMount].join("/");
  });
  const scope = computed<ServiceGrant | undefined>(() => {
    if (!identity()) return;
    const active = untracked(mounts);
    if (!active) return;
    const channels = !!active.channelMount;
    const media = !!active.mediaMount;
    const grant: ServiceGrant = Object.freeze({
      current: (): boolean => current() && untracked(scope) === grant,
      channels, media,
      tune: channels && requested.includes("tune"),
      preview: channels && requested.includes("preview"),
      record: channels && requested.includes("record"),
      resume: media && requested.includes("resume"),
    });
    return grant;
  });
  return computed(() => scope() ? createServices(scope, sources.channels, sources.media) : undefined);
}
