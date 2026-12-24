pub mod network;

use std::collections::hash_map::RandomState;
use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener as StdTcpListener};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tomato_replay::Client;
use tomato_stats::Region;

use crate::preferences::{normalize_lan_share_token, LAN_SHARE_PORT_DEFAULT, LAN_SHARE_PORT_MIN};
use crate::profile_links::{profile_url, ProfileSite};
use network::{detect_lan_addresses, LanAddress};

const COMPANION_HTML: &str = include_str!("companion.html");
const UNAUTHORIZED_HTML: &str = "<!DOCTYPE html><html><head><meta charset=\"utf-8\"/><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"/><title>Tomato Radar</title></head><body style=\"background:#191c1e;color:#f2f2f0;font-family:'Segoe UI',sans-serif;padding:24px;\"><h2 style=\"font-weight:300;\">Tomato Radar</h2><p>This link is invalid or expired. Please scan the desktop QR code again.</p></body></html>";

const MAX_REQUEST_BYTES: usize = 8192;
const REQUEST_READ_TIMEOUT: Duration = Duration::from_secs(5);
const CLIENT_ACTIVE_WINDOW: Duration = Duration::from_secs(60);
const MAX_WAIT_SECONDS: u64 = 25;
const FALLBACK_PORT_SPAN: u16 = 20;

static TOKEN_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LanShareStatus {
    pub running: bool,
    pub enabled: bool,
    pub preferred_port: u16,
    pub bound_port: Option<u16>,
    pub token: Option<String>,
    pub addresses: Vec<LanAddress>,
    pub active_clients: usize,
    pub last_access_ms: Option<u64>,
    pub error: Option<String>,
}

struct ServerRuntime {
    enabled: bool,
    preferred_port: u16,
    bound_port: Option<u16>,
    running: bool,
    error: Option<String>,
    shutdown: Option<watch::Sender<bool>>,
}

impl Default for ServerRuntime {
    fn default() -> Self {
        Self {
            enabled: false,
            preferred_port: LAN_SHARE_PORT_DEFAULT,
            bound_port: None,
            running: false,
            error: None,
            shutdown: None,
        }
    }
}

pub struct LanShareManager {
    runtime: Mutex<ServerRuntime>,
    token: Arc<RwLock<String>>,
    snapshot_tx: watch::Sender<(u64, Option<Arc<String>>)>,
    clients: Arc<Mutex<HashMap<IpAddr, Instant>>>,
    last_access_ms: Arc<AtomicU64>,
    revision: AtomicU64,
}

impl Default for LanShareManager {
    fn default() -> Self {
        Self::new()
    }
}

impl LanShareManager {
    pub fn new() -> Self {
        let (snapshot_tx, _) = watch::channel((0, None));
        Self {
            runtime: Mutex::new(ServerRuntime::default()),
            token: Arc::new(RwLock::new(generate_token())),
            snapshot_tx,
            clients: Arc::new(Mutex::new(HashMap::new())),
            last_access_ms: Arc::new(AtomicU64::new(0)),
            revision: AtomicU64::new(0),
        }
    }

    pub fn configure(
        &self,
        enabled: bool,
        preferred_port: u16,
        token: Option<String>,
    ) -> Result<LanShareStatus, String> {
        self.configure_with_host(
            IpAddr::V4(Ipv4Addr::UNSPECIFIED),
            enabled,
            preferred_port,
            token,
        )
    }

    pub(crate) fn configure_with_host(
        &self,
        bind_host: IpAddr,
        enabled: bool,
        preferred_port: u16,
        token: Option<String>,
    ) -> Result<LanShareStatus, String> {
        let normalized_port = if preferred_port >= LAN_SHARE_PORT_MIN {
            preferred_port
        } else {
            LAN_SHARE_PORT_DEFAULT
        };

        if let Some(valid_token) = normalize_lan_share_token(token.as_deref()) {
            let mut guard = self
                .token
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *guard = valid_token;
        }

        // Stop any running listener first so ports are freed cleanly before rebinding.
        {
            let mut rt = self
                .runtime
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(tx) = rt.shutdown.take() {
                let _ = tx.send(true);
            }
            rt.enabled = enabled;
            rt.preferred_port = normalized_port;
            rt.bound_port = None;
            rt.running = false;
            rt.error = None;
        }

        if !enabled {
            return Ok(self.status());
        }

        match bind_listener(bind_host, normalized_port) {
            Ok((listener, bound_port)) => {
                let (shutdown_tx, shutdown_rx) = watch::channel(false);
                {
                    let mut rt = self
                        .runtime
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    rt.bound_port = Some(bound_port);
                    rt.running = true;
                    rt.error = None;
                    rt.shutdown = Some(shutdown_tx);
                }

                let token = Arc::clone(&self.token);
                let snapshot_rx = self.snapshot_tx.subscribe();
                let clients = Arc::clone(&self.clients);
                let last_access_ms = Arc::clone(&self.last_access_ms);

                spawn_async(async move {
                    serve_listener(
                        listener,
                        shutdown_rx,
                        token,
                        snapshot_rx,
                        clients,
                        last_access_ms,
                    )
                    .await;
                });

                Ok(self.status())
            }
            Err(error) => {
                {
                    let mut rt = self
                        .runtime
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    rt.bound_port = None;
                    rt.running = false;
                    rt.error = Some(error);
                }
                Ok(self.status())
            }
        }
    }

    pub fn rotate_token(&self) -> Result<LanShareStatus, String> {
        let next = generate_token();
        {
            let mut guard = self
                .token
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *guard = next;
        }
        Ok(self.status())
    }

    pub fn update_snapshot(&self, snapshot_json: String) {
        let next_rev = self.revision.fetch_add(1, Ordering::AcqRel) + 1;
        let _ = self
            .snapshot_tx
            .send((next_rev, Some(Arc::new(snapshot_json))));
    }

    pub fn status(&self) -> LanShareStatus {
        let rt = self
            .runtime
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let token = self
            .token
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let now = Instant::now();
        let active_clients = {
            let mut map = self
                .clients
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            map.retain(|_, seen| now.saturating_duration_since(*seen) <= CLIENT_ACTIVE_WINDOW);
            map.len()
        };
        let last = self.last_access_ms.load(Ordering::Relaxed);
        LanShareStatus {
            running: rt.running,
            enabled: rt.enabled,
            preferred_port: rt.preferred_port,
            bound_port: rt.bound_port,
            token: Some(token),
            addresses: if rt.running {
                detect_lan_addresses()
            } else {
                Vec::new()
            },
            active_clients,
            last_access_ms: if last == 0 { None } else { Some(last) },
            error: rt.error.clone(),
        }
    }

    pub fn stop(&self) {
        let mut rt = self
            .runtime
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(tx) = rt.shutdown.take() {
            let _ = tx.send(true);
        }
        rt.running = false;
        rt.bound_port = None;
    }
}

fn spawn_async<F>(future: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(future);
    } else {
        tauri::async_runtime::spawn(future);
    }
}

fn bind_listener(host: IpAddr, preferred_port: u16) -> Result<(StdTcpListener, u16), String> {
    let mut last_err = None;
    let end_port = preferred_port.saturating_add(FALLBACK_PORT_SPAN);
    for port in preferred_port..=end_port {
        let addr = SocketAddr::new(host, port);
        match StdTcpListener::bind(addr) {
            Ok(listener) => {
                listener
                    .set_nonblocking(true)
                    .map_err(|error| error.to_string())?;
                let actual = listener.local_addr().map_err(|error| error.to_string())?;
                return Ok((listener, actual.port()));
            }
            Err(error) => {
                last_err = Some(error.to_string());
            }
        }
    }

    let ephemeral = SocketAddr::new(host, 0);
    match StdTcpListener::bind(ephemeral) {
        Ok(listener) => {
            listener
                .set_nonblocking(true)
                .map_err(|error| error.to_string())?;
            let actual = listener.local_addr().map_err(|error| error.to_string())?;
            Ok((listener, actual.port()))
        }
        Err(error) => Err(last_err.unwrap_or_else(|| error.to_string())),
    }
}

async fn serve_listener(
    std_listener: StdTcpListener,
    mut shutdown_rx: watch::Receiver<bool>,
    token: Arc<RwLock<String>>,
    snapshot_rx: watch::Receiver<(u64, Option<Arc<String>>)>,
    clients: Arc<Mutex<HashMap<IpAddr, Instant>>>,
    last_access_ms: Arc<AtomicU64>,
) {
    let Ok(listener) = TcpListener::from_std(std_listener) else {
        return;
    };

    loop {
        if *shutdown_rx.borrow() {
            break;
        }
        tokio::select! {
            accepted = listener.accept() => {
                let Ok((stream, peer)) = accepted else {
                    continue;
                };
                let token = Arc::clone(&token);
                let snapshot_rx = snapshot_rx.clone();
                let shutdown_conn = shutdown_rx.clone();
                let clients = Arc::clone(&clients);
                let last_access_ms = Arc::clone(&last_access_ms);
                spawn_async(async move {
                    let _ = handle_connection(
                        stream,
                        peer.ip(),
                        token,
                        snapshot_rx,
                        shutdown_conn,
                        clients,
                        last_access_ms,
                    )
                    .await;
                });
            }
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    break;
                }
            }
        }
    }
}

async fn handle_connection(
    mut stream: TcpStream,
    peer_ip: IpAddr,
    token: Arc<RwLock<String>>,
    mut snapshot_rx: watch::Receiver<(u64, Option<Arc<String>>)>,
    mut shutdown_rx: watch::Receiver<bool>,
    clients: Arc<Mutex<HashMap<IpAddr, Instant>>>,
    last_access_ms: Arc<AtomicU64>,
) -> std::io::Result<()> {
    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];

    let read_result = tokio::time::timeout(REQUEST_READ_TIMEOUT, async {
        loop {
            let n = stream.read(&mut chunk).await?;
            if n == 0 {
                break;
            }
            buffer.extend_from_slice(&chunk[..n]);
            if find_header_end(&buffer).is_some() || buffer.len() >= MAX_REQUEST_BYTES {
                break;
            }
        }
        std::io::Result::Ok(())
    })
    .await;

    if read_result.is_err() || buffer.is_empty() {
        return Ok(());
    }

    let request_text = String::from_utf8_lossy(&buffer);
    let Some(first_line) = request_text.lines().next() else {
        return write_response(
            &mut stream,
            "400 Bad Request",
            "text/plain; charset=utf-8",
            None,
            b"Bad Request",
            false,
        )
        .await;
    };

    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    let head_only = match method {
        "GET" => false,
        "HEAD" => true,
        _ => {
            return write_response_with_headers(
                &mut stream,
                "405 Method Not Allowed",
                "text/plain; charset=utf-8",
                &[("Allow", "GET, HEAD")],
                b"Method Not Allowed",
                false,
            )
            .await;
        }
    };

    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (target, ""),
    };

    if path == "/health" {
        return write_response(
            &mut stream,
            "200 OK",
            "application/json; charset=utf-8",
            None,
            br#"{"ok":true}"#,
            head_only,
        )
        .await;
    }

    let query_token = query_param(query, "t");
    let cookie_token = extract_cookie_token(&request_text);
    let active_token = token
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();

    let authorized = query_token
        .as_deref()
        .is_some_and(|candidate| constant_time_eq(candidate.as_bytes(), active_token.as_bytes()))
        || cookie_token.as_deref().is_some_and(|candidate| {
            constant_time_eq(candidate.as_bytes(), active_token.as_bytes())
        });

    match path {
        "/" => {
            if !authorized {
                return write_response(
                    &mut stream,
                    "401 Unauthorized",
                    "text/html; charset=utf-8",
                    None,
                    UNAUTHORIZED_HTML.as_bytes(),
                    head_only,
                )
                .await;
            }
            record_client_access(&clients, &last_access_ms, peer_ip);
            let cookie = format!("tr_token={active_token}; Path=/; HttpOnly; SameSite=Lax");
            write_response(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                Some(&cookie),
                COMPANION_HTML.as_bytes(),
                head_only,
            )
            .await
        }
        "/api/state" => {
            if !authorized {
                return write_response(
                    &mut stream,
                    "401 Unauthorized",
                    "application/json; charset=utf-8",
                    None,
                    br#"{"error":"unauthorized"}"#,
                    head_only,
                )
                .await;
            }
            record_client_access(&clients, &last_access_ms, peer_ip);

            let since = query_param(query, "since").and_then(|v| v.parse::<u64>().ok());
            let wait_secs = if head_only {
                0
            } else {
                query_param(query, "wait")
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(0)
                    .min(MAX_WAIT_SECONDS)
            };

            let (cur_rev, cur_snap) = {
                let borrow = snapshot_rx.borrow_and_update();
                (borrow.0, borrow.1.clone())
            };

            let (final_rev, final_snap) = if since != Some(cur_rev) || wait_secs == 0 {
                (cur_rev, cur_snap)
            } else {
                let sleep = tokio::time::sleep(Duration::from_secs(wait_secs));
                tokio::pin!(sleep);
                loop {
                    tokio::select! {
                        changed = snapshot_rx.changed() => {
                            if changed.is_err() {
                                break (cur_rev, cur_snap);
                            }
                            let borrow = snapshot_rx.borrow_and_update();
                            if Some(borrow.0) != since {
                                break (borrow.0, borrow.1.clone());
                            }
                        }
                        _ = shutdown_rx.changed() => {
                            let borrow = snapshot_rx.borrow();
                            break (borrow.0, borrow.1.clone());
                        }
                        _ = &mut sleep => {
                            let borrow = snapshot_rx.borrow();
                            break (borrow.0, borrow.1.clone());
                        }
                    }
                }
            };

            let payload = match final_snap {
                Some(ref raw) => format!("{{\"rev\":{final_rev},\"snapshot\":{raw}}}"),
                None => format!("{{\"rev\":{final_rev},\"snapshot\":null}}"),
            };

            write_response(
                &mut stream,
                "200 OK",
                "application/json; charset=utf-8",
                None,
                payload.as_bytes(),
                head_only,
            )
            .await
        }
        "/profile" => {
            if !authorized {
                return write_response(
                    &mut stream,
                    "401 Unauthorized",
                    "text/html; charset=utf-8",
                    None,
                    UNAUTHORIZED_HTML.as_bytes(),
                    head_only,
                )
                .await;
            }
            let client = parse_client(query_param(query, "client").as_deref());
            let region = parse_region(query_param(query, "region").as_deref());
            let site = parse_profile_site(query_param(query, "site").as_deref());
            let account_id = query_param(query, "accountId").unwrap_or_default();
            let name = query_param(query, "name").unwrap_or_default();
            let resolved = match (client, region, site) {
                (Some(client), Some(region), Some(site)) => {
                    profile_url(client, region, site, &account_id, &name)
                        .ok()
                        .filter(|url| !url.contains('\r') && !url.contains('\n'))
                }
                _ => None,
            };
            let Some(url) = resolved else {
                return write_response(
                    &mut stream,
                    "400 Bad Request",
                    "text/plain; charset=utf-8",
                    None,
                    b"Invalid profile parameters",
                    head_only,
                )
                .await;
            };
            record_client_access(&clients, &last_access_ms, peer_ip);
            write_response_with_headers(
                &mut stream,
                "302 Found",
                "text/plain; charset=utf-8",
                &[
                    ("Location", url.as_str()),
                    ("Referrer-Policy", "no-referrer"),
                ],
                b"",
                head_only,
            )
            .await
        }
        _ => {
            write_response(
                &mut stream,
                "404 Not Found",
                "text/plain; charset=utf-8",
                None,
                b"Not Found",
                head_only,
            )
            .await
        }
    }
}

fn record_client_access(
    clients: &Arc<Mutex<HashMap<IpAddr, Instant>>>,
    last_access_ms: &Arc<AtomicU64>,
    peer_ip: IpAddr,
) {
    let now = Instant::now();
    {
        let mut guard = clients
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.retain(|_, seen| now.saturating_duration_since(*seen) <= CLIENT_ACTIVE_WINDOW);
        guard.insert(peer_ip, now);
    }
    let epoch_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    if epoch_ms > 0 {
        last_access_ms.store(epoch_ms, Ordering::Relaxed);
    }
}

async fn write_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    set_cookie: Option<&str>,
    body: &[u8],
    head_only: bool,
) -> std::io::Result<()> {
    let extra = match set_cookie {
        Some(cookie) => vec![("Set-Cookie", cookie)],
        None => Vec::new(),
    };
    write_response_with_headers(stream, status, content_type, &extra, body, head_only).await
}

async fn write_response_with_headers(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    extra_headers: &[(&str, &str)],
    body: &[u8],
    head_only: bool,
) -> std::io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store, no-cache, must-revalidate\r\n\
         Pragma: no-cache\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Connection: close\r\n",
        body.len()
    );
    for (name, value) in extra_headers {
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await?;
    if !head_only && !body.is_empty() {
        stream.write_all(body).await?;
    }
    stream.flush().await
}

fn parse_client(raw: Option<&str>) -> Option<Client> {
    match raw {
        Some("wargaming") => Some(Client::Wargaming),
        Some("lesta") => Some(Client::Lesta),
        _ => None,
    }
}

fn parse_region(raw: Option<&str>) -> Option<Region> {
    match raw {
        Some("asia") => Some(Region::Asia),
        Some("eu") => Some(Region::Eu),
        Some("na") => Some(Region::Na),
        Some("ru") => Some(Region::Ru),
        _ => None,
    }
}

fn parse_profile_site(raw: Option<&str>) -> Option<ProfileSite> {
    match raw {
        Some("official") => Some(ProfileSite::Official),
        Some("wowsNumbers") => Some(ProfileSite::WowsNumbers),
        Some("proships") => Some(ProfileSite::ProShips),
        Some("cryships") => Some(ProfileSite::CryShips),
        _ => None,
    }
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4)
        .position(|w| w == b"\r\n\r\n")
        .or_else(|| buf.windows(2).position(|w| w == b"\n\n"))
}

fn query_param(query: &str, name: &str) -> Option<String> {
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        if k == name {
            return Some(percent_decode(v));
        }
    }
    None
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((hi << 4) | lo);
                    i += 3;
                    continue;
                }
                out.push(b'%');
                i += 1;
            }
            other => {
                out.push(other);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn extract_cookie_token(request: &str) -> Option<String> {
    for line in request.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if !name.trim().eq_ignore_ascii_case("cookie") {
            continue;
        }
        for pair in value.split(';') {
            let Some((k, v)) = pair.split_once('=') else {
                continue;
            };
            if k.trim() == "tr_token" {
                return Some(v.trim().to_owned());
            }
        }
    }
    None
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

fn generate_token() -> String {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut hasher = Sha256::new();
    for _ in 0..4 {
        let rs = RandomState::new();
        let mut h = rs.build_hasher();
        h.write_u64(TOKEN_SEQ.fetch_add(1, Ordering::Relaxed));
        hasher.update(h.finish().to_le_bytes());
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    hasher.update(now.to_le_bytes());
    hasher.update(std::process::id().to_le_bytes());
    let digest = hasher.finalize();
    (0..8)
        .map(|i| ALPHABET[(digest[i] & 31) as usize] as char)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn send_http(port: u16, req: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port))
            .await
            .expect("connect test server");
        stream.write_all(req.as_bytes()).await.expect("write req");
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).await.expect("read resp");
        String::from_utf8_lossy(&buf).into_owned()
    }

    #[tokio::test]
    async fn server_enforces_tokens_sets_cookie_long_polls_and_rotates() {
        let manager = Arc::new(LanShareManager::new());
        let status = manager
            .configure_with_host(
                IpAddr::V4(Ipv4Addr::LOCALHOST),
                true,
                0,
                Some("TESTTOKEN1".to_owned()),
            )
            .expect("start localhost listener");
        assert!(status.running);
        let port = status.bound_port.expect("bound port");
        let token = status.token.expect("token");
        assert_eq!(token, "TESTTOKEN1");

        // /health is open
        let health = send_http(port, "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").await;
        assert!(health.starts_with("HTTP/1.1 200 OK"), "{health}");
        assert!(health.contains("{\"ok\":true}"), "{health}");

        // / without token is 401
        let unauth = send_http(port, "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").await;
        assert!(unauth.starts_with("HTTP/1.1 401 Unauthorized"), "{unauth}");

        // / with query token sets cookie and serves companion.html
        let ok_root = send_http(
            port,
            "GET /?t=TESTTOKEN1 HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        )
        .await;
        assert!(ok_root.starts_with("HTTP/1.1 200 OK"), "{ok_root}");
        assert!(
            ok_root.contains("Set-Cookie: tr_token=TESTTOKEN1"),
            "{ok_root}"
        );
        assert!(ok_root.contains("Tomato Radar"), "{ok_root}");

        // /api/state works with cookie
        let state0 = send_http(
            port,
            "GET /api/state HTTP/1.1\r\nHost: 127.0.0.1\r\nCookie: tr_token=TESTTOKEN1\r\n\r\n",
        )
        .await;
        assert!(state0.starts_with("HTTP/1.1 200 OK"), "{state0}");
        assert!(state0.contains("\"rev\":0,\"snapshot\":null"), "{state0}");

        // Long poll wakes immediately when snapshot updates
        let mgr_bg = Arc::clone(&manager);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(80)).await;
            mgr_bg.update_snapshot("{\"source\":\"live\",\"id\":42}".to_owned());
        });
        let started = Instant::now();
        let state1 = send_http(
            port,
            "GET /api/state?t=TESTTOKEN1&since=0&wait=5 HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        )
        .await;
        assert!(started.elapsed() < Duration::from_secs(2));
        assert!(
            state1.contains("\"rev\":1,\"snapshot\":{\"source\":\"live\",\"id\":42}"),
            "{state1}"
        );

        // Rotate token invalidates old token immediately
        let rotated = manager.rotate_token().expect("rotate");
        let new_token = rotated.token.expect("new token");
        assert_ne!(new_token, "TESTTOKEN1");

        let old_rejected = send_http(
            port,
            "GET /api/state?t=TESTTOKEN1 HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        )
        .await;
        assert!(
            old_rejected.starts_with("HTTP/1.1 401 Unauthorized"),
            "{old_rejected}"
        );

        let new_ok = send_http(
            port,
            &format!("GET /api/state?t={new_token} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"),
        )
        .await;
        assert!(new_ok.starts_with("HTTP/1.1 200 OK"), "{new_ok}");

        // /profile enforces auth and redirects only allowlisted destinations
        let profile_unauth = send_http(
            port,
            "GET /profile?client=wargaming&region=asia&site=official&accountId=12345&name=Ace HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        )
        .await;
        assert!(
            profile_unauth.starts_with("HTTP/1.1 401 Unauthorized"),
            "{profile_unauth}"
        );

        let wg_official = send_http(
            port,
            &format!("GET /profile?t={new_token}&client=wargaming&region=asia&site=official&accountId=12345&name=Ace HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"),
        )
        .await;
        assert!(
            wg_official.starts_with("HTTP/1.1 302 Found"),
            "{wg_official}"
        );
        assert!(
            wg_official
                .contains("Location: https://profile.worldofwarships.asia/statistics/12345/"),
            "{wg_official}"
        );

        let wg_numbers = send_http(
            port,
            &format!("GET /profile?t={new_token}&client=wargaming&region=eu&site=wowsNumbers&accountId=12345&name=Ace HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"),
        )
        .await;
        assert!(wg_numbers.starts_with("HTTP/1.1 302 Found"), "{wg_numbers}");
        assert!(
            wg_numbers.contains("Location: https://wows-numbers.com/player/12345%2CAce/"),
            "{wg_numbers}"
        );

        for (site, expected) in [
            (
                "official",
                "Location: https://profile.korabli.su/statistics/777/",
            ),
            ("proships", "Location: https://proships.su/stat/ru/p/777"),
            ("cryships", "Location: https://cryships.ru/player/777"),
        ] {
            let mk_resp = send_http(
                port,
                &format!("GET /profile?t={new_token}&client=lesta&region=ru&site={site}&accountId=777&name=Player_1 HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"),
            )
            .await;
            assert!(mk_resp.starts_with("HTTP/1.1 302 Found"), "{mk_resp}");
            assert!(mk_resp.contains(expected), "{mk_resp}");
        }

        for bad_query in [
            "client=lesta&region=ru&site=wowsNumbers&accountId=777&name=Player_1",
            "client=wargaming&region=asia&site=official&accountId=123&name=:Bot",
            "client=wargaming&region=asia&site=official&accountId=abc&name=Player_1",
        ] {
            let bad = send_http(
                port,
                &format!(
                    "GET /profile?t={new_token}&{bad_query} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"
                ),
            )
            .await;
            assert!(bad.starts_with("HTTP/1.1 400 Bad Request"), "{bad}");
        }

        manager.stop();
    }

    #[test]
    fn companion_html_avoids_ie11_and_wp8_incompatible_constructs() {
        let script_start = COMPANION_HTML
            .find("<script type=\"text/javascript\">")
            .expect("script tag");
        let script = &COMPANION_HTML[script_start..];
        let style_start = COMPANION_HTML.find("<style").expect("style tag");
        let style_end = COMPANION_HTML.find("</style>").expect("end style");
        let style = &COMPANION_HTML[style_start..style_end];

        for forbidden_js in [
            "const ",
            "let ",
            "=>",
            "fetch(",
            "URLSearchParams",
            "Object.assign",
            "Array.from",
        ] {
            assert!(
                !script.contains(forbidden_js),
                "companion.html script must stay ES5 compatible, found: {forbidden_js}"
            );
        }
        assert!(!style.contains("var(--"), "IE11 CSS cannot use var(--...)");
        assert!(
            !style.contains("display: grid"),
            "IE11 CSS cannot rely on display: grid"
        );
    }
}
