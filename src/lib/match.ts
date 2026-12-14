import type { Client, Player, Region, Roster } from './api';

export interface TeamSplit {
  allies: Player[];
  enemies: Player[];
  unknown: Player[];
  selfTeamId: number | null;
}

export function isBot(name: string): boolean {
  return name.startsWith(':');
}

export function isBotPlayer(player: Player): boolean {
  if (isBot(player.name)) {
    return true;
  }
  return player.accountId !== null && /^-\d+$/.test(player.accountId);
}

export function playerIdentity(player: Player): string {
  if (player.accountId !== null) {
    return `id:${player.accountId}`;
  }
  return `name:${player.name.toLowerCase()}`;
}

/**
 * A live stream grows the same battle roster over time. Treat a changed
 * roster as the same battle when the metadata still agrees and most known
 * players overlap; reset the view only for a genuinely different roster.
 */
export function sameBattle(previous: Roster | null, next: Roster): boolean {
  if (!previous || previous.client !== next.client) {
    return false;
  }
  if (previous.dateTime && next.dateTime && previous.dateTime !== next.dateTime) {
    return false;
  }
  if (previous.mapName && next.mapName && previous.mapName !== next.mapName) {
    return false;
  }
  if (
    previous.playerName &&
    next.playerName &&
    previous.playerName.toLowerCase() !== next.playerName.toLowerCase()
  ) {
    return false;
  }
  // A live roster normally grows. A much smaller roster is a new battle or a
  // rewritten file, not an update to the match currently on screen.
  if (next.players.length * 2 < previous.players.length) {
    return false;
  }
  const previousIds = new Set(previous.players.map(playerIdentity));
  const nextIds = new Set(next.players.map(playerIdentity));
  if (previousIds.size === 0 || nextIds.size === 0) {
    return false;
  }
  let shared = 0;
  for (const id of nextIds) {
    if (previousIds.has(id)) {
      shared += 1;
    }
  }
  return shared >= Math.ceil(Math.min(previousIds.size, nextIds.size) * 0.5);
}

export function isSelf(player: Player, roster: Roster): boolean {
  if (player.relation === 'selfPlayer') {
    return true;
  }
  return (
    roster.playerName !== null &&
    player.name.toLowerCase() === roster.playerName.toLowerCase()
  );
}

export function splitTeams(roster: Roster): TeamSplit {
  const allies: Player[] = [];
  const enemies: Player[] = [];
  const unknown: Player[] = [];
  const self =
    roster.players.find((player) => player.relation === 'selfPlayer') ??
    (roster.playerName
      ? roster.players.find(
          (player) =>
            player.name.toLowerCase() === roster.playerName?.toLowerCase(),
        )
      : undefined);
  const selfTeamId = self?.teamId ?? null;

  for (const player of roster.players) {
    if (player.relation === 'selfPlayer' || player.relation === 'ally') {
      allies.push(player);
      continue;
    }
    if (player.relation === 'enemy') {
      enemies.push(player);
      continue;
    }
    if (player.teamId !== null && selfTeamId !== null) {
      if (player.teamId === selfTeamId) {
        allies.push(player);
      } else {
        enemies.push(player);
      }
      continue;
    }
    unknown.push(player);
  }

  return { allies, enemies, unknown, selfTeamId };
}

export function lookupKey(
  client: Client,
  region: Region,
  player: Player,
): string {
  return [
    client,
    region,
    player.accountId ?? '',
    player.name,
    player.shipId ?? '',
  ].join('|');
}

export function numericId(value: string | null): string | null {
  if (value === null) {
    return null;
  }
  if (!/^\d{1,20}$/.test(value) || /^0+$/.test(value)) {
    return null;
  }
  return value;
}
