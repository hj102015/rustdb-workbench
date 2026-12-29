//! Owns every piece of SSH tunnel state: the tunnel manager, the background handshakes
//! and the first-contact decision.
//!
//! It lives outside `Workbench` on purpose. The two tunnel bugs this app had (a stale
//! `"__test__"` key after the tunnel key moved to the connection id, and a tunnel that
//! stayed up after the user cancelled a connection) were both plain field mix-ups between
//! `ssh`, `ssh_pending` and `ssh_trust` hanging off the same 66-field struct. Keeping the
//! state machine behind these methods makes that class of mistake impossible.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use crate::config::ConnectionProfile;
use crate::ssh::{SshManager, SshOptions, TunnelError, url_port};

/// First-contact SSH host key awaiting the user's decision.
#[derive(Debug, Clone)]
pub struct TrustPrompt {
    pub conn_id: String,
    pub host_key: String,
    pub fingerprint: String,
    pub session: String,
    pub test: bool,
}

/// A finished tunnel attempt, resolved against the request that started it.
pub enum Event {
    /// Tunnel is up; the connection should be replayed.
    Ready {
        conn_id: String,
        session: String,
        test: bool,
    },
    /// Host key unknown: the user must confirm before the retry.
    NeedsTrust(TrustPrompt),
    Failed {
        message: String,
    },
}

/// What to replay once a tunnel comes up.
#[derive(Clone)]
struct Attempt {
    session: String,
    test: bool,
}

enum Outcome {
    Ready {
        conn_id: String,
    },
    NeedsTrust {
        conn_id: String,
        host_key: String,
        fingerprint: String,
    },
    Failed {
        message: String,
    },
}

#[derive(Default)]
pub struct SshController {
    manager: Option<Arc<SshManager>>,
    jobs: Option<(Sender<Outcome>, Receiver<Outcome>)>,
    attempts: HashMap<String, Attempt>,
    trust: Option<TrustPrompt>,
}

impl SshController {
    pub fn new() -> Self {
        Self::default()
    }

    /// URL of an already running tunnel, without blocking on a handshake.
    pub fn current_url(&self, conn_id: &str, jdbc_url: &str) -> Option<String> {
        self.manager
            .as_ref()
            .and_then(|mgr| mgr.current_url(conn_id, jdbc_url))
            .map(|(url, _)| url)
    }

    /// Whether a live tunnel exists for `conn_id`.
    pub fn is_active(&self, conn_id: &str) -> bool {
        self.manager
            .as_ref()
            .is_some_and(|mgr| mgr.is_active(conn_id))
    }

    /// Starts the tunnel on a worker thread. Returns the `host:port` key on success so the
    /// caller can put it in the status bar; a duplicate request is not started twice.
    pub fn begin(
        &mut self,
        profile: &ConnectionProfile,
        known_hosts: &std::collections::BTreeMap<String, String>,
        session: String,
        test: bool,
    ) -> Result<String, String> {
        let (host_key, options) = tunnel_options(profile, known_hosts)?;
        if self.attempts.contains_key(&profile.id) {
            return Ok(host_key);
        }
        if self.manager.is_none() {
            self.manager = Some(Arc::new(SshManager::new()?));
        }
        let Some(manager) = self.manager.as_ref().cloned() else {
            return Err(crate::i18n::tr("s0221"));
        };
        if self.jobs.is_none() {
            self.jobs = Some(mpsc::channel());
        }
        let Some((sender, _)) = self.jobs.as_ref() else {
            return Err(crate::i18n::tr("s0222"));
        };
        let tx = sender.clone();
        let conn_id = profile.id.clone();
        let key = profile.id.clone();
        let jdbc_url = profile.url.clone();
        let host = host_key.clone();
        self.attempts
            .insert(conn_id.clone(), Attempt { session, test });
        std::thread::spawn(move || {
            let outcome = match manager.ensure_tunnel(&key, &options, &jdbc_url) {
                Ok(_) => Outcome::Ready { conn_id },
                Err(TunnelError::NeedsTrust { fingerprint }) => Outcome::NeedsTrust {
                    conn_id,
                    host_key: host,
                    fingerprint,
                },
                Err(TunnelError::Failed(message)) => Outcome::Failed { message },
            };
            let _ = tx.send(outcome);
        });
        Ok(host_key)
    }

    /// Applies finished attempts; called once per frame.
    pub fn drain(&mut self) -> Vec<Event> {
        let Some((_, receiver)) = self.jobs.as_ref() else {
            return Vec::new();
        };
        let mut outcomes = Vec::new();
        while let Ok(outcome) = receiver.try_recv() {
            outcomes.push(outcome);
        }
        let mut events = Vec::new();
        for outcome in outcomes {
            match outcome {
                Outcome::Ready { conn_id } => {
                    if let Some(attempt) = self.attempts.remove(&conn_id) {
                        events.push(Event::Ready {
                            conn_id,
                            session: attempt.session,
                            test: attempt.test,
                        });
                    } else if let Some(manager) = self.manager.as_ref() {
                        // Cancelled while handshaking: close the tunnel it just created.
                        manager.stop_tunnel(&conn_id);
                    }
                }
                Outcome::NeedsTrust {
                    conn_id,
                    host_key,
                    fingerprint,
                } => {
                    let attempt = self.attempts.remove(&conn_id);
                    let prompt = TrustPrompt {
                        conn_id,
                        host_key,
                        fingerprint,
                        session: attempt
                            .as_ref()
                            .map(|a| a.session.clone())
                            .unwrap_or_default(),
                        test: attempt.map(|a| a.test).unwrap_or(false),
                    };
                    self.trust = Some(prompt.clone());
                    events.push(Event::NeedsTrust(prompt));
                }
                Outcome::Failed { message } => events.push(Event::Failed { message }),
            }
        }
        events
    }

    /// Stops a tunnel and forgets any attempt still in flight for it.
    pub fn stop(&mut self, conn_id: &str) {
        self.attempts.remove(conn_id);
        if let Some(manager) = self.manager.as_ref() {
            manager.stop_tunnel(conn_id);
        }
    }

    /// Closes every tunnel and drops all attempts (bridge restart / settings change).
    pub fn stop_all(&mut self) {
        self.attempts.clear();
        self.trust = None;
        if let Some(manager) = self.manager.as_ref() {
            manager.stop_all();
        }
    }

    pub fn trust_prompt(&self) -> Option<&TrustPrompt> {
        self.trust.as_ref()
    }

    /// Removes the pending prompt; the caller stores the fingerprint and reconnects.
    pub fn take_trust(&mut self) -> Option<TrustPrompt> {
        self.trust.take()
    }

    pub fn cancel_trust(&mut self) -> Option<TrustPrompt> {
        self.trust.take()
    }
}

/// Builds tunnel options, validating the remote port the JDBC URL must be rewritten to.
fn tunnel_options(
    profile: &ConnectionProfile,
    known_hosts: &std::collections::BTreeMap<String, String>,
) -> Result<(String, SshOptions), String> {
    let host = profile.ssh_host.trim().to_string();
    let port = if profile.ssh_port == 0 {
        22
    } else {
        profile.ssh_port
    };
    let host_key = format!("{host}:{port}");
    let remote_port = if profile.ssh_remote_port == 0 {
        url_port(&profile.url).unwrap_or(0)
    } else {
        profile.ssh_remote_port
    };
    if remote_port == 0 {
        return Err(crate::i18n::tr("s0223"));
    }
    let options = SshOptions {
        host,
        port,
        user: profile.ssh_user.clone(),
        password: profile.ssh_password.clone(),
        key_path: profile.ssh_key_path.clone(),
        local_port: profile.ssh_local_port,
        remote_host: profile.ssh_remote_host.clone(),
        remote_port,
        known_fingerprint: known_hosts.get(&host_key).cloned(),
    };
    Ok((host_key, options))
}
