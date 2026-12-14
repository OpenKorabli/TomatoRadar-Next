use tomato_stats::{
    account_url, search_url, ship_url, ProfileStatus, Region, StatsError, StatsService,
};

const ASIA_NAME: &str = "试作舰长";
const ASIA_ID: &str = "10000001";
const ASIA_SHIP: &str = "3542328112";

const RU_NAME: &str = "Адмирал";
const RU_ID: &str = "20000002";
const RU_SHIP: &str = "3761090384";

fn fixtures(entries: Vec<(String, &str)>) -> StatsService {
    StatsService::fixture(
        entries
            .into_iter()
            .map(|(url, body)| (url, body.to_owned())),
    )
}

fn asia_service() -> StatsService {
    fixtures(vec![
        (
            search_url(Region::Asia, ASIA_NAME),
            include_str!("fixtures/search_asia.json"),
        ),
        (
            account_url(Region::Asia, ASIA_ID),
            include_str!("fixtures/account_asia.json"),
        ),
        (
            ship_url(Region::Asia, ASIA_ID, ASIA_SHIP),
            include_str!("fixtures/ship_asia.json"),
        ),
    ])
}

fn ru_service() -> StatsService {
    fixtures(vec![
        (
            search_url(Region::Ru, RU_NAME),
            include_str!("fixtures/search_ru.json"),
        ),
        (
            account_url(Region::Ru, RU_ID),
            include_str!("fixtures/account_ru.json"),
        ),
        (
            ship_url(Region::Ru, RU_ID, RU_SHIP),
            include_str!("fixtures/ship_ru.json"),
        ),
    ])
}

fn assert_close(actual: Option<f64>, expected: f64) {
    let actual = actual.expect("expected a rate");
    assert!(
        (actual - expected).abs() < 1e-9,
        "expected {expected}, got {actual}"
    );
}

#[tokio::test]
async fn asia_profile_uses_exact_search_and_ship_endpoints() {
    let service = asia_service();
    let stats = service
        .fetch(Region::Asia, ASIA_NAME, None, Some(ASIA_SHIP))
        .await
        .expect("fixture chain succeeds");

    assert_eq!(stats.battles, 120);
    assert_close(stats.win_rate, 55.0);
    assert_close(stats.avg_damage, 52_000.0);
    assert_eq!(stats.ship_battles, Some(10));
    assert_close(stats.ship_win_rate, 70.0);
    assert_close(stats.ship_avg_damage, 62_000.0);
    assert_eq!(stats.account_id.as_deref(), Some(ASIA_ID));
    assert_eq!(stats.status, ProfileStatus::Ok);
    assert_eq!(service.request_count(), 3);
}

#[tokio::test]
async fn ru_profile_uses_the_korabli_family() {
    let service = ru_service();
    let stats = service
        .fetch(Region::Ru, RU_NAME, None, Some(RU_SHIP))
        .await
        .expect("fixture chain succeeds");

    assert_eq!(stats.battles, 500);
    assert_close(stats.win_rate, 55.0);
    assert_close(stats.avg_damage, 60_000.0);
    assert_eq!(stats.ship_battles, Some(50));
    assert_close(stats.ship_win_rate, 60.0);
    assert_close(stats.ship_avg_damage, 90_000.0);
    assert_eq!(stats.account_id.as_deref(), Some(RU_ID));
    assert_eq!(service.request_count(), 3);
}

#[tokio::test]
async fn known_numeric_account_id_skips_the_search() {
    let service = asia_service();
    let stats = service
        .fetch(Region::Asia, ASIA_NAME, Some(ASIA_ID), Some(ASIA_SHIP))
        .await
        .expect("fixture chain succeeds");

    assert_eq!(stats.battles, 120);
    assert_eq!(stats.account_id.as_deref(), Some(ASIA_ID));
    assert_eq!(service.request_count(), 2);
}

#[tokio::test]
async fn cached_lookups_reuse_the_same_response() {
    let service = asia_service();
    let first = service
        .fetch(Region::Asia, ASIA_NAME, Some(ASIA_ID), None)
        .await
        .expect("fixture chain succeeds");
    let second = service
        .fetch(Region::Asia, ASIA_NAME, Some(ASIA_ID), None)
        .await
        .expect("cached lookup succeeds");

    assert_eq!(first, second);
    assert_eq!(second.account_id.as_deref(), Some(ASIA_ID));
    assert_eq!(service.request_count(), 1);
}

#[tokio::test]
async fn cached_lookups_keep_the_resolved_id_for_a_name_only_replay() {
    let service = asia_service();
    let first = service
        .fetch(Region::Asia, ASIA_NAME, None, Some(ASIA_SHIP))
        .await
        .expect("fixture chain succeeds");
    let second = service
        .fetch(Region::Asia, ASIA_NAME, None, Some(ASIA_SHIP))
        .await
        .expect("cached lookup succeeds");

    assert_eq!(first.account_id.as_deref(), Some(ASIA_ID));
    assert_eq!(second.account_id.as_deref(), Some(ASIA_ID));
    assert_eq!(service.request_count(), 3);
}

#[tokio::test]
async fn long_numeric_ids_keep_every_digit() {
    const LONG_ID: &str = "1234567890123456789";
    let service = fixtures(vec![(
        account_url(Region::Asia, LONG_ID),
        include_str!("fixtures/account_asia.json"),
    )]);
    let stats = service
        .fetch(Region::Asia, "长号玩家", Some(LONG_ID), None)
        .await
        .expect("long id is still a valid decimal id");

    assert_eq!(stats.account_id.as_deref(), Some(LONG_ID));
}

#[tokio::test]
async fn hidden_profile_is_reported_and_skips_ship_lookup() {
    let service = fixtures(vec![(
        account_url(Region::Asia, "30000003"),
        include_str!("fixtures/account_hidden.json"),
    )]);
    let stats = service
        .fetch(Region::Asia, "隐藏玩家", Some("30000003"), Some(ASIA_SHIP))
        .await
        .expect("hidden profile is not an error");

    assert_eq!(stats.status, ProfileStatus::Hidden);
    assert_eq!(stats.battles, 0);
    assert_eq!(stats.win_rate, None);
    assert_eq!(stats.avg_damage, None);
    assert_eq!(stats.ship_battles, None);
    assert_eq!(stats.account_id.as_deref(), Some("30000003"));
    assert_eq!(service.request_count(), 1);
}

#[tokio::test]
async fn zero_denominators_are_null_not_zero_percent() {
    let service = fixtures(vec![
        (
            account_url(Region::Asia, "40000004"),
            include_str!("fixtures/account_zero.json"),
        ),
        (
            ship_url(Region::Asia, "40000004", ASIA_SHIP),
            include_str!("fixtures/ship_zero.json"),
        ),
    ]);
    let stats = service
        .fetch(Region::Asia, "新玩家", Some("40000004"), Some(ASIA_SHIP))
        .await
        .expect("zero battles is valid data");

    assert_eq!(stats.status, ProfileStatus::Ok);
    assert_eq!(stats.battles, 0);
    assert_eq!(stats.win_rate, None);
    assert_eq!(stats.avg_damage, None);
    assert_eq!(stats.ship_battles, Some(0));
    assert_eq!(stats.ship_win_rate, None);
    assert_eq!(stats.ship_avg_damage, None);
    assert_eq!(stats.account_id.as_deref(), Some("40000004"));
}

#[tokio::test]
async fn unavailable_statistics_are_reported_separately() {
    let service = fixtures(vec![(
        account_url(Region::Asia, "50000005"),
        include_str!("fixtures/account_unavailable.json"),
    )]);
    let stats = service
        .fetch(Region::Asia, "无数据玩家", Some("50000005"), None)
        .await
        .expect("empty statistics is not an error");

    assert_eq!(stats.status, ProfileStatus::Unavailable);
    assert_eq!(stats.battles, 0);
    assert_eq!(stats.win_rate, None);
    assert_eq!(stats.account_id.as_deref(), Some("50000005"));
}

#[tokio::test]
async fn missing_account_entry_is_unavailable() {
    let service = fixtures(vec![(
        account_url(Region::Asia, "60000006"),
        include_str!("fixtures/account_missing.json"),
    )]);
    let stats = service
        .fetch(Region::Asia, "未知玩家", Some("60000006"), None)
        .await
        .expect("missing entry is not a transport error");

    assert_eq!(stats.status, ProfileStatus::Unavailable);
    assert_eq!(stats.account_id.as_deref(), Some("60000006"));
}

#[tokio::test]
async fn exact_nickname_is_required() {
    let service = fixtures(vec![(
        search_url(Region::Asia, "试作"),
        include_str!("fixtures/search_asia.json"),
    )]);
    let error = service
        .fetch(Region::Asia, "试作", None, None)
        .await
        .expect_err("partial nickname must not match");
    assert!(matches!(error, StatsError::PlayerNotFound(name) if name == "试作"));
}

#[tokio::test]
async fn empty_search_reports_a_missing_player() {
    let service = fixtures(vec![(
        search_url(Region::Asia, "不存在"),
        include_str!("fixtures/search_empty.json"),
    )]);
    let error = service
        .fetch(Region::Asia, "不存在", None, None)
        .await
        .expect_err("empty search is a missing player");
    assert!(matches!(error, StatsError::PlayerNotFound(_)));
}

#[tokio::test]
async fn api_and_transport_failures_are_errors() {
    let service = fixtures(vec![(
        account_url(Region::Asia, "70000007"),
        include_str!("fixtures/error.json"),
    )]);
    let error = service
        .fetch(Region::Asia, "限流玩家", Some("70000007"), None)
        .await
        .expect_err("API error must fail");
    assert!(matches!(error, StatsError::Api(message) if message == "请求频率过高"));

    let service = fixtures(vec![(
        account_url(Region::Asia, "80000008"),
        include_str!("fixtures/malformed.json"),
    )]);
    let error = service
        .fetch(Region::Asia, "坏数据", Some("80000008"), None)
        .await
        .expect_err("malformed JSON must fail");
    assert!(matches!(error, StatsError::Decode(_)));
}

#[tokio::test]
async fn invalid_ids_are_rejected_before_any_request() {
    let service = fixtures(Vec::new());
    let error = service
        .fetch(Region::Asia, ASIA_NAME, Some("12a"), None)
        .await
        .expect_err("non-numeric account id is invalid");
    assert!(matches!(error, StatsError::InvalidAccountId));

    let error = service
        .fetch(Region::Asia, ASIA_NAME, Some(ASIA_ID), Some("../1"))
        .await
        .expect_err("non-numeric ship id is invalid");
    assert!(matches!(error, StatsError::InvalidShipId));
    assert_eq!(service.request_count(), 0);
}
