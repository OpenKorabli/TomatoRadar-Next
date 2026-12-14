//! Player statistics client for TomatoRadar.
//!
//! The crate talks to the public Vortex API used by the legacy TomatoRadar
//! application. It performs an exact nickname search only when no numeric
//! account id is available, then reads account and per-ship PvP statistics.
//!
//! No application id or other credential is bundled. Requests are bounded by
//! a concurrency limit and a small in-memory cache.
//!
//! ```no_run
//! # async fn example() -> Result<(), tomato_stats::StatsError> {
//! use tomato_stats::{Region, StatsService};
//!
//! let service = StatsService::new()?;
//! let stats = service
//!     .fetch(Region::Asia, "玩家昵称", None, Some("3542328112"))
//!     .await?;
//! println!("{} battles", stats.battles);
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]

mod region;
mod service;
mod stats;
mod vortex;

pub use region::Region;
pub use service::StatsService;
pub use stats::{ProfileStatus, Stats, StatsError};
pub use vortex::{account_url, encode_name, search_url, ship_url};
