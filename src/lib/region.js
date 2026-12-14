/**
 * Statistics region routing shared by the toolbar, settings, opt-in dialog,
 * table keys and network lookups.
 *
 * A loaded replay always decides both the statistics client and region. Only
 * when no replay is loaded does the selected monitoring client decide.
 */

export function statsClientFor(rosterClient, selectedClient) {
  return rosterClient ?? selectedClient;
}

export function normalizeWgRegion(region) {
  if (region === 'eu' || region === 'na') {
    return region;
  }
  return 'asia';
}

export function isWgRegion(region) {
  return region === 'asia' || region === 'eu' || region === 'na';
}

export function statsRegionFor(client, wgRegion) {
  return client === 'lesta' ? 'ru' : normalizeWgRegion(wgRegion);
}

/**
 * Effective region with a live detected value when it is a supported
 * Wargaming region. Lesta always stays on `ru`.
 */
export function effectiveRegionFor(client, wgRegion, liveRegion) {
  if (client === 'lesta') {
    return 'ru';
  }
  if (liveRegion === 'asia' || liveRegion === 'eu' || liveRegion === 'na') {
    return liveRegion;
  }
  return normalizeWgRegion(wgRegion);
}

/**
 * Monitoring client. A unique install marker always wins, while the saved
 * preference stays as the fallback for JSON files and unclear folders.
 */
export function monitoringClientFor(detectedClient, fallbackClient) {
  return detectedClient === 'wargaming' || detectedClient === 'lesta'
    ? detectedClient
    : fallbackClient;
}

/**
 * Region shown for the auto-monitoring tile.
 *
 * Lesta never shows a region. WoWs shows a live detection for the current
 * directory, or a region the user chose explicitly. While automatic detection
 * is disabled, the saved manual region counts as the chosen one. An implicit
 * initial `asia` with automatic detection on is not confirmed.
 */
export function monitorRegionFor(
  client,
  { autoRegion, savedRegion, liveRegion, regionSelected },
) {
  if (client !== 'wargaming') {
    return null;
  }
  if (liveRegion === 'asia' || liveRegion === 'eu' || liveRegion === 'na') {
    if (autoRegion) {
      return liveRegion;
    }
  }
  if (!autoRegion || regionSelected === true) {
    return normalizeWgRegion(savedRegion);
  }
  return null;
}

/** Dedup key shared with the backend so a region change is delivered. */
export function livePollKey(signature, region) {
  return `${signature}:${region ?? ''}`;
}
