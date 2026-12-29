pub mod discover;
pub mod protocol;

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::{Arc, Mutex, mpsc};

use cpui::Waker;
use serde_json::{Value, json};

use crate::config::Settings;
use protocol::{Request, Response};

struct BridgeState {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    next_id: u64,
    alive: bool,
    last_error: Option<String>,
}

/// Manages the Java JDBC bridge subprocess and its NDJSON response stream.
pub struct BridgeClient {
    state: Arc<Mutex<BridgeState>>,
    rx: Mutex<mpsc::Receiver<Response>>,
    waker: Arc<Waker>,
}

impl BridgeClient {
    pub fn new(waker: Waker) -> Self {
        let (_tx, rx) = mpsc::channel::<Response>();
        Self {
            state: Arc::new(Mutex::new(BridgeState {
                child: None,
                stdin: None,
                next_id: 1,
                alive: false,
                last_error: None,
            })),
            rx: Mutex::new(rx),
            waker: Arc::new(waker),
        }
    }

    pub fn is_alive(&self) -> bool {
        self.state.lock().map(|s| s.alive).unwrap_or(false)
    }

    pub fn last_error(&self) -> Option<String> {
        self.state.lock().ok().and_then(|s| s.last_error.clone())
    }

    pub fn drain(&self) -> Vec<Response> {
        self.rx
            .lock()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default()
    }

    /// Start or restart the Java bridge with the configured Java executable and driver paths.
    pub fn restart(&self, settings: &Settings) -> Result<(u64, u64), String> {
        let java = discover::resolve_java(&settings.java_path)
            .ok_or_else(|| crate::i18n::tr("s0084").to_string())?;
        let mut cmd = discover::build_command(&java, settings)
            .ok_or_else(|| crate::i18n::tr("s0085").to_string())?;
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(|e| format!("启动 Java 失败: {e}"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| crate::i18n::tr("s0086").to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| crate::i18n::tr("s0087").to_string())?;
        crate::logging::info(&crate::i18n::tr_args(
            "s0851",
            &[("arg0", &java.display()), ("arg1", &child.id())],
        ));
        if let Some(stderr) = child.stderr.take() {
            // Java stack traces used to be lost: a GUI has no terminal to print them to.
            std::thread::spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    if !line.trim().is_empty() {
                        crate::logging::error(&format!("java: {line}"));
                    }
                }
            });
        }

        let (tx, rx) = mpsc::channel::<Response>();
        let waker = Arc::clone(&self.waker);
        let reader_state = Arc::clone(&self.state);
        let child_id = child.id();
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                match line {
                    Ok(text) => {
                        match serde_json::from_str::<Response>(&text) {
                            Ok(resp) => {
                                let _ = tx.send(resp);
                                waker.wake();
                            }
                            // Drivers sometimes print to stdout; keep the text for diagnosis.
                            Err(e) => crate::logging::error(&format!(
                                "无法解析桥接输出: {e}: {}",
                                text.chars().take(400).collect::<String>()
                            )),
                        }
                    }
                    Err(_) => break,
                }
            }
            if let Ok(mut state) = reader_state.lock() {
                // Only mark dead if this is still the active child; a restart swaps the channel.
                if state.child.as_ref().is_some_and(|c| c.id() == child_id) {
                    state.alive = false;
                    state.last_error = Some(crate::i18n::tr("s0012"));
                }
            }
            crate::logging::error(&crate::i18n::tr("s0089"));
            waker.wake();
        });

        {
            let mut state = self.state.lock().map_err(|e| e.to_string())?;
            if let Some(mut old) = state.child.take() {
                let _ = old.kill();
                let _ = old.wait();
            }
            state.child = Some(child);
            state.stdin = Some(stdin);
            state.alive = true;
            state.last_error = None;
        }
        if let Ok(mut slot) = self.rx.lock() {
            *slot = rx;
        } else {
            return Err(crate::i18n::tr("s0090"));
        }

        let mut groups = serde_json::Map::new();
        for (db_type, paths) in &settings.driver_bindings {
            let list: Vec<Value> = paths
                .iter()
                .filter(|p| !p.trim().is_empty())
                .map(|p| Value::String(discover::absolutize(p)))
                .collect();
            if !list.is_empty() {
                groups.insert(db_type.clone(), Value::Array(list));
            }
        }
        let legacy: Vec<Value> = settings
            .driver_paths
            .iter()
            .filter(|p| !p.trim().is_empty())
            .map(|p| Value::String(discover::absolutize(p)))
            .collect();
        let mut classes = serde_json::Map::new();
        for (db_type, class) in &settings.driver_classes {
            let class = class.trim();
            if !class.is_empty() {
                classes.insert(db_type.clone(), Value::String(class.to_string()));
            }
        }
        let configure_id = self.send(
            "configure",
            json!({
                "driverGroups": Value::Object(groups),
                "driverPaths": legacy,
                "driverClasses": Value::Object(classes),
            }),
        )?;
        let info_id = self.send("info", json!({}))?;
        Ok((configure_id, info_id))
    }

    pub fn send(&self, cmd: &str, params: Value) -> Result<u64, String> {
        let mut state = self.state.lock().map_err(|e| e.to_string())?;
        if !state.alive {
            return Err(crate::i18n::tr("s0091"));
        }
        let id = state.next_id;
        state.next_id += 1;
        let req = Request {
            id,
            cmd: cmd.to_string(),
            params,
        };
        let line = serde_json::to_string(&req).map_err(|e| e.to_string())?;
        // Only the command name is logged: params carry credentials.
        crate::logging::info(&format!("请求 #{id} {cmd}"));
        if let Some(stdin) = state.stdin.as_mut() {
            let written = stdin
                .write_all(line.as_bytes())
                .and_then(|_| stdin.write_all(b"\n"))
                .and_then(|_| stdin.flush());
            if let Err(e) = written {
                state.alive = false;
                state.last_error = Some(e.to_string());
                return Err(format!("向 Java 桥接发送请求失败: {e}"));
            }
        } else {
            state.alive = false;
            return Err(crate::i18n::tr("s0092"));
        }
        Ok(id)
    }

    /// Asks the bridge to interrupt the statement running on `session`.
    /// The reply is informational only, so it is not tracked as a pending action.
    pub fn cancel(&self, session: &str) -> Result<u64, String> {
        self.send("cancel", json!({ "session": session }))
    }

    pub fn shutdown(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.stdin.take();
            state.alive = false;
            if let Some(mut child) = state.child.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

impl Drop for BridgeClient {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    /// The Java bridge reports its own version in `info`; keep it in sync with the crate
    /// so the About dialog never shows two different numbers.
    #[test]
    fn bridge_version_matches_crate() {
        let source = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/java/src/main/java/dev/jdbcworkbench/bridge/JdbcBridge.java"
        ))
        .expect("JdbcBridge.java 应存在");
        let line = source
            .lines()
            .find(|l| l.contains("BRIDGE_VERSION ="))
            .expect("JdbcBridge.java 应声明 BRIDGE_VERSION");
        let value = line
            .split('"')
            .nth(1)
            .expect("BRIDGE_VERSION 应为字符串字面量");
        assert_eq!(
            value,
            env!("CARGO_PKG_VERSION"),
            "JdbcBridge.java 的 BRIDGE_VERSION 与 Cargo.toml 的 version 不一致"
        );
    }
}
