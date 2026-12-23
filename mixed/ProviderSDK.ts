// The desktop host supplies one private relay per reviewed plugin load.
// Keep this URL in memory. Never display, log, cache or send it upstream.
function endpoint(path: string): string {
  const base = (globalThis as { __patinaProviderBase?: string })
    .__patinaProviderBase;
  if (!base) throw new Error("Provider unavailable");
  if (
    !path.startsWith("/") ||
    path.startsWith("//") ||
    /[\\#\s]/.test(path) ||
    path.length > 8192
  )
    throw new Error("Expected a provider-relative path");
  const url = new URL(path.slice(1), base);
  if (!url.href.startsWith(base)) throw new Error("Invalid provider path");
  return url.href;
}

/** Same-origin GET. The host validates credentialed routes and blocks redirects. */
export async function providerFetch(
  path: string,
  options: {
    json?: boolean;
    signal?: AbortSignal;
  } = {},
): Promise<Response> {
  const { signal } = options;
  return fetch(endpoint(path), {
    method: "GET",
    headers: {
      ...(options.json ? { "X-Patina-JSON": "1" } : {}),
    },
    signal,
  });
}

/** Use for remote artwork. Expires with the app process. */
export function providerMedia(path: string): string {
  return endpoint(path);
}

/** Prepare one short preview. Linux sends only a local asset to the audio service. */
export async function providerAudio(
  path: string,
  signal?: AbortSignal,
): Promise<string> {
  const response = await fetch(endpoint(path), {
    headers: { "X-Patina-Preview": "1" },
    signal,
  });
  if (!response.ok) throw new Error("Audio unavailable");
  const asset = await response.text();
  if (!/^asset:\/[\w.-]+\.(wav|mp3|flac|ogg)$/.test(asset)) {
    throw new Error("Invalid preview");
  }
  return asset;
}
