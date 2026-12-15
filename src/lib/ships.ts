import {
  catalogInfo as queryCatalogInfo,
  refreshCatalog as requestCatalogRefresh,
  shipCatalog,
  type CatalogInfo,
  type Client,
  type ShipInfo,
} from './api';
import type { ProgressListener } from './progress';

export type { CatalogInfo } from './api';
export { localizedShip, shipNameFor } from './ship-names';

const cache: Partial<Record<Client, Record<string, ShipInfo>>> = {};
const pending: Partial<
  Record<Client, { generation: number; promise: Promise<Record<string, ShipInfo>> }>
> = {};
const generations: Partial<Record<Client, number>> = {};

function cacheGeneration(client: Client): number {
  return generations[client] ?? 0;
}

function invalidate(client: Client): void {
  generations[client] = cacheGeneration(client) + 1;
  delete cache[client];
  delete pending[client];
}

export async function loadShips(client: Client): Promise<Record<string, ShipInfo>> {
  const cached = cache[client];
  if (cached) {
    return cached;
  }
  const current = cacheGeneration(client);
  const active = pending[client];
  if (active && active.generation === current) {
    return active.promise;
  }
  const request = shipCatalog(client)
    .then((catalog): Promise<Record<string, ShipInfo>> | Record<string, ShipInfo> => {
      // A refresh may invalidate this request while it is in flight.
      if (cacheGeneration(client) === current) {
        cache[client] = catalog;
        return catalog;
      }
      // Resolve with the refreshed generation instead of letting the caller
      // apply stale names after an update.
      return loadShips(client);
    })
    .finally(() => {
      const tracked = pending[client];
      if (tracked && tracked.generation === current) {
        delete pending[client];
      }
    });
  pending[client] = { generation: current, promise: request };
  return request;
}

export async function catalogInfo(client: Client): Promise<CatalogInfo> {
  return queryCatalogInfo(client);
}

export async function refreshCatalog(
  client: Client,
  onProgress?: ProgressListener,
): Promise<CatalogInfo> {
  const info = await requestCatalogRefresh(client, onProgress);
  invalidate(client);
  return info;
}

export function shipFor(
  catalog: Record<string, ShipInfo>,
  shipId: string | null,
): ShipInfo | null {
  if (shipId === null) {
    return null;
  }
  return catalog[shipId] ?? null;
}
