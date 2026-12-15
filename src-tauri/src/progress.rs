//! Streamed transfer progress shared by game text, ship catalogs and app updates.
//!
//! Progress is driven only by bytes that were actually received. A known total
//! is reported as a percentage by the interface; an unknown total (for example
//! an opaque official game archive or a response without `Content-Length`)
//! stays an indeterminate bar. Events are throttled so a fast transfer does not
//! flood the webview, and every tracker sends a terminal event on completion,
//! failure or drop so the interface can never keep a stale bar.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::ipc::Channel;
use tomato_game_l10n::GameLanguage;
use tomato_replay::Client;

/// Minimum time between two non-final progress events for one transfer.
const MIN_EMIT_INTERVAL: Duration = Duration::from_millis(150);

/// Transfer family used by the interface to route an event to its own bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ProgressKind {
    GameText,
    Catalog,
    AppUpdate,
}

/// Lifecycle of one transfer scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProgressState {
    Running,
    Completed,
    Failed,
}

/// One progress event sent from Rust to Svelte.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferProgress {
    pub scope: String,
    pub kind: ProgressKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    pub received: u64,
    pub total: Option<u64>,
    pub state: ProgressState,
}

/// Stable scope identity for one download target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgressScope {
    kind: ProgressKind,
    client: Option<String>,
    language: Option<String>,
}

fn client_key(client: Client) -> &'static str {
    match client {
        Client::Wargaming => "wargaming",
        Client::Lesta => "lesta",
    }
}

impl ProgressScope {
    /// One game text language on one client.
    pub fn game_text(client: Client, language: GameLanguage) -> Self {
        Self {
            kind: ProgressKind::GameText,
            client: Some(client_key(client).to_owned()),
            language: Some(language.tag().to_owned()),
        }
    }

    /// One ship name catalog on one client.
    pub fn catalog(client: Client) -> Self {
        Self {
            kind: ProgressKind::Catalog,
            client: Some(client_key(client).to_owned()),
            language: None,
        }
    }

    /// The single confirmed application update.
    pub fn app_update() -> Self {
        Self {
            kind: ProgressKind::AppUpdate,
            client: None,
            language: None,
        }
    }

    /// Distinct string sent in every event of this scope.
    pub fn id(&self) -> String {
        let base = match self.kind {
            ProgressKind::GameText => "game-text",
            ProgressKind::Catalog => "catalog",
            ProgressKind::AppUpdate => "update",
        };
        let mut scope = base.to_owned();
        if let Some(client) = &self.client {
            scope.push(':');
            scope.push_str(client);
        }
        if let Some(language) = &self.language {
            scope.push(':');
            scope.push_str(language);
        }
        scope
    }
}

type ProgressCallback = Arc<dyn Fn(TransferProgress) + Send + Sync>;

/// Destination for progress events. The Tauri channel adapter and tests share
/// this small callback wrapper.
#[derive(Clone)]
pub struct ProgressSink {
    callback: ProgressCallback,
}

impl ProgressSink {
    /// Creates a sink from any thread-safe callback.
    pub fn new<F>(callback: F) -> Self
    where
        F: Fn(TransferProgress) + Send + Sync + 'static,
    {
        Self {
            callback: Arc::new(callback),
        }
    }

    fn emit(&self, event: TransferProgress) {
        (self.callback)(event);
    }
}

/// Builds the sink for a Tauri command channel.
pub fn sink_from_channel(channel: Channel<TransferProgress>) -> ProgressSink {
    ProgressSink::new(move |event| {
        let _ = channel.send(event);
    })
}

/// Accumulates actual received bytes for one scope and emits throttled events.
pub struct ProgressTracker {
    scope_id: String,
    kind: ProgressKind,
    client: Option<String>,
    language: Option<String>,
    sink: ProgressSink,
    total: Option<u64>,
    received: u64,
    last_emit: Instant,
    first_chunk: bool,
    finished: bool,
}

impl ProgressTracker {
    /// Starts a transfer. The initial running event is always emitted.
    pub fn new(
        scope: &ProgressScope,
        sink: &ProgressSink,
        total: Option<u64>,
        now: Instant,
    ) -> Self {
        let tracker = Self {
            scope_id: scope.id(),
            kind: scope.kind,
            client: scope.client.clone(),
            language: scope.language.clone(),
            sink: sink.clone(),
            total,
            received: 0,
            last_emit: now,
            first_chunk: true,
            finished: false,
        };
        tracker.emit(ProgressState::Running);
        tracker
    }

    /// Updates a total learned later (for example from the updater callback).
    pub fn set_total(&mut self, total: Option<u64>, now: Instant) {
        if self.finished || self.total == total {
            return;
        }
        self.total = total;
        self.last_emit = now;
        self.emit(ProgressState::Running);
    }

    /// Records a chunk that was actually received and throttles the next event.
    pub fn advance(&mut self, now: Instant, delta: u64) {
        if self.finished {
            return;
        }
        self.received = self.received.saturating_add(delta);
        let reached_total = self
            .total
            .is_some_and(|total| total > 0 && self.received >= total);
        if self.first_chunk
            || reached_total
            || now.saturating_duration_since(self.last_emit) >= MIN_EMIT_INTERVAL
        {
            self.first_chunk = false;
            self.last_emit = now;
            self.emit(ProgressState::Running);
        }
    }

    /// Marks a successful end. Later calls are ignored.
    pub fn complete(&mut self, _now: Instant) {
        if self.finished {
            return;
        }
        self.finished = true;
        self.emit(ProgressState::Completed);
    }

    /// Marks a failed end. Later calls are ignored.
    pub fn fail(&mut self, _now: Instant) {
        if self.finished {
            return;
        }
        self.finished = true;
        self.emit(ProgressState::Failed);
    }

    fn emit(&self, state: ProgressState) {
        self.sink.emit(TransferProgress {
            scope: self.scope_id.clone(),
            kind: self.kind,
            client: self.client.clone(),
            language: self.language.clone(),
            received: self.received,
            total: self.total,
            state,
        });
    }
}

impl Drop for ProgressTracker {
    fn drop(&mut self) {
        if !self.finished {
            self.finished = true;
            self.emit(ProgressState::Failed);
        }
    }
}

/// Adapts the updater's chunk callbacks into a throttled progress tracker.
pub struct ChunkProgress {
    scope: ProgressScope,
    sink: ProgressSink,
    tracker: Option<ProgressTracker>,
}

impl ChunkProgress {
    pub fn new(scope: ProgressScope, sink: ProgressSink) -> Self {
        Self {
            scope,
            sink,
            tracker: None,
        }
    }

    /// Accumulates one updater chunk and learns the optional total.
    pub fn chunk(&mut self, now: Instant, delta: usize, total: Option<u64>) {
        if let Some(tracker) = self.tracker.as_mut() {
            if total.is_some() {
                tracker.set_total(total, now);
            }
            tracker.advance(now, delta as u64);
        } else {
            let mut tracker = ProgressTracker::new(&self.scope, &self.sink, total, now);
            tracker.advance(now, delta as u64);
            self.tracker = Some(tracker);
        }
    }

    pub fn finish(&mut self, now: Instant) {
        if let Some(tracker) = self.tracker.as_mut() {
            tracker.complete(now);
        }
    }

    pub fn fail(&mut self, now: Instant) {
        if let Some(tracker) = self.tracker.as_mut() {
            tracker.fail(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn collect() -> (ProgressSink, Arc<Mutex<Vec<TransferProgress>>>) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink_events = Arc::clone(&events);
        let sink = ProgressSink::new(move |event| {
            sink_events.lock().expect("events").push(event);
        });
        (sink, events)
    }

    fn snapshot(events: &Arc<Mutex<Vec<TransferProgress>>>) -> Vec<TransferProgress> {
        events.lock().expect("events").clone()
    }

    #[test]
    fn known_total_progress_is_throttled_and_completed() {
        let (sink, events) = collect();
        let scope = ProgressScope::game_text(Client::Wargaming, GameLanguage::En);
        let base = Instant::now();
        let mut tracker = ProgressTracker::new(&scope, &sink, Some(100), base);
        assert_eq!(
            snapshot(&events),
            vec![TransferProgress {
                scope: "game-text:wargaming:en".to_owned(),
                kind: ProgressKind::GameText,
                client: Some("wargaming".to_owned()),
                language: Some("en".to_owned()),
                received: 0,
                total: Some(100),
                state: ProgressState::Running,
            }]
        );

        tracker.advance(base, 10);
        assert_eq!(
            snapshot(&events).last().expect("first chunk").received,
            10,
            "the first actual chunk is reported immediately"
        );
        let after_first = snapshot(&events).len();
        tracker.advance(base + Duration::from_millis(10), 10);
        assert_eq!(
            snapshot(&events).len(),
            after_first,
            "chunks inside the throttle window are coalesced"
        );
        tracker.advance(base + Duration::from_millis(150), 10);
        assert_eq!(snapshot(&events).last().expect("throttled").received, 30);
        tracker.advance(base + Duration::from_millis(160), 70);
        assert_eq!(
            snapshot(&events).last().expect("complete total").received,
            100
        );
        tracker.complete(base + Duration::from_millis(170));
        let events = snapshot(&events);
        let last = events.last().expect("completion");
        assert_eq!(last.state, ProgressState::Completed);
        assert_eq!(last.received, 100);
        assert_eq!(last.total, Some(100));
    }

    #[test]
    fn unknown_total_is_indeterminate_and_cleans_up_on_drop_or_error() {
        let (sink, events) = collect();
        let scope = ProgressScope::app_update();
        let base = Instant::now();
        {
            let mut tracker = ProgressTracker::new(&scope, &sink, None, base);
            tracker.advance(base, 42);
        }
        let events = snapshot(&events);
        assert!(events.iter().all(|event| event.total.is_none()));
        assert_eq!(events.last().expect("drop").state, ProgressState::Failed);
        assert_eq!(
            events.last().expect("drop").received,
            42,
            "the failed event keeps the real byte count"
        );

        let (sink, events) = collect();
        let mut tracker = ProgressTracker::new(&scope, &sink, None, base);
        tracker.advance(base, 7);
        tracker.fail(base);
        tracker.fail(base);
        tracker.complete(base);
        let events = snapshot(&events);
        assert_eq!(
            events
                .iter()
                .filter(|event| event.state == ProgressState::Failed)
                .count(),
            1
        );
        assert_eq!(
            events
                .iter()
                .filter(|event| event.state == ProgressState::Completed)
                .count(),
            0
        );
    }

    #[test]
    fn completion_is_sent_once_and_ignores_later_events() {
        let (sink, events) = collect();
        let scope = ProgressScope::catalog(Client::Lesta);
        let base = Instant::now();
        let mut tracker = ProgressTracker::new(&scope, &sink, Some(50), base);
        tracker.advance(base, 25);
        tracker.complete(base);
        tracker.advance(base, 25);
        tracker.fail(base);
        let events = snapshot(&events);
        assert_eq!(
            events
                .iter()
                .filter(|event| event.state == ProgressState::Completed)
                .count(),
            1
        );
        assert!(events
            .iter()
            .all(|event| event.state != ProgressState::Failed));
    }

    #[test]
    fn distinct_scopes_never_share_an_identity() {
        let scopes = [
            ProgressScope::game_text(Client::Wargaming, GameLanguage::ZhCn),
            ProgressScope::game_text(Client::Lesta, GameLanguage::ZhCn),
            ProgressScope::game_text(Client::Lesta, GameLanguage::En),
            ProgressScope::catalog(Client::Wargaming),
            ProgressScope::catalog(Client::Lesta),
            ProgressScope::app_update(),
        ];
        let ids: Vec<String> = scopes.iter().map(ProgressScope::id).collect();
        assert_eq!(
            ids,
            vec![
                "game-text:wargaming:zh-CN",
                "game-text:lesta:zh-CN",
                "game-text:lesta:en",
                "catalog:wargaming",
                "catalog:lesta",
                "update",
            ]
        );
        let unique: std::collections::HashSet<&String> = ids.iter().collect();
        assert_eq!(unique.len(), ids.len());
    }

    #[test]
    fn updater_chunks_accumulate_deltas_with_known_and_unknown_totals() {
        let (sink, events) = collect();
        let base = Instant::now();
        let mut progress = ChunkProgress::new(ProgressScope::app_update(), sink);
        progress.chunk(base, 40, Some(100));
        progress.chunk(base + Duration::from_millis(200), 60, Some(100));
        progress.finish(base + Duration::from_millis(210));
        let events = snapshot(&events);
        assert_eq!(events.first().expect("start").total, Some(100));
        assert!(events.iter().any(|event| event.received == 40));
        let last = events.last().expect("finish");
        assert_eq!(last.state, ProgressState::Completed);
        assert_eq!(last.received, 100);
        assert_eq!(last.total, Some(100));

        let (sink, events) = collect();
        let mut progress = ChunkProgress::new(ProgressScope::app_update(), sink);
        progress.chunk(base, 30, None);
        progress.fail(base);
        let events = snapshot(&events);
        assert!(events.iter().all(|event| event.total.is_none()));
        assert_eq!(events.last().expect("failed").state, ProgressState::Failed);
        assert_eq!(events.last().expect("failed").received, 30);
    }
}
