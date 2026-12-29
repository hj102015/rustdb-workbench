use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn exe_name() -> &'static str {
    if cfg!(windows) { "java.exe" } else { "java" }
}

fn is_executable(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    return fs_metadata_executable(path);
    #[cfg(not(unix))]
    return true;
}

#[cfg(unix)]
fn fs_metadata_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|m| m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

fn path_entries() -> Vec<PathBuf> {
    env::var_os("PATH")
        .map(|v| env::split_paths(&v).collect())
        .unwrap_or_default()
}

/// Resolve the Java executable from a user setting (full path, JDK home, or command name),
/// or auto-detect from JAVA_HOME / PATH / common install locations.
pub fn resolve_java(explicit: &str) -> Option<PathBuf> {
    let trimmed = explicit.trim();
    if !trimmed.is_empty() {
        let p = PathBuf::from(trimmed);
        if p.is_dir() {
            let candidate = p.join("bin").join(exe_name());
            if is_executable(&candidate) {
                return Some(candidate);
            }
        }
        if is_executable(&p) {
            return Some(p);
        }
        for dir in path_entries() {
            let candidate = dir.join(trimmed);
            if is_executable(&candidate) {
                return Some(candidate);
            }
        }
        let with_ext = dirs::home_dir()?.join(trimmed);
        if is_executable(&with_ext) {
            return Some(with_ext);
        }
        return None;
    }

    if let Some(home) = env::var_os("JAVA_HOME") {
        let candidate = PathBuf::from(home).join("bin").join(exe_name());
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    for dir in path_entries() {
        let candidate = dir.join(exe_name());
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        for root in ["C:\\Program Files\\Java", "C:\\Program Files (x86)\\Java"] {
            if let Ok(entries) = std::fs::read_dir(root) {
                for e in entries.flatten() {
                    candidates.push(e.path().join("bin").join(exe_name()));
                }
            }
        }
    } else {
        for root in ["/usr/lib/jvm", "/opt", "/usr/local/lib/jvm"] {
            if let Ok(entries) = std::fs::read_dir(root) {
                for e in entries.flatten() {
                    candidates.push(e.path().join("bin").join(exe_name()));
                }
            }
        }
    }
    candidates.into_iter().find(|p| is_executable(p))
}

pub fn java_version(java: &Path) -> String {
    let Ok(output) = Command::new(java).arg("-version").output() else {
        return crate::i18n::tr("s0082");
    };
    let text = String::from_utf8_lossy(&output.stderr);
    text.lines()
        .next()
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| crate::i18n::tr("s0083"))
}

/// Locate the compiled bridge jar or the Java source fallback.
pub fn find_bridge_artifacts() -> (Option<PathBuf>, Option<PathBuf>) {
    let mut bases = Vec::new();
    if let Ok(exe) = env::current_exe()
        && let Some(dir) = exe.parent()
    {
        bases.push(dir.to_path_buf());
        bases.push(dir.join("java"));
    }
    bases.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources"));
    bases.push(PathBuf::from("resources"));
    bases.push(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("java/src/main/java/dev/jdbcworkbench/bridge"),
    );

    let mut jar = None;
    let mut source = None;
    for base in &bases {
        if jar.is_none() {
            let candidate = base.join("jdbc-bridge.jar");
            if candidate.is_file() {
                jar = Some(candidate);
            }
        }
        if source.is_none() {
            let candidate = base.join("JdbcBridge.java");
            if candidate.is_file() {
                source = Some(candidate);
            }
        }
    }
    (jar, source)
}

pub fn build_command(java: &Path, settings: &crate::config::Settings) -> Option<Command> {
    let (jar, source) = find_bridge_artifacts();
    let mut cmd = Command::new(java);
    cmd.arg("-Dfile.encoding=UTF-8");
    if !settings.socks_proxy_host.trim().is_empty() {
        cmd.arg(format!(
            "-DsocksProxyHost={}",
            settings.socks_proxy_host.trim()
        ));
        cmd.arg(format!("-DsocksProxyPort={}", settings.socks_proxy_port));
    }
    if !settings.http_proxy_host.trim().is_empty() {
        cmd.arg(format!(
            "-Dhttp.proxyHost={}",
            settings.http_proxy_host.trim()
        ));
        cmd.arg(format!("-Dhttp.proxyPort={}", settings.http_proxy_port));
        cmd.arg(format!(
            "-Dhttps.proxyHost={}",
            settings.http_proxy_host.trim()
        ));
        cmd.arg(format!("-Dhttps.proxyPort={}", settings.http_proxy_port));
    }

    if let Some(jar) = jar {
        cmd.arg("-cp").arg(&jar);
        cmd.arg("dev.jdbcworkbench.bridge.JdbcBridge");
    } else {
        let source = source?;
        // Java 11+ single-file source launcher; no javac required at runtime.
        cmd.arg(&source);
    }

    cmd.stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped());
    if env::var_os("RUSTDBWORKBENCH_DEBUG").is_some()
        || env::var_os("JDBCWORKBENCH_DEBUG").is_some()
    {
        cmd.stderr(std::process::Stdio::inherit());
    } else {
        cmd.stderr(std::process::Stdio::null());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let _ = settings;
    Some(cmd)
}

pub fn absolutize(path: &str) -> String {
    let p = PathBuf::from(path);
    if p.is_absolute() {
        return path.to_string();
    }
    env::current_dir()
        .map(|cwd| cwd.join(p).to_string_lossy().into_owned())
        .unwrap_or_else(|_| path.to_string())
}
