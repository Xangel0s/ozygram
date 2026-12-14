use fastembed::TextEmbedding;
use petgraph::graph::{DiGraph, NodeIndex};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;
use std::sync::{
    Arc, Mutex,
    atomic::AtomicBool,
};
use std::time::Instant;

pub const OZYMEM_DIR: &str = ".ozymem";
pub const MEMORY_DB: &str = "memory.db";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileNode {
    pub path: String,
    pub language: String,
    pub strategy: String,
    pub function_count: i64,
    pub lesson_count: i64,
}

#[derive(Debug, Clone)]
pub struct FileEdge;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphEntityType {
    File,
    Memory,
    Symbol,
    TrajectoryNode,
    Endpoint,
    DatabaseTable,
}

impl fmt::Display for GraphEntityType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File => write!(f, "file"),
            Self::Memory => write!(f, "memory"),
            Self::Symbol => write!(f, "symbol"),
            Self::TrajectoryNode => write!(f, "trajectory_node"),
            Self::Endpoint => write!(f, "endpoint"),
            Self::DatabaseTable => write!(f, "database_table"),
        }
    }
}

impl std::str::FromStr for GraphEntityType {
    type Err = String;
    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "file" => Ok(Self::File),
            "memory" => Ok(Self::Memory),
            "symbol" => Ok(Self::Symbol),
            "trajectory_node" => Ok(Self::TrajectoryNode),
            "endpoint" => Ok(Self::Endpoint),
            "database_table" | "table" => Ok(Self::DatabaseTable),
            other => Err(format!("Unknown GraphEntityType: {}", other)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryEdgeType {
    AppliesTo,
    CoupledWith,
    CausesRegression,
    Supersedes,
    Contradicts,
    Reinforces,
    DerivedFrom,
    ConsumesEndpoint,
    TouchesTable,
}

impl fmt::Display for MemoryEdgeType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AppliesTo => write!(f, "applies_to"),
            Self::CoupledWith => write!(f, "coupled_with"),
            Self::CausesRegression => write!(f, "causes_regression"),
            Self::Supersedes => write!(f, "supersedes"),
            Self::Contradicts => write!(f, "contradicts"),
            Self::Reinforces => write!(f, "reinforces"),
            Self::DerivedFrom => write!(f, "derived_from"),
            Self::ConsumesEndpoint => write!(f, "consumes_endpoint"),
            Self::TouchesTable => write!(f, "touches_table"),
        }
    }
}

impl std::str::FromStr for MemoryEdgeType {
    type Err = String;
    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "applies_to" => Ok(Self::AppliesTo),
            "coupled_with" => Ok(Self::CoupledWith),
            "causes_regression" => Ok(Self::CausesRegression),
            "supersedes" => Ok(Self::Supersedes),
            "contradicts" => Ok(Self::Contradicts),
            "reinforces" => Ok(Self::Reinforces),
            "derived_from" => Ok(Self::DerivedFrom),
            "consumes_endpoint" | "endpoint_consumer" => Ok(Self::ConsumesEndpoint),
            "touches_table" | "table_access" => Ok(Self::TouchesTable),
            other => Err(format!("Unknown MemoryEdgeType: {}", other)),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryNodeRecord {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub content: String,
    #[serde(default)]
    pub error_context: String,
    #[serde(default)]
    pub solution: String,
    #[serde(default = "default_confidence")]
    pub confidence_score: f64,
    #[serde(default)]
    pub touch_count: i64,
    #[serde(default)]
    pub stale: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale_reason: Option<String>,
    pub created_at: String,
    #[serde(default)]
    pub last_verified_at: String,
    #[serde(default = "default_tenant")]
    pub tenant_id: String,
    #[serde(default)]
    pub workspace_root: String,
}

fn default_tenant() -> String {
    "local".to_string()
}

/// A memory node ranked by hybrid retrieval (FTS5 BM25 + graph expansion +
/// confidence + recency + usage, with supersession penalty).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RankedMemory {
    pub node: MemoryNodeRecord,
    pub score: f64,
    pub sources: Vec<String>,
    #[serde(default)]
    pub superseded: bool,
    #[serde(default)]
    pub contradicted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryEdgeRecord {
    pub source_type: GraphEntityType,
    pub source_id: String,
    pub target_type: GraphEntityType,
    pub target_id: String,
    pub edge_type: MemoryEdgeType,
    #[serde(default = "default_confidence")]
    pub weight: f64,
    pub created_at: String,
    #[serde(default = "default_tenant")]
    pub tenant_id: String,
    #[serde(default)]
    pub workspace_root: String,
}

pub const LESSON_KINDS: &[&str] = &["lesson", "decision", "convention", "gotcha", "module_rule"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LessonEntry {
    pub id: i64,
    pub file_path: String,
    pub symbol_name: String,
    pub error_context: String,
    pub solution: String,
    pub kind: String,
    pub created_at: String,
    pub stale: i64,
    pub stale_reason: Option<String>,
    #[serde(default = "default_confidence")]
    pub confidence_score: f64,
    #[serde(default)]
    pub touch_count: i64,
    #[serde(default)]
    pub last_verified_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freshness_warning: Option<String>,
}

fn default_confidence() -> f64 {
    1.0
}

/// Parsea un timestamp de forma flexible: segundos epoch UNIX o RFC3339/ISO-8601
pub fn parse_timestamp_seconds(ts_str: &str) -> Option<u64> {
    let trimmed = ts_str.trim();
    if let Ok(secs) = trimmed.parse::<u64>() {
        return Some(secs);
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.timestamp().max(0) as u64);
    }
    if let Ok(ndt) = chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S") {
        return Some(ndt.and_utc().timestamp().max(0) as u64);
    }
    if let Ok(ndt) = chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S") {
        return Some(ndt.and_utc().timestamp().max(0) as u64);
    }
    None
}

impl LessonEntry {
    pub fn from_row(row: &rusqlite::Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            file_path: row.get(1)?,
            symbol_name: row.get(2)?,
            error_context: row.get(3)?,
            solution: row.get(4)?,
            kind: row.get(5)?,
            created_at: row.get(6)?,
            stale: row.get(7)?,
            stale_reason: row.get(8)?,
            confidence_score: row.get::<_, Option<f64>>(9).unwrap_or(None).unwrap_or(1.0),
            touch_count: row.get::<_, Option<i64>>(10).unwrap_or(None).unwrap_or(0),
            last_verified_at: row.get::<_, Option<String>>(11).unwrap_or(None).unwrap_or_default(),
            freshness_warning: None,
        })
    }

    /// Verifica la frescura de la lección contra el archivo activo en disco.
    /// Si el archivo fue modificado después de haberse guardado la lección (mtime > created_at),
    /// o si el archivo fue eliminado, añade una advertencia estructurada [ALERT: STALE_MEMORY].
    pub fn check_freshness(&mut self, workspace_root: Option<&std::path::Path>) {
        if self.stale != 0 {
            let reason = self.stale_reason.as_deref().unwrap_or("unknown");
            self.freshness_warning = Some(format!("[ALERT: STALE_MEMORY: {reason}]"));
            return;
        }

        let fp = self.file_path.trim();
        if fp.is_empty() || fp == "global" || fp == "unknown" {
            return;
        }

        let path = std::path::Path::new(fp);
        let effective_path = if path.is_absolute() {
            path.to_path_buf()
        } else if let Some(root) = workspace_root {
            root.join(path)
        } else {
            path.to_path_buf()
        };

        if !effective_path.exists() {
            self.freshness_warning = Some("[ALERT: STALE_MEMORY: target file not found on disk]".to_string());
            return;
        }

        if let Ok(metadata) = std::fs::metadata(&effective_path) {
            if let Ok(mtime) = metadata.modified() {
                let mtime_secs = mtime
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);

                if let Some(created_secs) = parse_timestamp_seconds(&self.created_at) {
                    if mtime_secs > created_secs + 1 {
                        self.freshness_warning = Some("[ALERT: STALE_MEMORY: file modified after lesson created]".to_string());
                    }
                }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrunedLessonInfo {
    pub id: i64,
    pub file_path: String,
    pub symbol_name: String,
    pub solution: String,
    pub confidence_score: f64,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PruneReport {
    pub active_count: usize,
    pub stale_count: usize,
    pub pruned_count: usize,
    pub pruned_lessons: Vec<PrunedLessonInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriftAlert {
    pub file_path: String,
    pub convention_id: i64,
    pub rule_snippet: String,
    pub diff_snippet: String,
    pub severity: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemorySession {
    pub id: String,
    pub project: String,
    pub directory: String,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub summary: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObservationEntry {
    pub id: i64,
    pub session_id: String,
    pub observation_type: String,
    pub title: String,
    pub content: String,
    pub project: String,
    pub scope: String,
    pub topic_key: Option<String>,
    pub revision_count: i64,
    pub duplicate_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserPromptEntry {
    pub id: i64,
    pub session_id: String,
    pub content: String,
    pub project: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NeighborInfo {
    pub file_path: String,
    pub incoming: Vec<String>,
    pub outgoing: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IncomingDependencyDetail {
    pub file_path: String,
    pub depth: usize,
    pub language: String,
    pub function_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SymbolReference {
    pub file_path: String,
    pub line_number: usize,
    pub snippet: String,
    pub reference_kind: String, // "definition", "import", "call_or_usage"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SymbolReferencesResult {
    pub symbol_name: String,
    pub defining_file: Option<String>,
    pub references_count: usize,
    pub estimated_tokens: usize,
    pub references: Vec<SymbolReference>,
}

impl fmt::Display for LessonEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let warning_tag = if let Some(ref warn) = self.freshness_warning {
            format!(" {}", warn)
        } else if self.stale != 0 {
            format!(
                " [ALERT: STALE_MEMORY: {}]",
                self.stale_reason.as_deref().unwrap_or("unknown")
            )
        } else {
            String::new()
        };
        write!(
            f,
            "[{}]{} {} :: {}\n    context: {}\n    solution: {}",
            self.kind,
            warning_tag,
            self.file_path,
            self.symbol_name,
            self.error_context,
            self.solution
        )
    }
}

#[derive(Debug, Clone)]
pub struct ScanProgress {
    pub scanning: bool,
    pub total: usize,
    pub processed: usize,
    pub current_file: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphEntityNode {
    pub entity_type: GraphEntityType,
    pub id: String,
    pub title: String,
    pub kind: String,
    #[serde(default = "default_confidence")]
    pub confidence_score: f64,
    #[serde(default)]
    pub stale: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryGraphEdge {
    pub edge_type: MemoryEdgeType,
    pub weight: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NeighborhoodResult {
    pub entity: GraphEntityNode,
    pub edge_type: MemoryEdgeType,
    pub depth: usize,
    pub effective_weight: f64,
    pub direction: String,
}

pub(crate) struct Inner {
    pub(crate) graph: DiGraph<FileNode, FileEdge>,
    pub(crate) file_index: HashMap<String, NodeIndex>,
    pub(crate) token_index: HashMap<String, Vec<NodeIndex>>,
    pub(crate) memory_graph: DiGraph<GraphEntityNode, MemoryGraphEdge>,
    pub(crate) memory_index: HashMap<String, NodeIndex>,
    pub(crate) sqlite: Connection,
    pub(crate) project_path: Option<String>,
    pub(crate) workspace_root: String,
    pub(crate) vector_cache: Option<crate::graph_backend::vector_cache::LessonVectorCache>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct UnifiedSearchResult {
    pub category: String,
    pub title: String,
    pub path: String,
    pub snippet: String,
    pub score: f32,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub enum EmbeddingModelStatus {
    Ready,
    Downloading,
    NotDownloaded,
    CorruptedOrDeleted,
    Failed(String),
}

pub struct GraphBackend {
    pub(crate) inner: Mutex<Inner>,
    pub(crate) tenant_id: String,
    pub scan_progress: Arc<Mutex<ScanProgress>>,
    pub scanning: AtomicBool,
    pub(crate) last_check: Mutex<Instant>,
    pub(crate) embedder: Arc<Mutex<Option<Mutex<TextEmbedding>>>>,
    pub(crate) embedding_status: Arc<Mutex<EmbeddingModelStatus>>,
    pub engram_store: crate::engram_store::IncrementalEngramStore,
}


#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImpactEntry {
    pub file_path: String,
    pub depth: u32,
    pub function_count: i64,
    pub lesson_count: i64,
    pub language: String,
    pub severity: String,
    pub functions: Vec<String>,
    pub start_line: i64,
    pub end_line: i64,
    pub reason: String,
    pub suggestion: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractiveSnippet {
    pub file_path: String,
    pub start_line: usize,
    pub end_line: usize,
    pub match_line: usize,
    pub content: String,
    pub token_estimate: usize,
}

/// Represents a distinct architectural module in a Spec-Driven Development (SDD) Capability Map.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CapabilityModule {
    pub module_id: String,
    pub responsibility: String,
    pub depends_on: Vec<String>,
    pub file_count: usize,
    pub function_count: i64,
    pub languages: Vec<String>,
}

/// Topologically ordered Capability Map result for Phase 0 of Spec-Driven Development.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CapabilityMapResult {
    pub initiative: String,
    pub modules: Vec<CapabilityModule>,
    pub build_order: Vec<String>,
    pub markdown_table: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimilarLesson {
    pub lesson: LessonEntry,
    pub score: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snippet: Option<ExtractiveSnippet>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutboxEvent {
    pub id: i64,
    pub entity_type: String,
    pub entity_id: String,
    pub operation: String,
    pub payload: String,
    pub created_at: String,
    pub processed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoWireReport {
    pub edges_created: usize,
    pub reinforces_count: usize,
    pub supersedes_count: usize,
    pub details: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SymbolReplaceResult {
    pub success: bool,
    pub file_path: String,
    pub symbol_name: String,
    pub old_start_line: usize,
    pub old_end_line: usize,
    pub new_start_line: usize,
    pub new_end_line: usize,
    pub lines_diff: i64,
    pub preview_diff: String,
    pub dry_run: bool,
    pub ast_verified: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiteralMatch {
    pub file_path: String,
    pub line_number: usize,
    pub line_content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub before_context: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub after_context: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiteralSearchResult {
    pub status: String,
    pub query: String,
    pub matches_count: usize,
    pub total_scanned_files: usize,
    pub estimated_tokens: usize,
    pub matches: Vec<LiteralMatch>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EndpointDependentsReport {
    pub endpoint: String,
    pub canonical_path: String,
    pub backend_definitions: Vec<ozymem_parser::ApiRouteDefinition>,
    pub consumers: Vec<ozymem_parser::EndpointConsumer>,
    pub total_consumer_files: usize,
    pub consumer_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableLineageReport {
    pub table_name: String,
    pub migration_definitions: Vec<ozymem_parser::SqlTableReference>,
    pub backend_models: Vec<ozymem_parser::SqlTableReference>,
    pub total_referencing_files: usize,
    pub referencing_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum SimulationStatus {
    Success,
    SyntaxError(String),
    SymbolNotFound,
    UnknownTimeout,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DependentBreakage {
    pub caller_symbol: String,
    pub caller_file: String,
    pub line_number: usize,
    pub line_content: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimulationResult {
    pub target_symbol: String,
    pub target_file: String,
    pub status: SimulationStatus,
    pub breaks_dependents: bool,
    pub arity_changed: bool,
    pub async_changed: bool,
    pub old_param_count: usize,
    pub new_param_count: usize,
    pub old_required_param_count: usize,
    pub new_required_param_count: usize,
    pub impacted_callers_count: usize,
    pub breakages: Vec<DependentBreakage>,
    pub execution_time_ms: u64,
    pub isolation_guarantee: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AmygdalaReflexEntry {
    pub id: String,
    pub file_path: String,
    pub symbol_name: String,
    pub threat_score: f64,
    pub pain_trigger: String,
    pub antidote_directive: String,
    pub occurrences: i64,
    pub last_triggered: String,
    pub created_at: String,
    pub tenant_id: String,
    pub workspace_root: String,
    #[serde(default)]
    pub clean_runs: i64,
    #[serde(default)]
    pub extinction_score: f64,
}

impl AmygdalaReflexEntry {
    /// Computes effective threat after vmPFC extinction inhibition: T_eff = T_raw * (1 - I_ext).
    pub fn effective_threat(&self) -> f64 {
        let raw = self.threat_score.clamp(0.0, 1.0);
        let extinction = self.extinction_score.clamp(0.0, 1.0);
        (raw * (1.0 - extinction)).clamp(0.0, 1.0)
    }

    /// Evaluates Central Amygdala (CeA) autonomic response level.
    pub fn autonomic_response(&self) -> &'static str {
        let eff = self.effective_threat();
        if eff >= 0.75 {
            "CRITICAL_VETO"
        } else if eff >= 0.40 {
            "CAUTION_ALERT"
        } else {
            "EXTINGUISHED_SAFE"
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProceduralHabitEntry {
    pub id: String,
    pub trigger_file: String,
    pub subsequent_files: Vec<String>,
    pub confidence: f64,
    pub occurrences: i64,
    pub updated_at: String,
    pub tenant_id: String,
    pub workspace_root: String,
}

