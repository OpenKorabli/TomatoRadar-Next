/**
 * Small bounded scheduler for public player-stat requests.
 *
 * It owns the in-flight queue so a live roster update cannot enqueue a player
 * that is already queued, active, or settled. The view still owns the display
 * state through the callbacks; the scheduler only decides which unique keys
 * still need a request.
 */

export interface ScheduledTask<T> {
  key: string;
  run: () => Promise<T>;
}

export interface StatsSchedulerHooks<T> {
  onLoading: (key: string) => void;
  onDone: (key: string, value: T) => void;
  onError: (key: string, error: unknown) => void;
  maxConcurrent?: number;
}

type TaskState = 'queued' | 'active' | 'done' | 'error';

export class StatsScheduler<T> {
  private readonly onLoading: (key: string) => void;
  private readonly onDone: (key: string, value: T) => void;
  private readonly onError: (key: string, error: unknown) => void;
  private readonly maxConcurrent: number;
  private readonly states = new Map<string, TaskState>();
  private queue: ScheduledTask<T>[] = [];
  private active = 0;
  private generation = 0;
  private enabled = false;

  constructor(hooks: StatsSchedulerHooks<T>) {
    this.onLoading = hooks.onLoading;
    this.onDone = hooks.onDone;
    this.onError = hooks.onError;
    this.maxConcurrent = Math.max(1, hooks.maxConcurrent ?? 4);
  }

  setEnabled(enabled: boolean): void {
    if (this.enabled === enabled) {
      return;
    }
    this.enabled = enabled;
    if (!enabled) {
      this.generation += 1;
      this.queue = [];
      this.states.clear();
    }
  }

  /**
   * Invalidates outstanding work for a new battle or a changed query context.
   * Active requests are allowed to settle, but their callbacks are ignored and
   * they still count toward the concurrency limit.
   */
  reset(): void {
    this.generation += 1;
    this.queue = [];
    this.states.clear();
  }

  /** Enqueues only keys that have never been seen (including errors). */
  update(tasks: ScheduledTask<T>[]): void {
    if (!this.enabled) {
      return;
    }
    const seen = new Set<string>();
    for (const task of tasks) {
      if (seen.has(task.key)) {
        continue;
      }
      seen.add(task.key);
      if (this.states.has(task.key)) {
        continue;
      }
      this.states.set(task.key, 'queued');
      this.queue.push(task);
    }
    this.pump();
  }

  /** Explicitly retries only keys that ended in an error. */
  retry(tasks: ScheduledTask<T>[]): void {
    if (!this.enabled) {
      return;
    }
    const seen = new Set<string>();
    for (const task of tasks) {
      if (seen.has(task.key)) {
        continue;
      }
      seen.add(task.key);
      if (this.states.get(task.key) !== 'error') {
        continue;
      }
      this.states.set(task.key, 'queued');
      this.queue.push(task);
    }
    this.pump();
  }

  /**
   * Drops keys that no longer belong to the current roster. A request that is
   * already active may still settle, but its result is ignored.
   */
  retain(keys: Set<string>): void {
    for (const key of Array.from(this.states.keys())) {
      if (!keys.has(key)) {
        this.states.delete(key);
      }
    }
    this.queue = this.queue.filter(
      (task) => this.states.get(task.key) === 'queued',
    );
  }

  private pump(): void {
    while (
      this.enabled &&
      this.active < this.maxConcurrent &&
      this.queue.length > 0
    ) {
      const task = this.queue.shift();
      if (!task || this.states.get(task.key) !== 'queued') {
        continue;
      }
      this.states.set(task.key, 'active');
      this.active += 1;
      this.onLoading(task.key);
      const generationAtStart = this.generation;
      let result: Promise<T>;
      try {
        result = Promise.resolve(task.run());
      } catch (error) {
        result = Promise.reject(error);
      }
      result
        .then(
          (value) => {
            if (
              generationAtStart === this.generation &&
              this.states.get(task.key) === 'active'
            ) {
              this.states.set(task.key, 'done');
              this.onDone(task.key, value);
            }
          },
          (error: unknown) => {
            if (
              generationAtStart === this.generation &&
              this.states.get(task.key) === 'active'
            ) {
              this.states.set(task.key, 'error');
              this.onError(task.key, error);
            }
          },
        )
        .catch(() => {
          // A view callback must not break the scheduler or leave an
          // unhandled rejection behind.
        })
        .finally(() => {
          this.active -= 1;
          this.pump();
        });
    }
  }
}
