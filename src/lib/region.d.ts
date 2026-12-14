import type { Client, Region } from './api';

export function statsClientFor(
  rosterClient: Client | null,
  selectedClient: Client,
): Client;

export function normalizeWgRegion(region: Region): Region;

export function isWgRegion(region: Region): region is 'asia' | 'eu' | 'na';

export function statsRegionFor(client: Client, wgRegion: Region): Region;

export function effectiveRegionFor(
  client: Client,
  wgRegion: Region,
  liveRegion: Region | null,
): Region;

export function monitoringClientFor(
  detectedClient: Client | null,
  fallbackClient: Client,
): Client;

export function monitorRegionFor(
  client: Client,
  options: {
    autoRegion: boolean;
    savedRegion: Region;
    liveRegion: Region | null;
    regionSelected: boolean;
  },
): Region | null;

export function livePollKey(
  signature: string,
  region: Region | null,
): string;
