use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::sync::Semaphore;

use crate::stats::{average_damage, win_rate_percent};
use crate::vortex::{self, AccountRecord, ShipRecord};
use crate::{ProfileStatus, Region, Stats, StatsError};

const MAX_CONCURRENCY: usize = 4;
const CACHE_CAPACITY: usize = 256;
const CACHE_TTL: Duration = Duration::from_secs(300);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(12);

/// Client for public player statistics.
///
/// The service is cheap to clone and shares its concurrency limit and cache
/// between clones. It never logs or uploads player data.
#[derive(Clone)]
pub struct StatsService {
    inner: Arc<Inner>,
}

struct Inner {
    backend: Backend,
    permits: Semaphore,
    cache: Mutex<HashMap<CacheKey, CacheEntry>>,
    requests: AtomicUsize,
}

enum Backend {
    Http(reqwest::Client),
    Fixtures(HashMap<String, String>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CacheKey {
    region: Region,
    name: String,
    account_id: Option<String>,
    ship_id: Option<String>,
}

struct CacheEntry {
    stats: Stats,
    stored: Instant,
}

impl StatsService {
    /// Creates a service backed by the real public API.
    ///
    /// # Errors
    ///
    /// Returns an error when the HTTP client cannot be created.
    pub fn new() -> Result<Self, StatsError> {
        let client = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .user_agent(concat!("TomatoRadar/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|error| StatsError::Network(error.to_string()))?;
        Ok(Self {
            inner: Arc::new(Inner {
                backend: Backend::Http(client),
                permits: Semaphore::new(MAX_CONCURRENCY),
                cache: Mutex::new(HashMap::new()),
                requests: AtomicUsize::new(0),
            }),
        })
    }

    /// Creates a service that answers from an offline URL-to-JSON fixture map.
    ///
    /// This constructor exists for tests and local diagnostics. Unknown URLs
    /// fail with [`StatsError::Network`].
    pub fn fixture<I>(responses: I) -> Self
    where
        I: IntoIterator<Item = (String, String)>,
    {
        Self {
            inner: Arc::new(Inner {
                backend: Backend::Fixtures(responses.into_iter().collect()),
                permits: Semaphore::new(MAX_CONCURRENCY),
                cache: Mutex::new(HashMap::new()),
                requests: AtomicUsize::new(0),
            }),
        }
    }

    /// Number of backend requests issued so far, including cache misses.
    pub fn request_count(&self) -> usize {
        self.inner.requests.load(Ordering::Relaxed)
    }

    /// Fetches account and optional ship PvP statistics.
    ///
    /// When `account_id` is a valid numeric id it is used directly; otherwise
    /// the nickname is searched exactly. `ship_id` is optional and must be
    /// numeric when provided.
    ///
    /// # Errors
    ///
    /// Returns [`StatsError`] for invalid ids, missing players, transport
    /// failures, API errors, and malformed responses.
    pub async fn fetch(
        &self,
        region: Region,
        name: &str,
        account_id: Option<&str>,
        ship_id: Option<&str>,
    ) -> Result<Stats, StatsError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(StatsError::PlayerNotFound(String::new()));
        }
        let account_id = match account_id {
            Some(value) if vortex::valid_numeric_id(value) => Some(value.to_owned()),
            Some(_) => return Err(StatsError::InvalidAccountId),
            None => None,
        };
        let ship_id = match ship_id {
            Some(value) if vortex::valid_numeric_id(value) => Some(value.to_owned()),
            Some(_) => return Err(StatsError::InvalidShipId),
            None => None,
        };
        let key = CacheKey {
            region,
            name: name.to_owned(),
            account_id: account_id.clone(),
            ship_id: ship_id.clone(),
        };
        if let Some(stats) = self.cached(&key) {
            return Ok(stats);
        }

        let _permit = self
            .inner
            .permits
            .acquire()
            .await
            .expect("statistics queue is never closed");
        if let Some(stats) = self.cached(&key) {
            return Ok(stats);
        }

        let resolved = match account_id {
            Some(id) => id,
            None => self.search(region, name).await?,
        };
        let account = self.account(region, &resolved).await?;
        let stats = self
            .combine(region, &resolved, &account, ship_id.as_deref())
            .await?;
        self.store(key, &stats);
        Ok(stats)
    }

    async fn search(&self, region: Region, name: &str) -> Result<String, StatsError> {
        let document = self.get_json(&vortex::search_url(region, name)).await?;
        match vortex::exact_account_id(&document, name)? {
            Some(id) if vortex::valid_numeric_id(&id) => Ok(id),
            _ => Err(StatsError::PlayerNotFound(name.to_owned())),
        }
    }

    async fn account(&self, region: Region, account_id: &str) -> Result<AccountRecord, StatsError> {
        let document = self
            .get_json(&vortex::account_url(region, account_id))
            .await?;
        vortex::parse_account(&document, account_id)
    }

    async fn ship(
        &self,
        region: Region,
        account_id: &str,
        ship_id: &str,
    ) -> Result<Option<ShipRecord>, StatsError> {
        let document = self
            .get_json(&vortex::ship_url(region, account_id, ship_id))
            .await?;
        vortex::parse_ship(&document, account_id, ship_id)
    }

    async fn combine(
        &self,
        region: Region,
        account_id: &str,
        account: &AccountRecord,
        ship_id: Option<&str>,
    ) -> Result<Stats, StatsError> {
        if account.hidden {
            return Ok(Stats::empty(ProfileStatus::Hidden, account_id.to_owned()));
        }
        if !account.has_pvp {
            return Ok(Stats::empty(
                ProfileStatus::Unavailable,
                account_id.to_owned(),
            ));
        }
        let Some(battles) = account.battles else {
            return Ok(Stats::empty(
                ProfileStatus::Unavailable,
                account_id.to_owned(),
            ));
        };
        let mut stats = Stats {
            battles,
            win_rate: account
                .wins
                .and_then(|wins| win_rate_percent(wins, battles)),
            avg_damage: account
                .damage
                .and_then(|damage| average_damage(damage, battles)),
            ship_battles: None,
            ship_win_rate: None,
            ship_avg_damage: None,
            account_id: Some(account_id.to_owned()),
            status: ProfileStatus::Ok,
        };
        if let Some(ship_id) = ship_id {
            if let Some(ship) = self.ship(region, account_id, ship_id).await? {
                stats.ship_battles = ship.battles;
                stats.ship_win_rate = ship
                    .wins
                    .zip(ship.battles)
                    .and_then(|(wins, battles)| win_rate_percent(wins, battles));
                stats.ship_avg_damage = ship
                    .damage
                    .zip(ship.battles)
                    .and_then(|(damage, battles)| average_damage(damage, battles));
            }
        }
        Ok(stats)
    }

    async fn get_json(&self, url: &str) -> Result<Value, StatsError> {
        self.inner.requests.fetch_add(1, Ordering::Relaxed);
        let body = match &self.inner.backend {
            Backend::Http(client) => {
                let response = client.get(url).send().await.map_err(|error| {
                    if error.is_timeout() {
                        StatsError::Timeout
                    } else {
                        StatsError::Network(error.to_string())
                    }
                })?;
                let status = response.status();
                if !status.is_success() {
                    return Err(StatsError::Api(format!("HTTP {status}")));
                }
                response
                    .text()
                    .await
                    .map_err(|error| StatsError::Network(error.to_string()))?
            }
            Backend::Fixtures(responses) => responses
                .get(url)
                .cloned()
                .ok_or_else(|| StatsError::Network(format!("未配置的离线响应：{url}")))?,
        };
        serde_json::from_str(&body).map_err(|error| StatsError::Decode(error.to_string()))
    }

    fn cached(&self, key: &CacheKey) -> Option<Stats> {
        let mut cache = self.lock_cache();
        let entry = cache.get(key)?;
        if entry.stored.elapsed() > CACHE_TTL {
            cache.remove(key);
            return None;
        }
        Some(entry.stats.clone())
    }

    fn store(&self, key: CacheKey, stats: &Stats) {
        let mut cache = self.lock_cache();
        if cache.len() >= CACHE_CAPACITY {
            cache.retain(|_, entry| entry.stored.elapsed() <= CACHE_TTL);
            if cache.len() >= CACHE_CAPACITY {
                if let Some(oldest) = cache
                    .iter()
                    .min_by_key(|(_, entry)| entry.stored)
                    .map(|(key, _)| key.clone())
                {
                    cache.remove(&oldest);
                }
            }
        }
        cache.insert(
            key,
            CacheEntry {
                stats: stats.clone(),
                stored: Instant::now(),
            },
        );
    }

    fn lock_cache(&self) -> MutexGuard<'_, HashMap<CacheKey, CacheEntry>> {
        self.inner
            .cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}
