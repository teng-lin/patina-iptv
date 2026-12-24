// iOS offers no guides yet. build_ios.py stages this in place of ../BundledGuides.ts.
export const guides: readonly { id: string; title: string; version: string; load: () => Promise<unknown> }[] = [];
