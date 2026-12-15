import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import ts from 'typescript';

const source = readFileSync(new URL('./match.ts', import.meta.url), 'utf8');
const compiled = ts.transpileModule(source, {
  compilerOptions: {
    module: ts.ModuleKind.ESNext,
    target: ts.ScriptTarget.ES2022,
    verbatimModuleSyntax: false,
  },
}).outputText;
const match = await import(
  `data:text/javascript;base64,${Buffer.from(compiled).toString('base64')}`
);

function player(name, accountId, teamId, relation = 'unknown') {
  return {
    name,
    accountId,
    teamId,
    relation,
    shipId: null,
  };
}

function roster(players, overrides = {}) {
  return {
    client: 'lesta',
    playerName: null,
    matchGroup: 'pve',
    dateTime: null,
    mapName: 'spaces/s02_Naval_Defense',
    players,
    ...overrides,
  };
}

function asymmetricRoster() {
  const players = [player('Self', '1001', 0, 'selfPlayer')];
  for (let index = 0; index < 10; index += 1) {
    players.push(player('AllyBot', `-${index + 1}`, 0, 'ally'));
  }
  for (let index = 0; index < 24; index += 1) {
    players.push(player('EnemyBot', `-${index + 101}`, 1, 'enemy'));
  }
  return roster(players, { playerName: 'Self' });
}

test('negative account identifiers mark MK bots', () => {
  assert.equal(match.isBotPlayer(player('Bot', '-7', 1)), true);
  assert.equal(match.isBotPlayer(player(':Bot', null, 1)), true);
  assert.equal(match.isBotPlayer(player('Human', '1001', 0)), false);
  assert.equal(match.isBotPlayer(player('Human', null, 0)), false);
});

test('a late clan tag keeps the battle, player identity and stats cache key', () => {
  const original = player('Captain', null, 1);
  const tagged = { ...original, clan: { tag: 'T-M', id: '321', color: 0xcc9966 } };
  assert.equal(match.sameBattle(roster([original]), roster([tagged])), true);
  assert.equal(match.playerIdentity(original), match.playerIdentity(tagged));
  assert.equal(
    match.lookupKey('wargaming', 'asia', original),
    match.lookupKey('wargaming', 'asia', tagged),
  );
});

test('11 versus 24 stays split without an equal-size assumption', () => {
  const split = match.splitTeams(asymmetricRoster());
  assert.equal(split.allies.length, 11);
  assert.equal(split.enemies.length, 24);
  assert.equal(split.unknown.length, 0);
  assert.equal(split.selfTeamId, 0);
});

test('sides stay unknown until the recording player is known', () => {
  const players = [
    player('Human', '1001', 0),
    player('AllyBot', '-1', 0),
    player('EnemyBot', '-2', 1),
  ];
  const split = match.splitTeams(roster(players));
  assert.equal(split.allies.length, 0);
  assert.equal(split.enemies.length, 0);
  assert.equal(split.unknown.length, 3);
});

test('roster growth is the same battle while metadata arrives', () => {
  const seven = roster(
    [
      player('Self', '1001', 0),
      ...Array.from({ length: 6 }, (_, index) =>
        player('Human', `${1002 + index}`, 0),
      ),
    ],
    { playerName: null },
  );
  const grown = roster(
    [
      ...seven.players,
      ...Array.from({ length: 4 }, (_, index) =>
        player('AllyBot', `-${index + 1}`, 0, 'ally'),
      ),
      ...Array.from({ length: 24 }, (_, index) =>
        player('EnemyBot', `-${index + 101}`, 1, 'enemy'),
      ),
    ],
    { playerName: 'Self' },
  );
  assert.equal(match.sameBattle(seven, grown), true);

  const nextBattle = roster(grown.players, {
    playerName: 'Self',
    dateTime: '14.12.2026 10:30:00',
  });
  assert.equal(
    match.sameBattle(roster(grown.players, { playerName: 'Self', dateTime: '14.12.2026 09:00:00' }), nextBattle),
    false,
  );
  assert.equal(match.sameBattle(asymmetricRoster(), seven), false);
});
