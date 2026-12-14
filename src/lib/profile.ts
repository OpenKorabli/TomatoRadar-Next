import { isBotPlayer } from './match';
import {
  metricBattles,
  metricDamage,
  metricRate,
  rowStatus,
  type Row,
  type RowStatus,
} from './stats';
import type { Client, ProfileSite, Region } from './api';

/**
 * Pure model for the player hover detail and the profile context menu.
 *
 * Numbers come from the statistics object that the roster lookup already
 * produced. Nothing here starts a request or builds a URL, so hovering and
 * right-clicking never add network traffic.
 */

export interface MetricValues {
  battles: number | null;
  winRate: number | null;
  avgDamage: number | null;
}

/** Both statistics sets shown together for one player row. */
export interface PlayerDetail {
  status: RowStatus;
  account: MetricValues;
  ship: MetricValues;
  /** Whether the catalog identified the ship this player is sailing. */
  hasShip: boolean;
  /** Whether the readable account set has no usable value at all. */
  accountEmpty: boolean;
  /** Whether the readable ship set has no usable value at all. */
  shipEmpty: boolean;
}

export interface AnchorRect {
  top: number;
  left: number;
  right: number;
  bottom: number;
}

export interface FloatingSize {
  width: number;
  height: number;
}

export interface ViewportArea {
  width: number;
  height: number;
  /** Reserved band at the bottom of the window, such as the command bar. */
  footer?: number;
}

export interface FloatingPoint {
  left: number;
  top: number;
}

/** Returns a positive bounded decimal account id, or null. */
export function validAccountId(value: string | null | undefined): string | null {
  if (typeof value !== 'string' || !/^\d{1,20}$/.test(value)) {
    return null;
  }
  if (/^0+$/.test(value)) {
    return null;
  }
  return value;
}

/**
 * Returns the numeric id that identifies this player, when one is known.
 *
 * A valid id from the replay wins. Otherwise a completed lookup may have
 * resolved the nickname to an id, including a hidden or unavailable profile,
 * because the account itself was still found. Failed and loading lookups never
 * supply an id, which keeps the action honest without another request.
 */
export function resolvedAccountId(row: Row): string | null {
  const direct = validAccountId(row.player.accountId);
  if (direct !== null) {
    return direct;
  }
  if (!row.lookup || row.lookup.state !== 'done') {
    return null;
  }
  return validAccountId(row.lookup.stats.accountId);
}

/** Returns the id worth offering external actions for, excluding AI rows. */
export function profileAccountId(row: Row): string | null {
  if (row.bot || isBotPlayer(row.player)) {
    return null;
  }
  return resolvedAccountId(row);
}

/** Whether this client and region pair can produce any profile link. */
export function clientRegionAllowed(client: Client, region: Region): boolean {
  return client === 'lesta' ? region === 'ru' : region !== 'ru';
}

/** Whether one destination exists for this client and region. */
export function siteAvailable(
  client: Client,
  region: Region,
  site: ProfileSite,
): boolean {
  if (!clientRegionAllowed(client, region)) {
    return false;
  }
  if (site === 'official') {
    return true;
  }
  return site === 'wowsNumbers' ? client === 'wargaming' : client === 'lesta';
}

/** The destinations offered for this client and region, in menu order. */
export function profileSites(client: Client, region: Region): ProfileSite[] {
  return SITE_ORDER.filter((site) => siteAvailable(client, region, site));
}

const SITE_ORDER: readonly ProfileSite[] = [
  'official',
  'wowsNumbers',
  'proships',
  'cryships',
];

/** Both statistics sets for the hover panel, independent of the pivot. */
export function playerDetail(row: Row, networkEnabled: boolean): PlayerDetail {
  const status = rowStatus(row, networkEnabled);
  // Every status other than `ok` is explained by a note instead of numbers,
  // so a stale lookup or a disabled network cannot leak a value.
  const readable = status === 'ok';
  const account: MetricValues = {
    battles: readable ? metricBattles(row, 'account') : null,
    winRate: readable ? metricRate(row, 'account') : null,
    avgDamage: readable ? metricDamage(row, 'account') : null,
  };
  const ship: MetricValues = {
    battles: readable ? metricBattles(row, 'ship') : null,
    winRate: readable ? metricRate(row, 'ship') : null,
    avgDamage: readable ? metricDamage(row, 'ship') : null,
  };
  return {
    status,
    account,
    ship,
    hasShip: row.ship !== null,
    accountEmpty:
      account.battles === null &&
      account.winRate === null &&
      account.avgDamage === null,
    shipEmpty:
      ship.battles === null && ship.winRate === null && ship.avgDamage === null,
  };
}

/**
 * Places a floating panel next to an anchor inside the viewport.
 *
 * The panel prefers the space below the anchor, flips above when that would
 * cross the reserved footer band, then clamps into the viewport. It never
 * returns a position that clips the panel at the top, right or bottom.
 */
export function placeFloating(
  anchor: AnchorRect,
  size: FloatingSize,
  viewport: ViewportArea,
  gap = 4,
  margin = 8,
): FloatingPoint {
  const footer = viewport.footer ?? 0;
  const bottomLimit = Math.max(margin, viewport.height - footer - margin);
  let top = anchor.bottom + gap;
  if (top + size.height > bottomLimit) {
    top = anchor.top - gap - size.height;
  }
  if (top + size.height > bottomLimit) {
    top = bottomLimit - size.height;
  }
  if (top < margin) {
    top = margin;
  }
  let left = anchor.left;
  if (left + size.width > viewport.width - margin) {
    left = viewport.width - margin - size.width;
  }
  if (left < margin) {
    left = margin;
  }
  return { left: Math.round(left), top: Math.round(top) };
}

/** Converts a mouse position into a zero-size anchor for a context menu. */
export function pointAnchor(x: number, y: number): AnchorRect {
  return { top: y, left: x, right: x, bottom: y };
}
