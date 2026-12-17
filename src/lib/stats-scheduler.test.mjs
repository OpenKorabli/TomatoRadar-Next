import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import ts from 'typescript';

async function loadTypeScript(relativePath) {
  const source = readFileSync(new URL(relativePath, import.meta.url), 'utf8');
  const compiled = ts.transpileModule(source, {
    compilerOptions: {
      module: ts.ModuleKind.ESNext,
      target: ts.ScriptTarget.ES2022,
      verbatimModuleSyntax: false,
    },
  }).outputText;
  return import(
    `data:text/javascript;base64,${Buffer.from(compiled).toString('base64')}`
  );
}

const { StatsScheduler } = await loadTypeScript('./stats-scheduler.ts');
const match = await loadTypeScript('./match.ts');

function player(name, accountId, teamId, relation = 'ally') {
  return {
    name,
    accountId,
    teamId,
    relation,
    shipId: null,
  };
}

function roster(players) {
  return {
    client: 'lesta',
    playerName: null,
    matchGroup: 'pve',
    dateTime: null,
    mapName: 'spaces/s02_Naval_Defense',
    players,
  };
}

function deferred() {
  let resolve;
  let reject;
  const promise = new Promise((resolvePromise, rejectPromise) => {
    resolve = resolvePromise;
    reject = rejectPromise;
  });
  return { promise, resolve, reject };
}

async function flush() {
  for (let index = 0; index < 8; index += 1) {
    await Promise.resolve();
  }
}

function controlledRequests() {
  const calls = [];
  const pending = new Map();
  let active = 0;
  let maxActive = 0;

  function start(playerValue) {
    const key = playerValue.accountId ?? playerValue.name;
    calls.push(key);
    active += 1;
    maxActive = Math.max(maxActive, active);
    const request = deferred();
    pending.set(key, request);
    return request.promise.finally(() => {
      active -= 1;
    });
  }

  return {
    start,
    calls,
    get active() {
      return active;
    },
    get maxActive() {
      return maxActive;
    },
    resolve(key, value) {
      pending.get(key)?.resolve(value);
    },
    reject(key, error) {
      pending.get(key)?.reject(error);
    },
  };
}

function tasksFor(current, requests) {
  return current.players
    .filter((playerValue) => !match.isBotPlayer(playerValue))
    .map((playerValue) => ({
      key: match.lookupKey('lesta', 'ru', playerValue),
      run: () => requests.start(playerValue),
    }));
}

function schedulerFor(requests) {
  const loading = new Set();
  const done = new Map();
  const errors = new Map();
  const scheduler = new StatsScheduler({
    onLoading: (key) => loading.add(key),
    onDone: (key, value) => done.set(key, value),
    onError: (key, error) => errors.set(key, error),
  });
  scheduler.setEnabled(true);
  return { scheduler, loading, done, errors };
}

test('same-match growth never duplicates queued, active or settled stats', async () => {
  const basePlayers = Array.from({ length: 6 }, (_, index) =>
    player(`Human ${index + 1}`, `${1001 + index}`, 0),
  );
  const base = roster(basePlayers);
  const requests = controlledRequests();
  const { scheduler, loading, done, errors } = schedulerFor(requests);

  scheduler.update(tasksFor(base, requests));
  assert.equal(requests.calls.length, 4, 'first four workers start');
  assert.equal(requests.maxActive, 4, 'four-worker limit holds');
  assert.equal(loading.size, 4);
  const firstFour = [...requests.calls];
  assert.deepEqual(new Set(firstFour), new Set(basePlayers.slice(0, 4).map((p) => p.accountId)));

  // The roster grows while the first four are still blocked. The AI has a
  // negative identifier and must never become a task.
  const grownPlayers = [
    ...basePlayers,
    player('Extra Human', '1007', 0),
    player('AI Bot', '-1', 1, 'enemy'),
  ];
  const grown = roster(grownPlayers);
  const grownTasks = tasksFor(grown, requests);
  scheduler.retain(new Set(grownTasks.map((task) => task.key)));
  scheduler.update(grownTasks);
  assert.equal(requests.calls.length, 4, 'growth does not duplicate blocked keys');

  for (const key of firstFour) {
    requests.resolve(key, { key });
  }
  await flush();
  assert.equal(requests.calls.length, 7, 'the two queued humans and the new human start once');
  assert.equal(requests.maxActive, 4, 'growth still respects four active requests');
  assert.equal(
    requests.calls.filter((key) => key === '-1').length,
    0,
    'AI players are never queried',
  );

  const remaining = requests.calls.filter((key) => !firstFour.includes(key));
  for (const key of remaining) {
    requests.resolve(key, { key });
  }
  await flush();

  assert.equal(requests.active, 0);
  assert.equal(done.size, 7);
  assert.equal(errors.size, 0);
  assert.equal(
    new Set(requests.calls).size,
    7,
    'each human was requested exactly once',
  );
  for (const human of [...basePlayers, grownPlayers[6]]) {
    const key = match.lookupKey('lesta', 'ru', human);
    assert.equal(
      requests.calls.filter((called) => called === human.accountId).length,
      1,
      `one request for ${human.accountId}`,
    );
    assert.ok(done.has(key));
  }

  const settledCalls = requests.calls.length;
  const unchangedTasks = tasksFor(grown, requests);
  scheduler.retain(new Set(unchangedTasks.map((task) => task.key)));
  scheduler.update(unchangedTasks);
  await flush();
  assert.equal(requests.calls.length, settledCalls, 'unchanged update re-fetches nothing');
});

test('explicit retry is the only way to retry an error key', async () => {
  let calls = 0;
  let failures = 0;
  let successes = 0;
  const scheduler = new StatsScheduler({
    onLoading() {},
    onDone() {
      successes += 1;
    },
    onError() {
      failures += 1;
    },
  });
  scheduler.setEnabled(true);
  const task = {
    key: 'human',
    run: async () => {
      calls += 1;
      if (calls === 1) {
        throw new Error('temporary failure');
      }
      return { ok: true };
    },
  };

  scheduler.update([task]);
  await flush();
  assert.equal(calls, 1);
  assert.equal(failures, 1);

  scheduler.update([task]);
  await flush();
  assert.equal(calls, 1, 'ordinary updates do not retry errors');

  scheduler.retry([task]);
  await flush();
  assert.equal(calls, 2);
  assert.equal(successes, 1);
});

test('disabled scheduler is opt-in and generation-safe', async () => {
  let calls = 0;
  let oldDone = 0;
  let newDone = 0;
  const gate = deferred();
  const scheduler = new StatsScheduler({
    onLoading() {},
    onDone: (key) => {
      if (key === 'old') {
        oldDone += 1;
      } else {
        newDone += 1;
      }
    },
    onError() {},
  });

  scheduler.update([
    {
      key: 'old',
      run: () => {
        calls += 1;
        return gate.promise;
      },
    },
  ]);
  assert.equal(calls, 0, 'disabled scheduler does not start work');

  scheduler.setEnabled(true);
  scheduler.update([
    {
      key: 'old',
      run: () => {
        calls += 1;
        return gate.promise;
      },
    },
  ]);
  assert.equal(calls, 1);

  scheduler.reset();
  scheduler.update([
    {
      key: 'new',
      run: async () => {
        calls += 1;
        return { ok: true };
      },
    },
  ]);
  await flush();
  assert.equal(newDone, 1);

  gate.resolve({ ok: true });
  await flush();
  assert.equal(oldDone, 0, 'a reset ignores the old generation result');
  assert.equal(calls, 2);
});

function fakeTimers() {
  let nextId = 1;
  const scheduled = [];
  return {
    scheduled,
    scheduleTimer(callback, delayMs) {
      const id = nextId;
      nextId += 1;
      scheduled.push({ id, callback, delayMs, cleared: false });
      return id;
    },
    clearTimer(handle) {
      const entry = scheduled.find((item) => item.id === handle);
      if (entry) {
        entry.cleared = true;
      }
    },
    async runNext() {
      const next = scheduled.find((item) => !item.cleared && !item.ran);
      if (!next) {
        return false;
      }
      next.ran = true;
      next.callback();
      await flush();
      return true;
    },
  };
}

test('automatic retries recover before limit and report errors after exhaustion', async () => {
  const timers = fakeTimers();
  const events = [];
  let transientCalls = 0;
  let alwaysFailCalls = 0;
  const scheduler = new StatsScheduler({
    maxRetries: 2,
    retryDelayMs: (attempt) => attempt * 100,
    scheduleTimer: timers.scheduleTimer,
    clearTimer: timers.clearTimer,
    onLoading: (key) => events.push(`loading:${key}`),
    onDone: (key, value) => events.push(`done:${key}:${value}`),
    onError: (key, error) => events.push(`error:${key}:${error.message}`),
  });
  scheduler.setEnabled(true);

  const tasks = [
    {
      key: 'recover',
      run: async () => {
        transientCalls += 1;
        if (transientCalls < 3) {
          throw new Error('timeout');
        }
        return 'ok';
      },
    },
    {
      key: 'fail',
      run: async () => {
        alwaysFailCalls += 1;
        throw new Error('still failing');
      },
    },
  ];

  scheduler.update(tasks);
  await flush();

  assert.equal(transientCalls, 1);
  assert.equal(alwaysFailCalls, 1);
  assert.deepEqual(
    events,
    ['loading:recover', 'loading:fail'],
    'no onError emitted while retries remain',
  );
  assert.deepEqual(
    timers.scheduled.map((entry) => entry.delayMs),
    [100, 100],
  );

  await timers.runNext();
  await timers.runNext();
  assert.equal(transientCalls, 2);
  assert.equal(alwaysFailCalls, 2);
  assert.ok(!events.some((entry) => entry.startsWith('error:')));

  await timers.runNext();
  await timers.runNext();
  assert.equal(transientCalls, 3);
  assert.equal(alwaysFailCalls, 3);
  assert.ok(events.includes('done:recover:ok'));
  assert.ok(events.includes('error:fail:still failing'));

  // Manual retry resets retry budget cleanly.
  scheduler.retry(tasks);
  await flush();
  assert.equal(alwaysFailCalls, 4);
  await timers.runNext();
  assert.equal(alwaysFailCalls, 5);
});

test('automatic retry respects 0 limit, non-retryable errors, concurrency, and cancellation', async () => {
  const timers = fakeTimers();
  let calls = 0;
  let errors = 0;
  let concurrentRuns = 0;
  let maxConcurrentRuns = 0;

  const scheduler = new StatsScheduler({
    maxConcurrent: 1,
    maxRetries: 3,
    retryDelayMs: () => 50,
    shouldRetry: (error) => error.message !== 'player-not-found',
    scheduleTimer: timers.scheduleTimer,
    clearTimer: timers.clearTimer,
    onLoading() {},
    onDone() {},
    onError() {
      errors += 1;
    },
  });
  scheduler.setEnabled(true);

  const gate = deferred();
  scheduler.update([
    {
      key: 'permanent',
      run: async () => {
        calls += 1;
        throw new Error('player-not-found');
      },
    },
    {
      key: 'waiting-retry',
      run: async () => {
        concurrentRuns += 1;
        maxConcurrentRuns = Math.max(maxConcurrentRuns, concurrentRuns);
        try {
          await gate.promise;
          throw new Error('transient');
        } finally {
          concurrentRuns -= 1;
        }
      },
    },
  ]);
  await flush();
  assert.equal(calls, 1);
  assert.equal(errors, 1, 'non-retryable error fails immediately without scheduling retry');
  assert.equal(timers.scheduled.length, 0);

  gate.resolve();
  await flush();
  assert.equal(maxConcurrentRuns, 1);
  assert.equal(timers.scheduled.length, 1, 'retryWait timer scheduled');

  // Other queued work can still run while a key is in retryWait.
  let secondRan = 0;
  scheduler.update([
    {
      key: 'other',
      run: async () => {
        secondRan += 1;
        return 'done';
      },
    },
  ]);
  await flush();
  assert.equal(secondRan, 1, 'retryWait does not occupy a concurrency slot');

  // Retain drops pending retry timer cleanly.
  scheduler.retain(new Set(['other']));
  assert.equal(timers.scheduled[0].cleared, true);
  assert.equal(await timers.runNext(), false);

  // setMaxRetries(0) stops automatic retries for subsequent failures.
  scheduler.setMaxRetries(0);
  let zeroCalls = 0;
  scheduler.update([
    {
      key: 'zero',
      run: async () => {
        zeroCalls += 1;
        throw new Error('transient');
      },
    },
  ]);
  await flush();
  assert.equal(zeroCalls, 1);
  assert.equal(errors, 2);

  // reset() and setEnabled(false) cancel pending timers.
  scheduler.setMaxRetries(2);
  scheduler.update([
    {
      key: 'cancel-reset',
      run: async () => {
        throw new Error('transient');
      },
    },
  ]);
  await flush();
  const timerIndex = timers.scheduled.length - 1;
  assert.equal(timers.scheduled[timerIndex].cleared, false);
  scheduler.reset();
  assert.equal(timers.scheduled[timerIndex].cleared, true);
});
