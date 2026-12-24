import type {
  Client,
  GameTextResponse,
  ProfileSite,
  Region,
  Roster,
  ShipInfo,
  Theme,
} from './api';
import {
  clientLabel,
  formatDamage,
  formatNumber,
  formatRate,
  regionLabel,
  tierLabel,
  tierNumeral,
  timeLabel,
} from './format';
import {
  gameClassLabel,
  gameMapLabel,
  gameModeLabel,
  gamePlayerLabel,
  gameShipLabel,
  gameSortText,
} from './game-text';
import { damageTone, winRateTone } from './grade';
import { t, tPlural, type Locale, type MessageKey } from './i18n';
import { splitTeams } from './match';
import { playerDetail, profileAccountId, profileSites } from './profile';
import {
  buildRows,
  classRank,
  shipClassKey,
  sortRows,
  statusNote,
  teamMetrics,
  type Lookup,
  type MetricSet,
  type Row,
} from './stats';

export interface LanSnapshotInput {
  source: 'live' | 'manual' | 'idle';
  locale: Locale;
  gameLocale: Locale;
  theme: Theme;
  networkEnabled: boolean;
  monitorState: string;
  client: Client;
  region: Region;
  roster: Roster | null;
  lookups: Record<string, Lookup>;
  catalog: Record<string, ShipInfo>;
  gameText: GameTextResponse;
  loadingCount: number;
  doneCount: number;
  totalTracked: number;
  accountStableBattles: number;
  shipStableBattles: number;
  fadeByBattles: boolean;
}

export interface CompanionMetricBlock {
  battles: number | null;
  battlesText: string;
  winRate: number | null;
  winRateText: string;
  winRateColorDark: string | null;
  winRateColorLight: string | null;
  avgDamage: number | null;
  avgDamageText: string;
  avgDamageColorDark: string | null;
  avgDamageColorLight: string | null;
  hasShip?: boolean;
  empty: boolean;
}

export interface CompanionProfileLink {
  site: ProfileSite;
  label: string;
  path: string;
}

export interface CompanionPlayer {
  key: string;
  team: 'ally' | 'enemy' | 'unknown';
  index: number;
  name: string;
  clanTag: string | null;
  clanColor: string | null;
  self: boolean;
  bot: boolean;
  shipName: string;
  shipClass: string;
  shipClassKey: string | null;
  shipClassRank: number;
  shipTier: number | null;
  shipTierLabel: string;
  shipTierNumeral: string | null;
  shipMeta: string;
  status: string;
  statusNote: string;
  account: CompanionMetricBlock;
  ship: CompanionMetricBlock;
  noAccountBattlesNote: string | null;
  noShipNote: string | null;
  noShipBattlesNote: string | null;
  profileLinks: CompanionProfileLink[];
  noProfileNote: string | null;
}

const PROFILE_SITE_KEYS: Record<ProfileSite, MessageKey> = {
  official: 'profile.official',
  wowsNumbers: 'profile.wowsNumbers',
  proships: 'profile.proships',
  cryships: 'profile.cryships',
};

export interface CompanionSummary {
  sample: number;
  meanWinRate: number | null;
  meanWinRateText: string;
  meanWinRateColorDark: string | null;
  meanWinRateColorLight: string | null;
  meanBattlesText: string;
}

export interface LanSnapshot {
  version: 1;
  source: 'live' | 'manual' | 'idle';
  locale: Locale;
  theme: Theme;
  networkEnabled: boolean;
  monitorState: string;
  clientLabel: string;
  regionLabel: string;
  labels: Record<string, string>;
  match: {
    mapName: string;
    modeName: string;
    dateTime: string | null;
    playerCountText: string;
    progressText: string;
    loadingCount: number;
    teams: {
      ally: CompanionPlayer[];
      enemy: CompanionPlayer[];
      unknown: CompanionPlayer[];
    };
    summaries: {
      account: {
        ally: CompanionSummary;
        enemy: CompanionSummary;
      };
      ship: {
        ally: CompanionSummary;
        enemy: CompanionSummary;
      };
    };
  } | null;
}

export function buildLanShareUrl(ip: string, port: number, token: string): string {
  return `http://${ip}:${port}/?t=${encodeURIComponent(token)}`;
}

function buildLabels(locale: Locale): Record<string, string> {
  return {
    appName: t(locale, 'app.name'),
    waitingTitle: t(locale, 'companion.waitingTitle'),
    waitingDesc: t(locale, 'companion.waitingDesc'),
    manualBadge: t(locale, 'companion.manualBadge'),
    tabAlly: t(locale, 'match.teamAlly'),
    tabEnemy: t(locale, 'match.teamEnemy'),
    tabChart: t(locale, 'companion.tabChart'),
    metricAccount: t(locale, 'match.metricAccount'),
    metricShip: t(locale, 'match.metricShip'),
    sortDefault: t(locale, 'companion.sortDefault'),
    sortWinRate: t(locale, 'table.winRate'),
    sortAvgDamage: t(locale, 'table.damage'),
    sortBattles: t(locale, 'table.battles'),
    battles: t(locale, 'table.battles'),
    battlesShort: t(locale, 'companion.battlesShort'),
    winRate: t(locale, 'table.winRate'),
    damage: t(locale, 'table.damage'),
    accountScope: t(locale, 'table.accountScope'),
    shipScope: t(locale, 'table.shipScope'),
    teamSummary: t(locale, 'companion.teamSummary'),
    noData: t(locale, 'companion.noData'),
    offline: t(locale, 'match.offline'),
    chartEmpty: t(locale, 'match.chartEmpty'),
    chartLoading: t(locale, 'match.chartLoading'),
    chartModeLineDesc: t(locale, 'chart.modeLineDesc'),
    chartModeLineAsc: t(locale, 'chart.modeLineAsc'),
    chartModeBarsClassTier: t(locale, 'chart.modeBarsClassTier'),
    chartModeBarsTierClass: t(locale, 'chart.modeBarsTierClass'),
    chartModeBarsClass: t(locale, 'chart.modeBarsClass'),
    chartModeBarsTier: t(locale, 'chart.modeBarsTier'),
    chartModeKde: t(locale, 'chart.modeKde'),
    kdeSubtitle: t(locale, 'chart.modeKde'),
    tierUnknown: t(locale, 'chart.tierUnknown'),
    themeDark: t(locale, 'settings.themeDark'),
    themeLight: t(locale, 'settings.themeLight'),
    connected: t(locale, 'companion.connected'),
    reconnecting: t(locale, 'companion.reconnecting'),
    unauthorized: t(locale, 'companion.unauthorized'),
    details: t(locale, 'companion.details'),
    close: t(locale, 'companion.close'),
    unknownTeam: t(locale, 'companion.unknownTeam'),
    tapChartHint: t(locale, 'companion.tapChartHint'),
    tapRowHint: t(locale, 'companion.tapRowHint'),
    allyShort: t(locale, 'chart.legendAlly'),
    enemyShort: t(locale, 'chart.legendEnemy'),
  };
}

function buildSummary(
  rows: Row[],
  metric: MetricSet,
  input: LanSnapshotInput,
): CompanionSummary {
  const metrics = teamMetrics(rows, metric);
  return {
    sample: metrics.sample,
    meanWinRate: metrics.meanWinRate,
    meanWinRateText: formatRate(metrics.meanWinRate, input.locale),
    meanWinRateColorDark: winRateTone(metrics.meanWinRate, null, {
      theme: 'dark',
      fade: false,
      stable: input.accountStableBattles,
    }),
    meanWinRateColorLight: winRateTone(metrics.meanWinRate, null, {
      theme: 'light',
      fade: false,
      stable: input.accountStableBattles,
    }),
    meanBattlesText: formatNumber(
      metrics.meanBattles === null ? null : Math.round(metrics.meanBattles),
      input.locale,
    ),
  };
}

function mapMetricBlock(
  kind: MetricSet,
  values: { battles: number | null; winRate: number | null; avgDamage: number | null },
  tier: number | null,
  empty: boolean,
  hasShip: boolean | undefined,
  input: LanSnapshotInput,
): CompanionMetricBlock {
  const stable =
    kind === 'account' ? input.accountStableBattles : input.shipStableBattles;
  return {
    battles: values.battles,
    battlesText: formatNumber(values.battles, input.locale),
    winRate: values.winRate,
    winRateText: formatRate(values.winRate, input.locale),
    winRateColorDark: winRateTone(values.winRate, values.battles, {
      theme: 'dark',
      fade: input.fadeByBattles,
      stable,
    }),
    winRateColorLight: winRateTone(values.winRate, values.battles, {
      theme: 'light',
      fade: input.fadeByBattles,
      stable,
    }),
    avgDamage: values.avgDamage,
    avgDamageText: formatDamage(values.avgDamage, input.locale),
    avgDamageColorDark: damageTone(kind, values.avgDamage, tier, values.battles, {
      theme: 'dark',
      fade: input.fadeByBattles,
      stable,
    }),
    avgDamageColorLight: damageTone(kind, values.avgDamage, tier, values.battles, {
      theme: 'light',
      fade: input.fadeByBattles,
      stable,
    }),
    hasShip,
    empty,
  };
}

function mapPlayer(
  row: Row,
  team: 'ally' | 'enemy' | 'unknown',
  sortedIndex: number,
  input: LanSnapshotInput,
): CompanionPlayer {
  const detail = playerDetail(row, input.networkEnabled);
  const clan = row.bot ? null : row.player.clan;
  const clanTag = clan?.tag ? clan.tag : null;
  const clanColor = clan?.color
    ? `#${clan.color.toString(16).padStart(6, '0')}`
    : null;
  const shipName =
    gameShipLabel(input.gameText, row.ship, row.player.shipId, input.gameLocale) ??
    row.player.shipId ??
    t(input.locale, 'match.unknownShip');
  const shipClass = row.ship
    ? gameClassLabel(input.gameText, input.gameLocale, row.ship.class)
    : '';
  const shipTier = row.ship?.tier ?? null;
  const shipTierLabel = row.ship ? tierLabel(input.locale, row.ship.tier) : '';
  const shipMeta = row.ship ? `${shipClass} · ${shipTierLabel}` : '';

  const accountId = profileAccountId(row);
  const client = input.roster?.client ?? input.client;
  const profileLinks: CompanionProfileLink[] =
    accountId !== null
      ? profileSites(client, input.region).map((site) => ({
          site,
          label: t(input.locale, PROFILE_SITE_KEYS[site]),
          path: `/profile?client=${encodeURIComponent(client)}&region=${encodeURIComponent(input.region)}&site=${encodeURIComponent(site)}&accountId=${encodeURIComponent(accountId)}&name=${encodeURIComponent(row.player.name)}`,
        }))
      : [];
  const noProfileNote =
    !row.bot && accountId === null ? t(input.locale, 'profile.noAccount') : null;

  return {
    key: row.key,
    team,
    index: sortedIndex,
    name: gamePlayerLabel(input.gameText, row.player.name, row.bot),
    clanTag,
    clanColor,
    self: row.self,
    bot: row.bot,
    shipName,
    shipClass,
    shipClassKey: shipClassKey(row.ship?.class),
    shipClassRank: classRank(row.ship?.class),
    shipTier,
    shipTierLabel,
    shipTierNumeral: tierNumeral(shipTier),
    shipMeta,
    status: detail.status,
    statusNote: detail.status === 'ok' ? '' : statusNote(detail.status, input.locale),
    account: mapMetricBlock(
      'account',
      detail.account,
      shipTier,
      detail.accountEmpty,
      undefined,
      input,
    ),
    ship: mapMetricBlock(
      'ship',
      detail.ship,
      shipTier,
      detail.shipEmpty,
      detail.hasShip,
      input,
    ),
    noAccountBattlesNote: detail.accountEmpty
      ? t(input.locale, 'profile.noAccountBattles')
      : null,
    noShipNote: !detail.hasShip ? t(input.locale, 'profile.noShip') : null,
    noShipBattlesNote:
      detail.hasShip && detail.shipEmpty
        ? t(input.locale, 'profile.noShipBattles')
        : null,
    profileLinks,
    noProfileNote,
  };
}

export function buildLanSnapshot(input: LanSnapshotInput): LanSnapshot {
  const base = {
    version: 1 as const,
    source: input.source,
    locale: input.locale,
    theme: input.theme,
    networkEnabled: input.networkEnabled,
    monitorState: input.monitorState,
    clientLabel: clientLabel(input.client),
    regionLabel: regionLabel(input.region, input.locale),
    labels: buildLabels(input.locale),
  };

  if (!input.roster) {
    return {
      ...base,
      match: null,
    };
  }

  const split = splitTeams(input.roster);
  const context = {
    client: input.roster.client,
    region: input.region,
    roster: input.roster,
    lookups: input.lookups,
    catalog: input.catalog,
  };
  const sortText = gameSortText(input.gameText);
  const allyRows = sortRows(
    buildRows(split.allies, context),
    { key: 'default', direction: 'desc' },
    'account',
    input.gameLocale,
    sortText,
  );
  const enemyRows = sortRows(
    buildRows(split.enemies, context),
    { key: 'default', direction: 'desc' },
    'account',
    input.gameLocale,
    sortText,
  );
  const unknownRows = sortRows(
    buildRows(split.unknown, context),
    { key: 'default', direction: 'desc' },
    'account',
    input.gameLocale,
    sortText,
  );

  const progressText =
    input.networkEnabled && input.loadingCount > 0 && input.totalTracked > 0
      ? t(input.locale, 'match.progress', {
          done: formatNumber(input.doneCount, input.locale),
          total: formatNumber(input.totalTracked, input.locale),
        })
      : '';

  return {
    ...base,
    match: {
      mapName: gameMapLabel(
        input.gameText,
        input.roster.mapName,
        input.gameLocale,
      ),
      modeName: gameModeLabel(
        input.gameText,
        input.roster.matchGroup,
        input.gameLocale,
      ),
      dateTime: timeLabel(input.roster.dateTime),
      playerCountText: tPlural(
        input.locale,
        input.roster.players.length,
        'match.playersOne',
        'match.players',
        { count: formatNumber(input.roster.players.length, input.locale) },
      ),
      progressText,
      loadingCount: input.loadingCount,
      teams: {
        ally: allyRows.map((row, idx) => mapPlayer(row, 'ally', idx, input)),
        enemy: enemyRows.map((row, idx) => mapPlayer(row, 'enemy', idx, input)),
        unknown: unknownRows.map((row, idx) =>
          mapPlayer(row, 'unknown', idx, input),
        ),
      },
      summaries: {
        account: {
          ally: buildSummary(allyRows, 'account', input),
          enemy: buildSummary(enemyRows, 'account', input),
        },
        ship: {
          ally: buildSummary(allyRows, 'ship', input),
          enemy: buildSummary(enemyRows, 'ship', input),
        },
      },
    },
  };
}
