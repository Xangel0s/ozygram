use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use tokio::sync::mpsc;
use ozymem_core::mcp_common;

#[derive(Default)]
pub struct SessionMetrics {
    pub tokens_saved: AtomicUsize,
    pub cache_hits: AtomicUsize,
    pub symbols_served: AtomicUsize,
    pub ghost_patches_simulated: AtomicUsize,
    pub regressions_blocked: AtomicUsize,
}

pub struct SessionDeduplicator {
    seen_hashes: RwLock<HashSet<String>>,
    pub metrics: SessionMetrics,
}

impl Default for SessionDeduplicator {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionDeduplicator {
    pub fn new() -> Self {
        Self {
            seen_hashes: RwLock::new(HashSet::new()),
            metrics: SessionMetrics::default(),
        }
    }

    /// Computa el hash SHA-256 de un símbolo/contenido y verifica si ya fue entregado en esta sesión.
    /// Si ya fue entregado y `force` es falso, retorna Some(compact_reference) con el hash corto.
    /// Si es la primera vez, registra el hash y retorna None.
    pub fn check_or_record(&self, symbol_key: &str, content: &str, force: bool) -> Option<String> {
        let mut hasher = Sha256::new();
        hasher.update(content.as_bytes());
        let hash_hex = format!("{:x}", hasher.finalize());
        let short_hash = &hash_hex[..8];

        if !force {
            let reader = self.seen_hashes.read().unwrap();
            if reader.contains(&hash_hex) {
                let saved = (content.len() / 4).max(10);
                self.metrics.tokens_saved.fetch_add(saved, Ordering::Relaxed);
                self.metrics.cache_hits.fetch_add(1, Ordering::Relaxed);

                return Some(format!(
                    "[STATUS: CACHED_IN_CONTEXT: Symbol '{}' (sha256: {}), unchanged - 0 lines emitted, saved ~{} tokens]",
                    symbol_key, short_hash, saved
                ));
            }
        }

        let mut writer = self.seen_hashes.write().unwrap();
        writer.insert(hash_hex);
        self.metrics.symbols_served.fetch_add(1, Ordering::Relaxed);
        None
    }

    pub fn record_tokens_saved(&self, tokens: usize) {
        self.metrics.tokens_saved.fetch_add(tokens, Ordering::Relaxed);
    }
}

static DEDUPLICATOR: OnceLock<SessionDeduplicator> = OnceLock::new();

pub fn get_session_deduplicator() -> &'static SessionDeduplicator {
    DEDUPLICATOR.get_or_init(SessionDeduplicator::new)
}

#[derive(Clone)]
pub struct Notifier {
    pub tx: mpsc::UnboundedSender<String>,
}

impl Notifier {
    pub fn new() -> (Self, mpsc::UnboundedReceiver<String>) {
        let (tx, rx) = mpsc::unbounded_channel();
        (Notifier { tx }, rx)
    }

    pub fn log(&self, level: &str, message: String) {
        let notification = serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "method": "notifications/message",
            "params": {
                "level": level,
                "logger": "ozymem-server",
                "data": message
            }
        }))
        .unwrap_or_default();
        let _ = self.tx.send(notification);
    }

    pub fn progress(&self, progress_token: &Value, progress: u64, total: Option<u64>) {
        let mut params = json!({
            "progressToken": progress_token,
            "progress": progress,
        });
        if let Some(t) = total {
            params["total"] = json!(t);
        }
        let notification = serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "method": "notifications/progress",
            "params": params
        }))
        .unwrap_or_default();
        let _ = self.tx.send(notification);
    }

    pub fn raw(&self, method: &str, params: Value) {
        let notification = serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        }))
        .unwrap_or_default();
        let _ = self.tx.send(notification);
    }
}

pub fn log_spawn(level: &str, msg: String, notifier: &Option<Notifier>) {
    if let Some(n) = notifier {
        n.log(level, msg);
    }
}

pub fn notify_subscribed(
    subscribed: Option<&Arc<Mutex<HashSet<String>>>>,
    notifier: Option<&Notifier>,
    uris: &[&str],
) {
    if let Some(sub) = subscribed {
        let subs = sub.lock().unwrap();
        for uri in uris {
            if subs.contains(*uri) {
                if let Some(n) = notifier {
                    n.raw(
                        "notifications/methods/resources/updated",
                        json!({"uri": uri}),
                    );
                }
            }
        }
    }
}

pub fn ok_response(id: Value, result: Value) -> mcp_common::JsonRpcResponse {
    mcp_common::JsonRpcResponse {
        jsonrpc: "2.0",
        id,
        result: Some(result),
        error: None,
    }
}

pub fn error_response(id: Value, code: i64, message: &str) -> mcp_common::JsonRpcResponse {
    mcp_common::JsonRpcResponse {
        jsonrpc: "2.0",
        id,
        result: None,
        error: Some(mcp_common::JsonRpcError {
            code,
            message: message.to_string(),
            data: None,
        }),
    }
}

/// Marcadores que identifican la raíz de un proyecto de software.
pub const PROJECT_MARKERS: &[&str] = &[
    ".git",
    "AGENTS.md",
    "Cargo.toml",
    "package.json",
    "pyproject.toml",
    "go.mod",
    "pom.xml",
];

/// Comprueba si un directorio contiene algún marcador de proyecto.
pub fn is_project_root(path: &Path) -> bool {
    // Si es la carpeta del usuario (home), no considerarla raíz de proyecto
    // a menos que contenga un repositorio git explícito.
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        if path == Path::new(&home) {
            return path.join(".git").exists();
        }
    }
    PROJECT_MARKERS.iter().any(|marker| path.join(marker).exists())
}

/// Detecta si una ruta corresponde a la instalación de un IDE (origen común de CWD drift).
pub fn is_ide_install_dir(path: &Path) -> bool {
    let s = path.to_string_lossy().to_lowercase();
    s.contains("appdata\\local\\programs")
        || s.contains("appdata/local/programs")
        || s.contains("program files")
        || s.contains("antigravity ide")
        || s.ends_with("cursor")
        || s.ends_with("code")
}

/// Busca la raíz del proyecto recorriendo los ancestros desde `start_path`.
/// Se detiene antes de cruzar la raíz del sistema o la carpeta home del usuario.
pub fn find_project_root_from(start_path: &Path) -> Option<PathBuf> {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()
        .map(PathBuf::from);

    for ancestor in start_path.ancestors() {
        if let Some(ref h) = home {
            if ancestor == h {
                if is_project_root(ancestor) {
                    return Some(ancestor.to_path_buf());
                }
                break;
            }
        }
        if is_project_root(ancestor) {
            return Some(ancestor.to_path_buf());
        }
    }
    None
}

pub fn workspace_uri_to_path(uri: &str) -> Option<PathBuf> {
    let decoded = urlencoding::decode(uri).ok()?;
    let stripped = decoded.strip_prefix("file://")?;
    let path_str = if cfg!(windows) {
        let p = stripped.trim_start_matches('/');
        if p.len() >= 2 && p.as_bytes()[1] == b':' {
            p.replace('/', "\\")
        } else {
            stripped.replace('/', "\\")
        }
    } else {
        stripped.to_string()
    };
    Some(PathBuf::from(path_str))
}

/// Resolves the workspace requested explicitly by the MCP client (never reads environment variables).
pub fn requested_workspace_from_params(params: Option<&Value>) -> Option<PathBuf> {
    let p = params?;
    // 1. workspaceFolders
    if let Some(folders) = p.get("workspaceFolders").and_then(Value::as_array) {
        if let Some(first) = folders.first() {
            if let Some(uri) = first.get("uri").and_then(Value::as_str) {
                if let Some(path) = workspace_uri_to_path(uri) {
                    return Some(find_project_root_from(&path).unwrap_or(path));
                }
            }
        }
    }
    // 2. rootUri
    if let Some(uri) = p.get("rootUri").and_then(Value::as_str) {
        if let Some(path) = workspace_uri_to_path(uri) {
            return Some(find_project_root_from(&path).unwrap_or(path));
        }
    }
    // 3. rootPath
    if let Some(path_str) = p.get("rootPath").and_then(Value::as_str) {
        let path = PathBuf::from(path_str);
        return Some(find_project_root_from(&path).unwrap_or(path));
    }
    // 4. initializationOptions (project_path o workspace_root)
    if let Some(opts) = p.get("initializationOptions") {
        for key in &["project_path", "workspace_root", "projectRoot", "root"] {
            if let Some(val) = opts.get(key).and_then(Value::as_str) {
                let path = if val.starts_with("file://") {
                    workspace_uri_to_path(val).unwrap_or_else(|| PathBuf::from(val))
                } else {
                    PathBuf::from(val)
                };
                return Some(find_project_root_from(&path).unwrap_or(path));
            }
        }
    }
    None
}

/// Returns a warning when the global env root points to a different project than initialize.
pub fn workspace_env_conflict(requested: &Path, env_root: Option<&str>) -> Option<String> {
    let env_root = env_root?.trim();
    if env_root.is_empty() {
        return None;
    }
    let env_path = find_project_root_from(Path::new(env_root)).unwrap_or_else(|| PathBuf::from(env_root));
    let req_canon = requested.canonicalize().unwrap_or_else(|_| requested.to_path_buf());
    let env_canon = env_path.canonicalize().unwrap_or(env_path);
    if req_canon == env_canon {
        None
    } else {
        Some(format!(
            "[ALERT: WORKSPACE_ENV_CONFLICT] OZYGRAM_PROJECT_ROOT='{}' difiere del workspace solicitado '{}'; usando el workspace solicitado.",
            env_root,
            requested.display()
        ))
    }
}

/// Resuelve la raíz del workspace a partir de los parámetros de MCP `initialize` o entorno.
pub fn resolve_workspace_from_params(params: Option<&Value>) -> Option<PathBuf> {
    if let Some(path) = requested_workspace_from_params(params) {
        return Some(path);
    }
    // 5. Variables de entorno comunes (fallback cuando el cliente no envía workspace)
    for var in &["OZYGRAM_PROJECT_ROOT", "OZY_PROJECT_ROOT", "WORKSPACE_ROOT", "INIT_CWD", "PROJECT_ROOT"] {
        if let Ok(env_path) = std::env::var(var) {
            if !env_path.trim().is_empty() {
                let path = PathBuf::from(env_path);
                return Some(find_project_root_from(&path).unwrap_or(path));
            }
        }
    }
    None
}

pub fn resolve_project_root(
    explicit_path: Option<String>,
    workspace_folders: Option<&Value>,
) -> Result<PathBuf, String> {
    if let Some(p) = explicit_path {
        let pb = PathBuf::from(&p);
        let can = pb
            .canonicalize()
            .map_err(|e| format!("Invalid project_path `{p}`: {e}"))?;
        return Ok(find_project_root_from(&can).unwrap_or(can));
    }
    if let Some(folders) = workspace_folders.and_then(Value::as_array) {
        if let Some(first) = folders.first() {
            if let Some(uri) = first.get("uri").and_then(Value::as_str) {
                if let Some(path) = workspace_uri_to_path(uri) {
                    return Ok(find_project_root_from(&path).unwrap_or(path));
                }
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        if is_ide_install_dir(&cwd) {
            for var in &["WORKSPACE_ROOT", "INIT_CWD", "PROJECT_ROOT"] {
                if let Ok(env_path) = std::env::var(var) {
                    let pb = PathBuf::from(env_path);
                    return Ok(find_project_root_from(&pb).unwrap_or(pb));
                }
            }
        }
        return Ok(find_project_root_from(&cwd).unwrap_or(cwd));
    }
    Err("could not determine workspace root directory".to_string())
}
