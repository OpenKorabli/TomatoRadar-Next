import type { Region, Roster, ShipInfo } from './api';
import { linePlot, type PlotPoint } from './chart';
import { isBotPlayer, lookupKey, splitTeams } from './match';
import {
  buildRows,
  teamMetrics,
  type Lookup,
  type MetricSet,
  type RowContext,
  type TeamMetrics,
} from './stats';

/**
 * Data used by the live home tile.
 *
 * The tile mirrors the match view: only public human profiles with a usable
 * account win rate are plotted, and each team mean is computed over exactly
 * that sample. The second tile page exists only when every current human
 * lookup has settled and at least one usable rate remains.
 */
export interface LiveTileChartData {
  ready: boolean;
  allies: PlotPoint[];
  enemies: PlotPoint[];
  allyMetrics: TeamMetrics;
  enemyMetrics: TeamMetrics;
  allyTotal: number;
  enemyTotal: number;
}

export function liveLookupKeys(
  roster: Roster,
  region: Region,
): string[] {
  return roster.players
    .filter((player) => !isBotPlayer(player))
    .map((player) => lookupKey(roster.client, region, player));
}

/**
 * True when every current human lookup is terminal.
 *
 * A missing lookup and a loading lookup are both still pending. Successful,
 * hidden, unavailable and failed lookups all count as settled so one failed
 * profile does not block the tile forever. AI players never request stats.
 */
export function liveLookupsSettled(
  roster: Roster,
  lookups: Readonly<Record<string, Lookup>>,
  region: Region,
): boolean {
  const keys = liveLookupKeys(roster, region);
  if (keys.length === 0) {
    return false;
  }
  return keys.every((key) => {
    const lookup = lookups[key];
    return lookup !== undefined && lookup.state !== 'loading';
  });
}

export function liveChartData(
  roster: Roster,
  lookups: Readonly<Record<string, Lookup>>,
  catalog: Readonly<Record<string, ShipInfo>>,
  region: Region,
  networkEnabled: boolean,
  metric: MetricSet = 'account',
): LiveTileChartData {
  const split = splitTeams(roster);
  const context: RowContext = {
    client: roster.client,
    region,
    roster,
    lookups: lookups as Record<string, Lookup>,
    catalog: catalog as Record<string, ShipInfo>,
  };
  const allies = buildRows(split.allies, context);
  const enemies = buildRows(split.enemies, context);
  const allyPoints = linePlot(allies, metric, 'desc');
  const enemyPoints = linePlot(enemies, metric, 'desc');
  const allyMetrics = teamMetrics(allies, metric);
  const enemyMetrics = teamMetrics(enemies, metric);
  const usable = allyPoints.length + enemyPoints.length > 0;
  return {
    ready:
      networkEnabled && usable && liveLookupsSettled(roster, lookups, region),
    allies: allyPoints,
    enemies: enemyPoints,
    allyMetrics,
    enemyMetrics,
    allyTotal: split.allies.length,
    enemyTotal: split.enemies.length,
  };
}
