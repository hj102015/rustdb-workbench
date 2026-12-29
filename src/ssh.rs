//! Pure-Rust SSH local port forwarding for JDBC connections.
//!
//! A tunnel is started on demand before `connect`, binds `127.0.0.1:<local_port>`,
//! and forwards accepted TCP streams through the SSH server (`direct-tcpip`) to
//! the database host:port reachable from that server. The JDBC URL's authority
//! is rewritten to the local endpoint for the lifetime of the session.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::client::{self, Config, Handle};
use russh::keys::{HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate, load_secret_key};
use russh::{ChannelMsg, Disconnect};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex as AsyncMutex, oneshot};

#[derive(Debug, Clone)]
pub struct SshOptions {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
    pub key_path: String,
    pub local_port: u16,
    pub remote_host: String,
    pub remote_port: u16,
    /// Known SHA256 host key fingerprint for `host:port`, if previously accepted.
    pub known_fingerprint: Option<String>,
}

/// Failure modes of a tunnel attempt. `NeedsTrust` deliberately carries no session:
/// the handshake is aborted before any credential is sent to an unverified host.
#[derive(Debug, Clone)]
pub enum TunnelError {
    /// First connection to this host: the caller must confirm the fingerprint.
    NeedsTrust {
        fingerprint: String,
    },
    Failed(String),
}

impl std::fmt::Display for TunnelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TunnelError::NeedsTrust { fingerprint } => {
                write!(
                    f,
                    "{}",
                    crate::i18n::tr_args("s0212", &[("fingerprint", fingerprint)])
                )
            }
            TunnelError::Failed(message) => f.write_str(message),
        }
    }
}

impl TunnelError {
    /// Message suitable for the status bar / toast.
    pub fn message(&self) -> String {
        self.to_string()
    }
}

struct Tunnel {
    local_port: u16,
    fingerprint: String,
    stop: oneshot::Sender<()>,
    alive: Arc<AtomicBool>,
}

pub struct SshManager {
    runtime: tokio::runtime::Runtime,
    tunnels: Mutex<HashMap<String, Tunnel>>,
}

impl SshManager {
    pub fn new() -> Result<Self, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .thread_name("rwb-ssh")
            .build()
            .map_err(|e| format!("无法启动 SSH 运行时: {e}"))?;
        Ok(Self {
            runtime,
            tunnels: Mutex::new(HashMap::new()),
        })
    }

    /// Starts (or reuses) a tunnel for `key` and returns the rewritten JDBC URL
    /// plus the host key fingerprint for TOFU verification.
    pub fn ensure_tunnel(
        &self,
        key: &str,
        options: &SshOptions,
        jdbc_url: &str,
    ) -> Result<(String, String), TunnelError> {
        let existing = self.tunnels.lock().ok().and_then(|t| {
            t.get(key)
                .map(|x| (x.local_port, x.fingerprint.clone(), Arc::clone(&x.alive)))
        });
        if let Some((port, fingerprint, alive)) = existing {
            if alive.load(Ordering::Relaxed) {
                return rewrite_jdbc_url(jdbc_url, port)
                    .map(|url| (url, fingerprint))
                    .map_err(TunnelError::Failed);
            }
            self.stop_tunnel(key);
        }
        let (tx, rx) = oneshot::channel();
        let (stop_tx, stop_rx) = oneshot::channel();
        let alive = Arc::new(AtomicBool::new(true));
        let opts = options.clone();
        let loop_alive = Arc::clone(&alive);
        self.runtime.spawn(async move {
            let result = run_tunnel(opts, stop_rx, loop_alive).await;
            let _ = tx.send(result);
        });
        let (local_port, fingerprint) = self
            .runtime
            .block_on(async { tokio::time::timeout(Duration::from_secs(20), rx).await })
            .map_err(|_| TunnelError::Failed(crate::i18n::tr("s0213").to_string()))?
            .map_err(|_| TunnelError::Failed(crate::i18n::tr("s0214").to_string()))??;
        if let Ok(mut map) = self.tunnels.lock() {
            map.insert(
                key.to_string(),
                Tunnel {
                    local_port,
                    fingerprint: fingerprint.clone(),
                    stop: stop_tx,
                    alive,
                },
            );
        }
        rewrite_jdbc_url(jdbc_url, local_port)
            .map(|url| (url, fingerprint))
            .map_err(TunnelError::Failed)
    }

    /// Non-blocking lookup of an already running tunnel and its rewritten URL.
    pub fn current_url(&self, key: &str, jdbc_url: &str) -> Option<(String, String)> {
        let tunnels = self.tunnels.lock().ok()?;
        let tunnel = tunnels.get(key)?;
        if !tunnel.alive.load(Ordering::Relaxed) {
            return None;
        }
        rewrite_jdbc_url(jdbc_url, tunnel.local_port)
            .ok()
            .map(|url| (url, tunnel.fingerprint.clone()))
    }

    pub fn stop_tunnel(&self, key: &str) {
        if let Ok(mut map) = self.tunnels.lock()
            && let Some(tunnel) = map.remove(key)
        {
            let _ = tunnel.stop.send(());
        }
    }

    pub fn stop_all(&self) {
        if let Ok(mut map) = self.tunnels.lock() {
            for (_, tunnel) in map.drain() {
                let _ = tunnel.stop.send(());
            }
        }
    }

    pub fn is_active(&self, key: &str) -> bool {
        self.tunnels
            .lock()
            .ok()
            .and_then(|t| t.get(key).map(|x| x.alive.load(Ordering::Relaxed)))
            .unwrap_or(false)
    }
}

impl Drop for SshManager {
    fn drop(&mut self) {
        self.stop_all();
    }
}

struct ClientHandler {
    expected: Option<String>,
    /// Only fetch the fingerprint and abort the handshake so the caller can ask the user.
    probe: bool,
    observed: Arc<Mutex<Option<String>>>,
    mismatch: Arc<AtomicBool>,
}

impl client::Handler for ClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let fp = server_public_key
            .public_key()
            .fingerprint(HashAlg::Sha256)
            .to_string();
        if let Some(expected) = &self.expected
            && !expected.eq_ignore_ascii_case(&fp)
        {
            self.mismatch.store(true, Ordering::Relaxed);
            return Ok(false);
        }
        if let Ok(mut observed) = self.observed.lock() {
            *observed = Some(fp);
        }
        // On a first (unverified) contact the handshake stops here: no password or key
        // material is ever offered to a host we do not trust yet.
        Ok(!self.probe)
    }
}

async fn run_tunnel(
    opts: SshOptions,
    mut stop_rx: oneshot::Receiver<()>,
    alive: Arc<AtomicBool>,
) -> Result<(u16, String), TunnelError> {
    let host = opts.host.trim().to_string();
    let port = if opts.port == 0 { 22 } else { opts.port };
    let remote_host = if opts.remote_host.trim().is_empty() {
        "127.0.0.1".to_string()
    } else {
        opts.remote_host.trim().to_string()
    };
    let remote_port = opts.remote_port;

    let mut config = Config::default();
    config.nodelay = true;
    let observed = Arc::new(Mutex::new(None));
    let mismatch = Arc::new(AtomicBool::new(false));
    let handler = ClientHandler {
        expected: opts.known_fingerprint.clone(),
        probe: opts.known_fingerprint.is_none(),
        observed: Arc::clone(&observed),
        mismatch: Arc::clone(&mismatch),
    };
    let mismatch_msg = crate::i18n::tr("s0215");
    let mut session = match client::connect(Arc::new(config), (host.as_str(), port), handler).await
    {
        Ok(session) => session,
        Err(e) => {
            let fingerprint = observed
                .lock()
                .ok()
                .and_then(|o| o.clone())
                .unwrap_or_default();
            if mismatch.load(Ordering::Relaxed) {
                return Err(TunnelError::Failed(mismatch_msg.to_string()));
            }
            if opts.known_fingerprint.is_none() && !fingerprint.is_empty() {
                return Err(TunnelError::NeedsTrust { fingerprint });
            }
            return Err(TunnelError::Failed(format!(
                "无法连接 SSH 服务器 {host}:{port}: {e}"
            )));
        }
    };
    let fingerprint = observed
        .lock()
        .ok()
        .and_then(|o| o.clone())
        .unwrap_or_default();
    if opts.known_fingerprint.is_some() && fingerprint.is_empty() {
        return Err(TunnelError::Failed(crate::i18n::tr("s0216")));
    }

    // Try the key first, then fall back to the password when both are configured:
    // silently ignoring the password used to make failures impossible to diagnose.
    let mut failures: Vec<String> = Vec::new();
    let mut authed = false;
    if !opts.key_path.trim().is_empty() {
        match load_secret_key(opts.key_path.trim(), None) {
            Ok(key) => {
                let hash = session
                    .best_supported_rsa_hash()
                    .await
                    .unwrap_or(None)
                    .flatten();
                match session
                    .authenticate_publickey(
                        opts.user.clone(),
                        PrivateKeyWithHashAlg::new(Arc::new(key), hash),
                    )
                    .await
                {
                    Ok(res) if res.success() => authed = true,
                    Ok(_) => failures.push(crate::i18n::tr("s0217").to_string()),
                    Err(e) => failures.push(format!("私钥认证失败: {e}")),
                }
            }
            Err(e) => failures.push(format!("无法加载 SSH 私钥 {}: {e}", opts.key_path.trim())),
        }
    }
    if !authed && !opts.password.is_empty() {
        match session
            .authenticate_password(opts.user.clone(), opts.password.clone())
            .await
        {
            Ok(res) if res.success() => authed = true,
            Ok(_) => failures.push(crate::i18n::tr("s0218").to_string()),
            Err(e) => failures.push(format!("密码认证失败: {e}")),
        }
    }
    if !authed {
        if mismatch.load(Ordering::Relaxed) {
            return Err(TunnelError::Failed(mismatch_msg.to_string()));
        }
        if failures.is_empty() {
            return Err(TunnelError::Failed(crate::i18n::tr("s0219")));
        }
        return Err(TunnelError::Failed(crate::i18n::tr_args(
            "s0861",
            &[("arg0", &failures.join("；"))],
        )));
    }

    let bind = format!("127.0.0.1:{}", opts.local_port);
    let listener = TcpListener::bind(&bind)
        .await
        .map_err(|e| TunnelError::Failed(format!("无法监听本地端口 {bind}: {e}")))?;
    let local_port = listener
        .local_addr()
        .map(|a| a.port())
        .map_err(|e| TunnelError::Failed(format!("无法获取本地端口: {e}")))?;

    let session = Arc::new(AsyncMutex::new(session));
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut stop_rx => break,
                accepted = listener.accept() => {
                    let Ok((stream, origin)) = accepted else { break };
                    let session = Arc::clone(&session);
                    let target = remote_host.clone();
                    tokio::spawn(async move {
                        if let Err(e) = forward_stream(session, stream, origin.port(), target, remote_port).await {
                            eprintln!("[ssh] port forward failed: {e}");
                        }
                    });
                }
            }
        }
        alive.store(false, Ordering::Relaxed);
        let s = session.lock().await;
        let _ = s.disconnect(Disconnect::ByApplication, "", "English").await;
    });
    Ok((local_port, fingerprint))
}

async fn forward_stream(
    session: Arc<AsyncMutex<Handle<ClientHandler>>>,
    mut stream: TcpStream,
    origin_port: u16,
    target_host: String,
    target_port: u16,
) -> Result<(), String> {
    let mut channel = session
        .lock()
        .await
        .channel_open_direct_tcpip(
            target_host,
            target_port.into(),
            "127.0.0.1".to_string(),
            origin_port.into(),
        )
        .await
        .map_err(|e| format!("无法打开 SSH 转发通道: {e}"))?;
    let mut buf = vec![0u8; 32768];
    let mut stream_closed = false;
    loop {
        tokio::select! {
            r = stream.read(&mut buf), if !stream_closed => {
                match r {
                    Ok(0) => {
                        stream_closed = true;
                        let _ = channel.eof().await;
                    }
                    Ok(n) => {
                        if channel.data(&buf[..n]).await.is_err() { break; }
                    }
                    Err(_) => break,
                }
            }
            msg = channel.wait() => {
                match msg {
                    Some(ChannelMsg::Data { ref data }) => {
                        if stream.write_all(data).await.is_err() { break; }
                    }
                    Some(ChannelMsg::Eof) | Some(ChannelMsg::Close) | None => break,
                    _ => {}
                }
            }
        }
    }
    let _ = stream.shutdown().await;
    Ok(())
}

/// Rewrites the database host/port in a JDBC URL to the local tunnel endpoint.
/// Supports both `jdbc:xxx://host[:port]/...` and `jdbc:oracle:thin:user/pw@host:port:SID`.
pub fn rewrite_jdbc_url(url: &str, local_port: u16) -> Result<String, String> {
    if let Some(scheme_end) = url.find("://") {
        let prefix = &url[..scheme_end + 3];
        let rest = &url[scheme_end + 3..];
        let authority_end = rest.find(['/', '?', ';']).unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        let tail = &rest[authority_end..];
        let userinfo = match authority.rfind('@') {
            Some(i) => &authority[..=i],
            None => "",
        };
        return Ok(format!("{prefix}{userinfo}127.0.0.1:{local_port}{tail}"));
    }
    if let Some(at) = url.rfind('@') {
        let head = &url[..=at];
        let rest = &url[at + 1..];
        let host_end = rest.find([':', '/', '?']).unwrap_or(rest.len());
        let after_host = &rest[host_end..];
        let port_len = match after_host.strip_prefix(':') {
            Some(port) => port.bytes().take_while(|b| b.is_ascii_digit()).count() + 1,
            None => 0,
        };
        return Ok(format!(
            "{head}127.0.0.1:{local_port}{}",
            &after_host[port_len..]
        ));
    }
    Err(crate::i18n::tr("s0220"))
}

/// Extracts the database port from a JDBC URL so an empty "remote port" setting
/// can follow the port configured in the JDBC URL.
pub fn url_port(url: &str) -> Option<u16> {
    let authority = if let Some(pos) = url.find("://") {
        let rest = &url[pos + 3..];
        &rest[..rest.find(['/', '?', ';']).unwrap_or(rest.len())]
    } else {
        let at = url.rfind('@')?;
        &url[at + 1..]
    };
    let host_port = match authority.rfind('@') {
        Some(i) => &authority[i + 1..],
        None => authority,
    };
    let colon = host_port.find(':')?;
    let digits: String = host_port[colon + 1..]
        .bytes()
        .take_while(|b| b.is_ascii_digit())
        .map(char::from)
        .collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_authority_and_keeps_query() {
        assert_eq!(
            rewrite_jdbc_url("jdbc:mysql://10.0.0.5:3306/app?useSSL=false", 54321).unwrap(),
            "jdbc:mysql://127.0.0.1:54321/app?useSSL=false"
        );
        assert_eq!(
            rewrite_jdbc_url("jdbc:postgresql://db.internal/db", 12345).unwrap(),
            "jdbc:postgresql://127.0.0.1:12345/db"
        );
        assert_eq!(
            rewrite_jdbc_url("jdbc:oracle:thin:user/pw@10.0.0.5:1521:ORCL", 12345).unwrap(),
            "jdbc:oracle:thin:user/pw@127.0.0.1:12345:ORCL"
        );
        assert!(rewrite_jdbc_url("jdbc:h2:mem:test", 12345).is_err());
    }

    #[test]
    fn extracts_port_from_jdbc_url() {
        assert_eq!(
            url_port("jdbc:mysql://127.0.0.1:3306/db?useSSL=false"),
            Some(3306)
        );
        assert_eq!(
            url_port("jdbc:oracle:thin:user/pw@10.0.0.5:1521:ORCL"),
            Some(1521)
        );
        assert_eq!(url_port("jdbc:postgresql://db.internal/db"), None);
    }
}
