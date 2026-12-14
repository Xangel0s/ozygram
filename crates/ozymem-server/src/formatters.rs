use ozymem_core::graph_backend::ImpactEntry;
use ozymem_core::registry::ProjectRegistry;
use ozymem_core::graph_backend::GraphBackend;
use ozymem_core::mcp_common::ContentBlock;
use ozymem_core::McpBackend;
use sha2::{Digest, Sha256};
use std::path::Path;

pub(crate) fn format_archived_engram_contract(contract: &ozymem_parser::ArchivedEngramContract) -> String {
    let deps = if contract.dependencies.is_empty() {
        String::from("none")
    } else {
        contract.dependencies.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
    };
    let mut out = format!(
        "[ENGRAM_CONTRACT: {}]\nFile: {}:{}\nKind: {}\nLanguage: {}\nSignature: {}\nDependencies: [{}]",
        contract.symbol_path.as_str(),
        contract.file_path.as_str(),
        contract.line_number,
        contract.kind.as_str(),
        contract.language.as_str(),
        contract.signature.as_str(),
        deps
    );
    if !contract.doc_summary.is_empty() {
        out.push_str(&format!("\nDoc: {}", contract.doc_summary.as_str()));
    }
    out
}

pub(crate) fn format_engram_contract(contract: &ozymem_parser::EngramContract) -> String {
    let deps = if contract.dependencies.is_empty() {
        String::from("none")
    } else {
        contract.dependencies.join(", ")
    };
    let mut out = format!(
        "[ENGRAM_CONTRACT: {}]\nFile: {}:{}\nKind: {}\nLanguage: {}\nSignature: {}\nDependencies: [{}]",
        contract.symbol_path,
        contract.file_path,
        contract.line_number,
        contract.kind,
        contract.language,
        contract.signature,
        deps
    );
    if !contract.doc_summary.is_empty() {
        out.push_str(&format!("\nDoc: {}", contract.doc_summary));
    }
    out
}

pub(crate) fn format_lessons_list(results: &[ozymem_core::graph_backend::LessonEntry]) -> String {
    if results.is_empty() {
        return "No entries found.".to_string();
    }
    let mut body = String::new();
    for (i, entry) in results.iter().enumerate() {
        let warning_tag = if let Some(ref warn) = entry.freshness_warning {
            format!(" {}", warn)
        } else if entry.stale != 0 {
            format!(
                " [ALERT: STALE_MEMORY: {}]",
                entry.stale_reason.as_deref().unwrap_or("unknown")
            )
        } else {
            String::new()
        };
        body.push_str(&format!(
            "{}. [{}]{} {} :: {}\n   context: {}\n   solution: {}\n   created: {}\n",
            i + 1,
            entry.kind,
            warning_tag,
            entry.file_path,
            entry.symbol_name,
            entry.error_context,
            entry.solution,
            entry.created_at
        ));
        if entry.freshness_warning.is_some() {
            body.push_str("   [ALERT: STALE_MEMORY] This memory may be out of date; verify live code first.\n");
        }
    }
    body
}

pub(crate) fn format_observations_list(results: &[ozymem_core::graph_backend::ObservationEntry]) -> String {
    if results.is_empty() {
        return "No observations found.".to_string();
    }
    let mut body = String::new();
    for (i, entry) in results.iter().enumerate() {
        body.push_str(&format!(
            "{}. #{} [{}] {} ({}/{})\n   session: {}\n   topic: {}\n   revisions: {}, duplicates: {}\n   content: {}\n   updated: {}\n\n",
            i + 1,
            entry.id,
            entry.observation_type,
            entry.title,
            entry.project,
            entry.scope,
            entry.session_id,
            entry.topic_key.as_deref().unwrap_or("-"),
            entry.revision_count,
            entry.duplicate_count,
            entry.content,
            entry.updated_at,
        ));
    }
    body
}
/// Extracts high-level domain or module from a file path, optionally relative to project root.
pub fn extract_domain_with_root(path: &str, project_root: Option<&str>) -> String {
    let normalized = path.replace('\\', "/");
    let relative = if let Some(root) = project_root {
        let norm_root = root.replace('\\', "/");
        let norm_root_trimmed = norm_root.trim_end_matches('/');
        if let Some(stripped) = normalized.strip_prefix(norm_root_trimmed) {
            stripped.trim_start_matches('/')
        } else {
            &normalized
        }
    } else {
        &normalized
    };

    let parts: Vec<&str> = relative.split('/').filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        return "root".to_string();
    }

    // 1. Look for known workspace / monorepo cluster keywords anywhere in path
    for (i, &p) in parts.iter().enumerate() {
        if matches!(p, "crates" | "packages" | "apps" | "modules" | "services" | "libs" | "plugins") {
            if i + 1 < parts.len() {
                return format!("{}/{}", p, parts[i + 1]);
            } else {
                return p.to_string();
            }
        }
    }

    // 2. If it's a relative path inside a multi-folder project (e.g. api-geofal-crm, crm-geofal)
    let first = parts[0];
    if !first.ends_with(':') && first != "home" && first != "Users" && first != "var" && first != "tmp" {
        if parts.len() > 1 {
            return first.to_string();
        }
    } else if parts.len() >= 3 {
        // Fallback for unstripped absolute path: examine parent segment
        if parts.len() >= 4 {
            return parts[parts.len() - 3].to_string();
        }
    }

    if parts.len() > 1 && !parts[0].ends_with(':') {
        parts[0].to_string()
    } else {
        "root".to_string()
    }
}

/// Extracts high-level domain or module from a file path.
pub fn extract_domain_from_path(path: &str) -> String {
    extract_domain_with_root(path, None)
}

/// Generates a Mermaid graph TD diagram for blast radius visualization.
pub fn build_impact_mermaid(impacts: &[ImpactEntry], file_path: &str) -> String {
    let mut out = String::from("graph TD\n");
    out.push_str("    classDef target fill:#2b6cb0,stroke:#1a365d,stroke-width:2px,color:#fff;\n");
    out.push_str("    classDef breaking fill:#e53e3e,stroke:#9b2c2c,color:#fff;\n");
    out.push_str("    classDef warning fill:#dd6b20,stroke:#9c4221,color:#fff;\n");
    out.push_str("    classDef info fill:#319795,stroke:#234e52,color:#fff;\n\n");

    let clean_target = file_path.replace('\\', "/").replace('"', "'");
    out.push_str(&format!("    Target[\"{clean_target}\"]:::target\n"));

    let mut prev_by_depth: std::collections::HashMap<u32, Vec<String>> = std::collections::HashMap::new();

    for (idx, entry) in impacts.iter().enumerate() {
        let node_id = format!("N{idx}");
        let clean_path = entry.file_path.replace('\\', "/").replace('"', "'");
        let class_name = match entry.severity.as_str() {
            "breaking" => "breaking",
            "warning" => "warning",
            _ => "info",
        };
        out.push_str(&format!("    {}[\"{}\"]:::{}\n", node_id, clean_path, class_name));

        if entry.depth <= 1 {
            out.push_str(&format!("    Target --> {}\n", node_id));
        } else if let Some(parents) = prev_by_depth.get(&(entry.depth - 1)) {
            if let Some(p) = parents.first() {
                out.push_str(&format!("    {} --> {}\n", p, node_id));
            } else {
                out.push_str(&format!("    Target --> {}\n", node_id));
            }
        } else {
            out.push_str(&format!("    Target --> {}\n", node_id));
        }

        prev_by_depth.entry(entry.depth).or_default().push(node_id);
    }

    out
}

/// Longest directory prefix shared by every path, so blast-radius output does
/// not repeat `C:/Users/.../project/` on each line.
fn common_dir_prefix(paths: &[String]) -> Vec<String> {
    let split: Vec<Vec<String>> = paths
        .iter()
        .map(|p| {
            p.replace('\\', "/")
                .split('/')
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .collect()
        })
        .collect();
    let Some(first) = split.first() else {
        return Vec::new();
    };
    let mut len = first.len().saturating_sub(1);
    for parts in split.iter().skip(1) {
        let mut i = 0;
        while i < len && i < parts.len().saturating_sub(1) && parts[i] == first[i] {
            i += 1;
        }
        len = i;
    }
    first.iter().take(len).cloned().collect()
}

fn shorten_path(path: &str, prefix: &[String]) -> String {
    let normalized = path.replace('\\', "/");
    let parts: Vec<&str> = normalized.split('/').filter(|s| !s.is_empty()).collect();
    if prefix.len() <= parts.len()
        && parts
            .iter()
            .take(prefix.len())
            .zip(prefix.iter())
            .all(|(a, b)| a == b)
    {
        parts[prefix.len()..].join("/")
    } else {
        normalized
    }
}

/// Compact blast-radius report: one line per dependency depth, breaking first.
/// The Mermaid diagram is no longer injected automatically; request it explicitly
/// with `ozy_graph(action="impact_mermaid")`.
pub(crate) fn format_impact(impacts: &[ImpactEntry], file_path: &str) -> String {
    let risk_tier = if impacts.len() > 5 {
        "[ALERT: HIGH_BLAST_RADIUS]"
    } else if impacts.len() >= 3 {
        "[ALERT: MEDIUM_BLAST_RADIUS]"
    } else if impacts.is_empty() {
        "[INFO: ZERO_BLAST_RADIUS]"
    } else {
        "[INFO: LOW_BLAST_RADIUS]"
    };

    if impacts.is_empty() {
        return format!("{risk_tier} No impact found for {file_path}");
    }

    let mut all_paths = Vec::with_capacity(impacts.len() + 1);
    all_paths.push(file_path.to_string());
    all_paths.extend(impacts.iter().map(|e| e.file_path.clone()));
    let prefix = common_dir_prefix(&all_paths);
    let target = shorten_path(file_path, &prefix);

    let mut domains = std::collections::BTreeSet::new();
    domains.insert(extract_domain_from_path(&target));
    for entry in impacts {
        domains.insert(extract_domain_from_path(&shorten_path(&entry.file_path, &prefix)));
    }
    let domain_list: Vec<_> = domains.into_iter().collect();
    let is_cross_domain = domain_list.len() > 1;
    let risk = if impacts.len() > 5 {
        "HIGH"
    } else if impacts.len() >= 3 {
        "MEDIUM"
    } else {
        "LOW"
    };

    let mut text = format!("{risk_tier} Blast radius for {target}\n");
    text.push_str(&format!(
        "Risk: {risk} | {} files | Domains: [{}] ({})\n",
        impacts.len(),
        domain_list.join(", "),
        if is_cross_domain {
            "CROSS-DOMAIN COUPLING"
        } else {
            "ISOLATED DOMAIN"
        }
    ));

    let mut breaking = 0usize;
    let mut warnings = 0usize;
    let mut infos = 0usize;
    let mut total_funcs: i64 = 0;
    let mut total_lessons: i64 = 0;
    for entry in impacts {
        match entry.severity.as_str() {
            "breaking" => breaking += 1,
            "warning" => warnings += 1,
            _ => infos += 1,
        }
        total_funcs += entry.function_count;
        total_lessons += entry.lesson_count;
    }

    let mut by_depth: std::collections::BTreeMap<u32, Vec<&ImpactEntry>> =
        std::collections::BTreeMap::new();
    for entry in impacts {
        by_depth.entry(entry.depth).or_default().push(entry);
    }

    for (depth, mut entries) in by_depth {
        entries.sort_by_key(|e| match e.severity.as_str() {
            "breaking" => 0u8,
            "warning" => 1u8,
            _ => 2u8,
        });
        let cap = if depth <= 1 { 10 } else { 6 };
        let shown = entries.len().min(cap);
        let mut line = format!("D{depth} ({}):", entries.len());
        for entry in entries.iter().take(shown) {
            let tag = match entry.severity.as_str() {
                "breaking" => "[BREAKING]",
                "warning" => "[WARN]",
                _ => "[INFO]",
            };
            let rel = shorten_path(&entry.file_path, &prefix);
            if entry.function_count > 0 {
                line.push_str(&format!(" {tag} {rel} ({}f) |", entry.function_count));
            } else {
                line.push_str(&format!(" {tag} {rel} |"));
            }
        }
        if entries.len() > shown {
            line.push_str(&format!(" (+{} more)", entries.len() - shown));
        } else {
            line.pop();
            line.pop();
        }
        text.push_str(&line);
        text.push('\n');
    }

    text.push_str(&format!(
        "Severity: {breaking} breaking, {warnings} warn, {infos} info | {total_funcs} functions, {total_lessons} lessons\n"
    ));

    text
}

pub(crate) fn format_file_context_enriched(
    context: Option<&ozymem_core::FileGraphContext>,
    file_path: &str,
    history: &[String],
    neighbors: Option<&ozymem_core::graph_backend::NeighborInfo>,
    last_commit: Option<&str>,
) -> String {
    let Some(context) = context else {
        return format!("No indexed file found for {file_path}");
    };

    let primary_strategy = context
        .functions
        .first()
        .map(|f| f.strategy.as_str())
        .unwrap_or("None");

    let mut output = format!(
        "File: {}\nLanguage: {}\nFunctions: {} ({})",
        context.file_path,
        context.language,
        context.functions.len(),
        primary_strategy
    );

    let max_fns = 50usize;
    for function in context.functions.iter().take(max_fns) {
        output.push_str(&format!(
            "\n- {} [{}] L{}-{}",
            function.name, function.kind, function.start_line, function.end_line
        ));
    }
    if context.functions.len() > max_fns {
        output.push_str(&format!(
            "\n... ({} more symbols omitted; use ozy_explore(action='view'|'symbol'))",
            context.functions.len() - max_fns
        ));
    }

    if context.functions.is_empty() {
        let p = std::path::Path::new(&context.file_path);
        let target = if p.exists() {
            Some(p.to_path_buf())
        } else {
            let alt = std::path::Path::new(file_path);
            if alt.exists() { Some(alt.to_path_buf()) } else { None }
        };

        if let Some(path_obj) = target {
            if let Ok(content) = std::fs::read_to_string(&path_obj) {
                let lines: Vec<&str> = content.lines().collect();
                let total = lines.len();
                let limit = 120.min(total);
                output.push_str("\n\n--- Content Preview (Non-AST / SQL / Config) ---");
                for (i, line) in lines.iter().take(limit).enumerate() {
                    output.push_str(&format!("\n{:4} | {}", i + 1, line));
                }
                if total > limit {
                    output.push_str(&format!("\n... and {} more lines. Use ozy_explore(action='view', file_path='...', start_line={}, end_line={}) to inspect further.", total - limit, limit + 1, total));
                }
            }
        }
    }

    // Graph neighbors section
    if let Some(n) = neighbors {
        output.push_str(&format!(
            "\n\nDependents (files that import this): {}",
            n.incoming.len()
        ));
        for dep in n.incoming.iter().take(5) {
            output.push_str(&format!("\n  ← {}", dep));
        }
        if n.incoming.len() > 5 {
            output.push_str(&format!("\n  ... and {} more", n.incoming.len() - 5));
        }
        output.push_str(&format!(
            "\nDepends on (files this imports): {}",
            n.outgoing.len()
        ));
        for dep in n.outgoing.iter().take(5) {
            output.push_str(&format!("\n  → {}", dep));
        }
        if n.outgoing.len() > 5 {
            output.push_str(&format!("\n  ... and {} more", n.outgoing.len() - 5));
        }
    }

    // Last git commit
    if let Some(commit) = last_commit {
        output.push_str(&format!("\n\nLast commit touching this file: {}", commit));
    }

    // Lessons for this file
    if !history.is_empty() {
        output.push_str(&format!(
            "\n\nLessons recorded for this file ({}):",
            history.len()
        ));
        for solution in history {
            output.push_str(&format!("\n- {}", solution));
        }
    }

    output
}

pub(crate) async fn get_last_commit(file_path: &str) -> Option<String> {
    let output = std::process::Command::new("git")
        .args(["log", "-1", "--format=%h %s (%ar)", "--", file_path])
        .output()
        .ok()?;
    if output.status.success() {
        let s = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !s.is_empty() { Some(s) } else { None }
    } else {
        None
    }
}

pub(crate) fn format_summary(summary: &ozymem_core::GraphSummary) -> String {
    format!(
        "Files: {}\nFunctions: {}\nLessons: {} ({} without embeddings)\nNative AST: {}\nExtension WASM: {}\nText heuristic: {}",
        summary.file_count,
        summary.function_count,
        summary.engram_count,
        summary.lessons_without_embedding,
        summary.native_ast_function_count,
        summary.extension_wasm_function_count,
        summary.text_heuristic_function_count
    )
}

pub(crate) async fn build_ozy_task_context(
    backend: &GraphBackend,
    query: &str,
    max_tokens: usize,
    verbose_requested: bool,
) -> anyhow::Result<String> {
    let lessons: Vec<_> = backend
        .search_lessons(query, None, 20)
        .await?
        .into_iter()
        .filter(|l| l.stale == 0)
        .collect();
    let verbose = verbose_requested
        || std::env::var("OZYMEM_VERBOSE_CONTEXT")
            .map(|v| matches!(v.as_str(), "1" | "true" | "TRUE" | "yes" | "YES"))
            .unwrap_or(false);
    let project_root = backend.project_path();
    let relativize = |p: &str| -> String {
        let normalized = p.replace('\\', "/");
        match project_root.as_deref() {
            Some(root) => {
                let norm_root = root.replace('\\', "/");
                normalized
                    .strip_prefix(norm_root.trim_end_matches('/'))
                    .map(|s| s.trim_start_matches('/').to_string())
                    .unwrap_or(normalized)
            }
            None => normalized,
        }
    };
    let mut ast_symbols: Vec<ozymem_core::StoredFunction> = Vec::new();
    let mut matched_files: Vec<String> = Vec::new();
    let mut body = format!("[Ozy Context for \"{query}\"]\n");
    if lessons.is_empty() {
        let mut syms = backend.search_ast_symbols(query, 10).unwrap_or_default();
        let mut files_found = backend.search_files(query, 10).unwrap_or_default();

        let mut multi_token_fallback = false;
        if syms.is_empty() && files_found.is_empty() {
            let stop_words: std::collections::HashSet<&str> = [
                "de", "en", "la", "el", "al", "un", "una", "los", "las", "del", "por", "para", "con",
                "to", "in", "on", "at", "is", "by", "or", "if", "an", "the", "and", "for", "with", "from",
                "se", "ya", "es", "su", "sus", "tu", "tus", "mi", "mis", "as", "como", "que", "y", "o"
            ].iter().cloned().collect();

            let tokens: Vec<String> = query
                .to_lowercase()
                .replace(['/', '-', '_', ':', '.', ',', ';', '"', '\''], " ")
                .split_whitespace()
                .filter(|t| t.len() >= 2 && !stop_words.contains(*t))
                .map(|t| t.to_string())
                .collect();

            if !tokens.is_empty() {
                multi_token_fallback = true;
                // 1. Search AST symbols by each token
                for token in &tokens {
                    if token.len() >= 3 {
                        if let Ok(token_syms) = backend.search_ast_symbols(token, 5) {
                            for s in token_syms {
                                if !syms.iter().any(|existing| existing.name == s.name && existing.strategy == s.strategy) {
                                    syms.push(s);
                                }
                            }
                        }
                    }
                }

                // 2. Pre-score all indexed files by token matching
                let all_files = backend.list_all_files().unwrap_or_default();
                let mut scored_files: Vec<(usize, String)> = all_files
                    .into_iter()
                    .filter_map(|path| {
                        let lower = path.to_lowercase();
                        if lower.contains("/dist/") || lower.contains("/build/") || lower.contains("/.next/") || lower.contains("/__pycache__/") || lower.contains("/node_modules/") {
                            return None;
                        }
                        let mut score = 0;
                        let filename = lower.rsplit(['/', '\\']).next().unwrap_or("");
                        for token in &tokens {
                            if filename.contains(token) {
                                score += 5;
                            } else if lower.contains(token) {
                                score += 2;
                            }
                        }
                        if score > 0 {
                            Some((score, path))
                        } else {
                            None
                        }
                    })
                    .collect();

                // 3. Boost files that declare matching AST symbols
                for s in &syms {
                    if let Some((_, fpath)) = s.strategy.split_once(" in ") {
                        let clean = fpath.trim().to_string();
                        if let Some(entry) = scored_files.iter_mut().find(|(_, p)| p == &clean) {
                            entry.0 += 6;
                        } else if !clean.is_empty() {
                            scored_files.push((6, clean));
                        }
                    }
                }

                scored_files.sort_by(|a, b| b.0.cmp(&a.0));
                for (_, f) in scored_files.into_iter().take(8) {
                    if !files_found.contains(&f) {
                        files_found.push(f);
                    }
                }
            }
        }

        if syms.is_empty() && files_found.is_empty() {
            body.push_str("No matching memories, files, or symbols found.\n");
        } else {
            if multi_token_fallback {
                body.push_str("(no explicit lessons found — multi-token cascade activated: matched modules & AST symbols)\n\n");
            } else {
                body.push_str("(no explicit lessons found — falling back to indexed repository modules & AST symbols)\n\n");
            }
            if !files_found.is_empty() {
                body.push_str("[Matching Repository Files / Modules]\n");
                for (i, f) in files_found.iter().enumerate() {
                    body.push_str(&format!("{}. {}\n", i + 1, relativize(f)));
                }
                body.push('\n');
                matched_files = files_found;
            }
            if !syms.is_empty() {
                body.push_str("[AST Symbols matching query]\n");
                for (i, s) in syms.iter().take(10).enumerate() {
                    let strategy = match project_root.as_deref() {
                        Some(root) => s
                            .strategy
                            .replace('\\', "/")
                            .replace(&root.replace('\\', "/"), ""),
                        None => s.strategy.replace('\\', "/"),
                    };
                    body.push_str(&format!(
                        "{}. {} [{}] L{}-L{} ({})\n",
                        i + 1,
                        s.name,
                        s.kind,
                        s.start_line,
                        s.end_line,
                        strategy
                    ));
                }
                ast_symbols = syms;
            }
        }
    } else {
        for (i, e) in lessons.iter().enumerate() {
            let warn_tag = if let Some(ref w) = e.freshness_warning {
                format!(" {}", w)
            } else {
                String::new()
            };
            body.push_str(&format!(
                "{}. [{}]{} {} :: {}\n   {}\n",
                i + 1,
                e.kind,
                warn_tag,
                e.file_path,
                e.symbol_name,
                e.solution
            ));
            if e.freshness_warning.is_some() {
                body.push_str("   [ALERT: STALE_MEMORY] This memory may be out of date; verify live code first.\n");
            }
        }
    }
    let mut files: Vec<String> = if !lessons.is_empty() {
        lessons
            .iter()
            .map(|l| l.file_path.clone())
            .collect::<std::collections::HashSet<_>>()
            .into_iter()
            .collect()
    } else {
        let mut f_set = std::collections::HashSet::new();
        for f in matched_files {
            f_set.insert(f);
        }
        for s in &ast_symbols {
            let parts: Vec<&str> = s.strategy.split(" in ").collect();
            if let Some(p) = parts.get(1) {
                f_set.insert(p.to_string());
            }
        }
        f_set.into_iter().collect()
    };
    files.sort();

    // Heavy optional blocks (engram cache, speculative prefetch, multi-hop memory
    // graph) are opt-in. They used to run on every call and pushed the payload
    // past the 4 000-char compaction threshold.
    if verbose {
        // 1. Deterministic engram contracts (prompt-cache prefill steering)
        let mut engram_block = String::new();
        for fp in files.iter().take(5) {
            if let Ok(Some(ctx)) = backend.get_file_context(fp).await {
                for c in &ctx.engram_contracts {
                    engram_block.push_str(&format_engram_contract(c));
                    engram_block.push('\n');
                }
            }
        }
        if !engram_block.is_empty() {
            body.push_str("\n[ENGRAM_CACHE: Deterministic Symbol Contracts]\n");
            body.push_str(&engram_block);
            body.push('\n');
        }

        // 2. Speculative prefetch from dependency neighbors
        let mut speculative_block = String::new();
        let mut seen_speculative = std::collections::HashSet::new();
        for fp in files.iter().take(3) {
            let speculative = backend.get_speculative_engrams(fp, 3);
            for c in speculative {
                if seen_speculative.insert(c.symbol_path.clone()) {
                    speculative_block.push_str(&format_engram_contract(&c));
                    speculative_block.push('\n');
                }
            }
        }
        if !speculative_block.is_empty() {
            body.push_str("\n[SPECULATIVE_PREFETCH: Next Likely Contracts from Dependency Neighbors]\n");
            body.push_str(&speculative_block);
            body.push('\n');
        }

        // 3. Multi-hop memory graph neighborhood
        let mut memory_graph_block = String::new();
        let mut seen_graph_nodes = std::collections::HashSet::new();
        for fp in files.iter().take(3) {
            if let Ok(neighbors) = backend.get_memory_neighborhood(&ozymem_core::graph_backend::types::GraphEntityType::File, fp, 2) {
                for n in neighbors {
                    if seen_graph_nodes.insert(format!("{}:{}", n.entity.entity_type, n.entity.id)) {
                        memory_graph_block.push_str(&format!(
                            "- [{}] {} (type: {}, depth: {}, weight: {:.2}, dir: {})\n",
                            n.edge_type.to_string().to_uppercase(),
                            n.entity.id,
                            n.entity.entity_type,
                            n.depth,
                            n.effective_weight,
                            n.direction
                        ));
                    }
                }
            }
        }
        if !memory_graph_block.is_empty() {
            body.push_str("\n[GRAPH_TOPOLOGY: Multi-Hop Memory & Component Neighborhood]\n");
            body.push_str(&memory_graph_block);
            body.push('\n');
        }
    }

    // Compact per-file graph summary (always on): counts plus the top 3 direct
    // dependents, with project-relative paths.
    for fp in files.iter().take(5) {
        if body.len() / 4 >= max_tokens {
            body.push_str(&format!("\n... truncated at ~{max_tokens} tokens"));
            break;
        }
        let rel = relativize(fp);
        let language = backend
            .get_file_context(fp)
            .await
            .ok()
            .flatten()
            .map(|ctx| ctx.language)
            .unwrap_or_else(|| "unknown".to_string());
        if let Ok(neighbors) = backend.get_graph_neighbors(fp).await {
            body.push_str(&format!(
                "=== {rel} ({language}) === dependents: {} | dependencies: {}\n",
                neighbors.incoming.len(),
                neighbors.outgoing.len()
            ));
            for dep in neighbors.incoming.iter().take(3) {
                body.push_str(&format!("  <- {}\n", relativize(dep)));
            }
            if neighbors.incoming.len() > 3 {
                body.push_str(&format!("  ... +{} more dependents\n", neighbors.incoming.len() - 3));
            }
        } else {
            body.push_str(&format!("=== {rel} ({language}) ===\n"));
        }
    }

    if verbose {
        // 4. Cascade pipeline: blast radius & topological sequence preview
        if !files.is_empty() {
            body.push_str("\n[CASCADE_PIPELINE: Context -> Graph -> Blast Radius -> Plan]\n");
            let mut leaf_contracts = Vec::new();
            let mut domain_services = Vec::new();
            let mut entrypoints = Vec::new();
            let mut ui_components = Vec::new();

            for fp in &files {
                let lower = fp.to_lowercase();
                if lower.contains("schema") || lower.contains("model") || lower.contains("type") || lower.contains("util") || lower.contains("constant") {
                    leaf_contracts.push(fp.as_str());
                } else if lower.contains("service") || lower.contains("excel") || lower.contains("calculator") || lower.contains("engine") || lower.contains("core") {
                    domain_services.push(fp.as_str());
                } else if lower.contains("router") || lower.contains("controller") || lower.contains("api") || lower.contains("endpoint") {
                    entrypoints.push(fp.as_str());
                } else {
                    ui_components.push(fp.as_str());
                }
            }

            let mut step = 1;
            if !leaf_contracts.is_empty() {
                body.push_str(&format!("{step}. [FASE 1: Leaf Contracts & Tipos]: {}\n", leaf_contracts.join(", ")));
                step += 1;
            }
            if !domain_services.is_empty() {
                body.push_str(&format!("{step}. [FASE 2: Domain Services & Business Logic]: {}\n", domain_services.join(", ")));
                step += 1;
            }
            if !entrypoints.is_empty() {
                body.push_str(&format!("{step}. [FASE 3: Routers & API Endpoints]: {}\n", entrypoints.join(", ")));
                step += 1;
            }
            if !ui_components.is_empty() {
                body.push_str(&format!("{step}. [FASE 4: UI Components & Consumers]: {}\n", ui_components.join(", ")));
            }
            body.push_str("-> Recomendación: Ejecuta 'ozy_plan(goal=\"...\")' para expandir la simulación MCTS o implementa en este orden topológico estricto.\n");
        }

        inject_dream_insights_if_available(&mut body, project_root.as_deref());
    }

    Ok(body)
}

pub(crate) fn inject_dream_insights_if_available(body: &mut String, root_path: Option<&str>) {
    let root = root_path.unwrap_or(".");
    let dream_path = std::path::Path::new(root).join(".ozymem").join("dream_latest_insights.json");
    if dream_path.exists() {
        if let Ok(raw) = std::fs::read_to_string(&dream_path) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                body.push_str("\n[OZY_DREAM_RSI: Offline Neuro-Cognitive Insights]\n");
                if let Some(scars) = val.get("amygdala_scars").and_then(|v| v.as_array()) {
                    let files: Vec<&str> = scars
                        .iter()
                        .filter_map(|s| s.get("file_path").and_then(|f| f.as_str()))
                        .take(5)
                        .collect();
                    if !files.is_empty() {
                        body.push_str(&format!("- Amygdala Threat Scars (Fragile Files): {}\n", files.join(", ")));
                    }
                }
                if let Some(habits) = val.get("procedural_habits").and_then(|v| v.as_array()) {
                    body.push_str(&format!("- Basal Ganglia Procedural Habits: {} active playbooks\n", habits.len()));
                }
                if let Some(opt_policy) = val.get("optimal_exploration_policy") {
                    if let Some(p_name) = opt_policy.get("name").and_then(|v| v.as_str()) {
                        let gain = opt_policy.get("efficiency_gain_pct").and_then(|v| v.as_f64()).unwrap_or(0.0);
                        let c_puct = opt_policy.get("c_puct").and_then(|v| v.as_f64()).unwrap_or(1.414);
                        body.push_str(&format!("- Calibrated Exploration Policy: '{}' (c_puct: {:.2}, +{:.1}% efficiency gain)\n", p_name, c_puct, gain));
                    }
                }
                if let Some(summary) = val.get("summary").and_then(|v| v.as_str()) {
                    body.push_str(&format!("- Sleep Synthesis: {}\n", summary));
                }
            }
        }
    }
}


pub(crate) async fn build_ozy_project_context(
    project_name: Option<&str>,
    query: Option<&str>,
    limit: usize,
    max_tokens: usize,
) -> anyhow::Result<String> {
    let reg = ProjectRegistry::open()?;
    let project = match project_name {
        Some(name) => reg
            .get_project_by_name(name)?
            .ok_or_else(|| anyhow::anyhow!("Project '{}' not found in registry", name))?,
        None => reg
            .list_projects()?
            .into_iter()
            .next()
            .ok_or_else(|| anyhow::anyhow!("No registered projects found"))?,
    };

    let db_path = Path::new(&project.path).join(".ozymem").join("memory.db");
    let mut body = format!(
        "## Ozy Project Context\n\nProject: {}\nPath: {}\nStatus: {}\nLast activity: {}\nRegistry files: {}\n\n",
        project.name,
        project.path,
        project.status.as_str(),
        project.last_opened.as_deref().unwrap_or("never"),
        project.file_count,
    );

    if !db_path.exists() {
        body.push_str(&format!("No memory.db found at {}\n", db_path.display()));
        return Ok(truncate_chars(body, max_tokens.saturating_mul(4)));
    }

    let gb = GraphBackend::open(Some(&db_path.to_string_lossy()))?;
    gb.set_project_path(Some(&project.path));
    let summary = gb
        .get_graph_summary()
        .await
        .unwrap_or(ozymem_core::GraphSummary {
            file_count: 0,
            function_count: 0,
            engram_count: 0,
            native_ast_function_count: 0,
            extension_wasm_function_count: 0,
            text_heuristic_function_count: 0,
            vertex_count: 0,
            edge_count: 0,
            memory_usage: String::new(),
            lessons_without_embedding: 0,
        });
    body.push_str(&format!("{}\n\n", format_summary(&summary)));

    let lessons = if let Some(q) = query.filter(|q| !q.trim().is_empty()) {
        body.push_str(&format!("### Relevant memories for \"{}\"\n", q));
        gb.search_lessons(q, None, limit).await?
    } else {
        body.push_str("### Recent project memories\n");
        gb.recent_lessons(None, limit).await?
    };
    body.push_str(&format_lessons_list(&lessons));

    inject_dream_insights_if_available(&mut body, Some(&project.path));

    Ok(truncate_chars(body, max_tokens.saturating_mul(4)))
}

fn truncate_chars(mut text: String, max_chars: usize) -> String {
    if max_chars == 0 || text.chars().count() <= max_chars {
        return text;
    }
    text = text.chars().take(max_chars).collect();
    text.push_str("\n\n...[truncated]");
    text
}

pub(crate) async fn build_architecture_report(
    backend: &GraphBackend,
    scope: Option<&str>,
) -> anyhow::Result<String> {
    let summary = backend.get_graph_summary().await?;
    let hotspots = backend.get_top_coupling_hotspots(10, scope);
    let mut body = format!(
        "# Architecture Report\n\n{}\n\nTop coupling hotspots:\n",
        format_summary(&summary)
    );
    for (score, incoming, outgoing, fp) in hotspots.iter() {
        body.push_str(&format!(
            "- score {score} | incoming {incoming} | outgoing {outgoing}: {fp}\n"
        ));
    }
    body.push_str("\nPreview-safe recommendations:\n- Review high incoming files before refactors.\n- Use graph impact before edits.\n- Extract shared code only after duplicate evidence is confirmed.\n");
    Ok(body)
}


pub(crate) fn days_since_str(date_str: Option<&str>) -> i64 {
    let s = match date_str {
        Some(s) => s,
        None => return 0,
    };
    let date_part = s
        .replace('T', " ")
        .split(' ')
        .next()
        .unwrap_or("")
        .to_string();
    let parts: Vec<i64> = date_part
        .split('-')
        .filter_map(|p| p.parse().ok())
        .collect();
    if parts.len() != 3 {
        return 0;
    }
    let (y, m, d) = (parts[0], parts[1], parts[2]);

    // Days since epoch (1970-01-01) for the given date
    let mut total = 0i64;
    for year in 1970..y {
        let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
        total += if leap { 366 } else { 365 };
    }
    for month in 1..m {
        let dim = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 => {
                let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
                if leap { 29 } else { 28 }
            }
            _ => 0,
        };
        total += dim;
    }
    total += d - 1;

    // Days since epoch for now
    let now_days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|dur| dur.as_secs() as i64 / 86400)
        .unwrap_or(0);

    (now_days - total).max(0)
}

/// Detect tree-sitter language from file path.
pub(crate) fn detect_lang(path: &str) -> ozymem_parser::SupportedLanguage {
    match Path::new(path).extension().and_then(|e| e.to_str()) {
        Some("py") => ozymem_parser::SupportedLanguage::Python,
        Some("go") => ozymem_parser::SupportedLanguage::Go,
        Some("rs") => ozymem_parser::SupportedLanguage::Rust,
        Some("js") | Some("mjs") | Some("cjs") => ozymem_parser::SupportedLanguage::JavaScript,
        Some("ts") => ozymem_parser::SupportedLanguage::TypeScript,
        Some("tsx") | Some("jsx") => ozymem_parser::SupportedLanguage::TypeScriptReact,
        Some("sql") => ozymem_parser::SupportedLanguage::SQL,
        _ => ozymem_parser::SupportedLanguage::Unknown,
    }
}

pub(crate) fn format_memory_neighborhood(
    entity_type: &ozymem_core::graph_backend::types::GraphEntityType,
    entity_id: &str,
    neighbors: &[ozymem_core::graph_backend::types::NeighborhoodResult],
) -> String {
    if neighbors.is_empty() {
        return format!(
            "[GRAPH_NEIGHBORHOOD: {}:{}]\nNo connected neighbors found within depth limit.\n",
            entity_type, entity_id
        );
    }
    let mut out = format!(
        "[GRAPH_NEIGHBORHOOD: {}:{}]\nTotal neighbors: {}\n",
        entity_type, entity_id, neighbors.len()
    );
    for n in neighbors {
        let stale_badge = if n.entity.stale {
            " [ALERT: STALE_MEMORY]"
        } else {
            ""
        };
        out.push_str(&format!(
            "- [{}] {} (type: {}, depth: {}, weight: {:.2}, dir: {}){}\n",
            n.edge_type.to_string().to_uppercase(),
            n.entity.id,
            n.entity.entity_type,
            n.depth,
            n.effective_weight,
            n.direction,
            stale_badge
        ));
    }
    out
}

pub(crate) fn format_endpoint_dependents(report: &ozymem_core::graph_backend::types::EndpointDependentsReport) -> String {
    let mut out = format!(
        "[CROSS-LANGUAGE IMPACT: ENDPOINT]\nTarget: {}\nCanonical Endpoint: {}\n\n",
        report.endpoint, report.canonical_path
    );

    out.push_str(&format!(
        "[BACKEND DEFINITIONS] ({})\n",
        report.backend_definitions.len()
    ));
    if report.backend_definitions.is_empty() {
        out.push_str("  No backend route definitions found in indexed backend files.\n");
    } else {
        for def in &report.backend_definitions {
            out.push_str(&format!(
                "  - [{}] {} -> {} ({}:{})\n",
                def.method.to_uppercase(),
                def.path,
                def.handler_name,
                def.file_path,
                def.line_number
            ));
        }
    }
    out.push('\n');

    out.push_str(&format!(
        "[IMPACTED FRONTEND CONSUMERS] ({} files, {} call sites)\n",
        report.total_consumer_files,
        report.consumers.len()
    ));
    if report.consumers.is_empty() {
        out.push_str("  No frontend consumers detected consuming this endpoint.\n");
    } else {
        let mut grouped: std::collections::BTreeMap<&str, Vec<&ozymem_parser::EndpointConsumer>> = std::collections::BTreeMap::new();
        for c in &report.consumers {
            grouped.entry(&c.file_path).or_default().push(c);
        }

        for (fp, call_sites) in grouped {
            out.push_str(&format!("  - {}:\n", fp));
            for site in call_sites {
                let method_badge = if site.http_method != "UNKNOWN" {
                    format!(" [{}]", site.http_method.to_uppercase())
                } else {
                    String::new()
                };
                let caller_str = site.caller_symbol.as_deref().unwrap_or("fetch");
                out.push_str(&format!(
                    "      L{}: in {}() -> {}{}\n",
                    site.line_number,
                    caller_str,
                    site.raw_endpoint,
                    method_badge
                ));
            }
        }
    }

    out
}

pub(crate) fn format_table_lineage(report: &ozymem_core::graph_backend::types::TableLineageReport) -> String {
    let mut out = format!(
        "[DATABASE TABLE LINEAGE]\nTable: {}\nTotal Referencing Files: {}\n\n",
        report.table_name, report.total_referencing_files
    );

    out.push_str(&format!(
        "[MIGRATIONS & DDL DEFINITIONS] ({})\n",
        report.migration_definitions.len()
    ));
    if report.migration_definitions.is_empty() {
        out.push_str("  No SQL migration files found defining or altering this table.\n");
    } else {
        for def in &report.migration_definitions {
            out.push_str(&format!(
                "  - [{}] {}:{} -> {}\n",
                def.operation,
                def.file_path,
                def.line_number,
                def.raw_statement
            ));
        }
    }
    out.push('\n');

    out.push_str(&format!(
        "[BACKEND MODELS & SERVICES] ({})\n",
        report.backend_models.len()
    ));
    if report.backend_models.is_empty() {
        out.push_str("  No backend ORM models found referencing this table.\n");
    } else {
        for model in &report.backend_models {
            out.push_str(&format!(
                "  - [{}] {}:{} -> {}\n",
                model.operation,
                model.file_path,
                model.line_number,
                model.raw_statement
            ));
        }
    }

    out
}

pub fn format_simulation_result(sim: &ozymem_core::graph_backend::types::SimulationResult) -> String {
    use ozymem_core::graph_backend::types::SimulationStatus;

    let verdict = match &sim.status {
        SimulationStatus::Success => {
            if sim.breaks_dependents {
                "[STATUS: REJECTED: CONTRACT BREAKAGE]"
            } else {
                "[STATUS: APPROVED: NO CONTRACT BREAKAGE]"
            }
        }
        SimulationStatus::UnknownTimeout => "[STATUS: UNVERIFIED: TIMEOUT_EXCEEDED]",
        SimulationStatus::SyntaxError(_) => "[STATUS: REJECTED: SYNTAX_ERROR]",
        SimulationStatus::SymbolNotFound => "[STATUS: UNVERIFIED: SYMBOL_NOT_FOUND]",
    };

    let mut out = format!(
        "[SPECULATIVE GHOST PATCH REPORT]\nTarget Symbol: {}\nTarget File: {}\nVerdict: {}\nIsolation: [{}]\nExecution Time: {} ms\n\n",
        sim.target_symbol,
        if sim.target_file.is_empty() { "unknown" } else { &sim.target_file },
        verdict,
        sim.isolation_guarantee,
        sim.execution_time_ms
    );

    out.push_str("[CONTRACT ANALYSIS]\n");
    out.push_str(&format!("  - Arity Changed: {}\n", sim.arity_changed));
    out.push_str(&format!("  - Required Parameters: {} -> {}\n", sim.old_required_param_count, sim.new_required_param_count));
    out.push_str(&format!("  - Total Parameters: {} -> {}\n", sim.old_param_count, sim.new_param_count));
    out.push_str(&format!("  - Async Converted: {}\n", sim.async_changed));
    out.push_str(&format!("  - Impacted Callers Inspected: {}\n", sim.impacted_callers_count));
    out.push_str(&format!("  - Breaks Callers: {}\n\n", sim.breaks_dependents));

    out.push_str(&format!("[DETECTED BREAKAGES] ({})\n", sim.breakages.len()));
    if sim.breakages.is_empty() {
        if matches!(sim.status, SimulationStatus::UnknownTimeout) {
            out.push_str("  Caller verification timed out before scanning all references. Run focused unit tests to confirm compatibility.\n");
        } else {
            out.push_str("  No broken callers found. The proposed change is backward-compatible with all existing callers.\n");
        }
    } else {
        for b in &sim.breakages {
            out.push_str(&format!(
                "  - [CALLER_BREAKAGE] {}:{} in `{}`: {}\n    Code: {}\n",
                b.caller_file, b.line_number, b.caller_symbol, b.reason, b.line_content
            ));
        }
    }

    out
}

/// Resolves the runtime character threshold for output compaction.
/// Defaults to 4,000 characters (roughly 1,000 tokens under a chars/4 estimate),
/// configurable via `OZYMEM_COMPACT_THRESHOLD_CHARS`.
///
/// Payloads above the threshold are persisted to `.ozymem/blobs/<short_hash>.txt`
/// and replaced by a summary preview (head 40 lines, tail 10 lines) plus an
/// `ozymem://blob/<hash>` pointer. Real token measurements for evidence live in
/// `scripts/bench_evidence.py` (tiktoken), not in this runtime heuristic.
pub fn get_compact_threshold() -> usize {
    std::env::var("OZYMEM_COMPACT_THRESHOLD_CHARS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(4_000)
}

/// Compact tool outputs exceeding token budget to preserve the orchestrator context window.
fn compact_single_text(text: &str, project_path: Option<&str>) -> String {
    crate::telemetry::note_raw_output(text.len());
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    let full_hash = format!("{:x}", hasher.finalize());
    let short_hash = &full_hash[..12];

    let blob_dir = match project_path {
        Some(p) => Path::new(p).join(".ozymem").join("blobs"),
        None => Path::new(".ozymem").join("blobs"),
    };

    let mut write_ok = false;
    if std::fs::create_dir_all(&blob_dir).is_ok() {
        let blob_file = blob_dir.join(format!("{short_hash}.txt"));
        if std::fs::write(&blob_file, text).is_ok() {
            write_ok = true;
        } else {
            eprintln!("[WARN: COMPACTOR] Failed to persist blob {}: write error", blob_file.display());
        }
    } else {
        eprintln!("[WARN: COMPACTOR] Failed to create blob directory {}", blob_dir.display());
    }

    let lines: Vec<&str> = text.lines().collect();
    let total_lines = lines.len();
    let orig_len = text.len();
    let approx_tokens = orig_len / 4;

    let head_count = 40.min(total_lines);
    let head_lines = lines[..head_count].join("\n");

    let tail_lines = if total_lines > 50 {
        let tail_start = total_lines.saturating_sub(10);
        format!("\n\n--- Tail Preview (Last 10 lines) ---\n{}", lines[tail_start..].join("\n"))
    } else {
        String::new()
    };

    if write_ok {
        format!(
            "[ALERT: OUTPUT_COMPACTED_TO_PRESERVE_CONTEXT]\n\
             Output exceeded context budget (original: {orig_len} chars, {total_lines} lines, ~{approx_tokens} tokens).\n\
             Full uncompressed output persisted to:\n\
             URI: ozymem://blob/{short_hash} (Path: .ozymem/blobs/{short_hash}.txt)\n\n\
             --- Head Preview (Lines 1-{head_count}) ---\n\
             {head_lines}{tail_lines}\n\n\
             [NOTE: Read full output with resource ozymem://blob/{short_hash} or read_file on .ozymem/blobs/{short_hash}.txt]"
        )
    } else {
        format!(
            "[ALERT: OUTPUT_TRUNCATED_TO_PRESERVE_CONTEXT]\n\
             Output exceeded context budget ({orig_len} chars, ~{approx_tokens} tokens) and blob persistence failed.\n\
             --- Head Preview (Lines 1-{head_count}) ---\n\
             {head_lines}{tail_lines}\n\n\
             [WARN: Local blob persistence unavailable. Re-run query with narrower scope.]"
        )
    }
}

/// Evaluates aggregate payload size and persists raw payloads to `.ozymem/blobs/<short_hash>.txt`.
pub fn compact_tool_output(content: &mut [ContentBlock], project_path: Option<&str>) {
    let threshold = get_compact_threshold();
    let total_len: usize = content.iter().map(|b| b.text.len()).sum();
    if total_len <= threshold {
        return;
    }

    let per_block_threshold = (threshold / content.len().max(1)).max(50);

    for block in content.iter_mut() {
        if block.text.len() > per_block_threshold && total_len > threshold {
            block.text = compact_single_text(&block.text, project_path);
        }
    }
}

/// Compacts any tool result serialized into `serde_json::Value` (such as delegated tools in dispatch).
pub fn compact_json_value(val: &mut serde_json::Value, project_path: Option<&str>) {
    if let Some(content_arr) = val.get_mut("content").and_then(|c| c.as_array_mut()) {
        let threshold = get_compact_threshold();
        let total_len: usize = content_arr
            .iter()
            .filter_map(|b| b.get("text").and_then(|t| t.as_str()))
            .map(|s| s.len())
            .sum();

        if total_len <= threshold {
            return;
        }

        let per_block_threshold = (threshold / content_arr.len().max(1)).max(50);

        for block in content_arr.iter_mut() {
            if let Some(text_val) = block.get_mut("text") {
                if let Some(text_str) = text_val.as_str() {
                    if text_str.len() > per_block_threshold && total_len > threshold {
                        let compacted = compact_single_text(text_str, project_path);
                        *text_val = serde_json::Value::String(compacted);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serializes tests that mutate process-wide OZYMEM_COMPACT_THRESHOLD_CHARS.
    static COMPACT_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn test_compact_tool_output_spillover() {
        let temp_dir = std::env::temp_dir().join(format!(
            "ozymem_test_compactor_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let project_path = temp_dir.to_str().unwrap();

        // Create a large payload above the compact threshold
        let mut large_text = String::with_capacity(20_000);
        for i in 1..=600 {
            large_text.push_str(&format!("Line {}: sample data content exceeding token limits\n", i));
        }
        assert!(large_text.len() > 14_000);

        let mut content = vec![ContentBlock {
            kind: "text",
            text: large_text.clone(),
        }];

        compact_tool_output(&mut content, Some(project_path));

        assert_eq!(content.len(), 1);
        assert!(content[0].text.contains("[ALERT: OUTPUT_COMPACTED_TO_PRESERVE_CONTEXT]"));
        assert!(content[0].text.contains("URI: ozymem://blob/"));
        assert!(content[0].text.contains("--- Head Preview (Lines 1-40) ---"));
        assert!(content[0].text.contains("--- Tail Preview (Last 10 lines) ---"));

        // Verify blob file was written
        let blobs_dir = temp_dir.join(".ozymem").join("blobs");
        assert!(blobs_dir.exists());
        let entries: Vec<_> = std::fs::read_dir(&blobs_dir).unwrap().collect();
        assert_eq!(entries.len(), 1);
        let blob_content = std::fs::read_to_string(entries[0].as_ref().unwrap().path()).unwrap();
        assert_eq!(blob_content, large_text);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_compact_tool_output_under_threshold_untouched() {
        let small_text = "Short output under budget".to_string();
        let mut content = vec![ContentBlock {
            kind: "text",
            text: small_text.clone(),
        }];

        compact_tool_output(&mut content, None);
        assert_eq!(content[0].text, small_text);
    }

    #[test]
    fn test_compact_tool_output_configurable_threshold() {
        let _guard = COMPACT_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("OZYMEM_COMPACT_THRESHOLD_CHARS", "500");
        let medium_text = "x".repeat(600);
        let mut content = vec![ContentBlock {
            kind: "text",
            text: medium_text,
        }];

        compact_tool_output(&mut content, None);
        assert!(content[0].text.contains("[ALERT: OUTPUT_COMPACTED_TO_PRESERVE_CONTEXT]"));
        std::env::remove_var("OZYMEM_COMPACT_THRESHOLD_CHARS");
    }

    #[test]
    fn test_compact_tool_output_multi_block_aggregate() {
        let _guard = COMPACT_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("OZYMEM_COMPACT_THRESHOLD_CHARS", "2000");
        let b1 = "a".repeat(1200);
        let b2 = "b".repeat(1200);
        let mut content = vec![
            ContentBlock { kind: "text", text: b1 },
            ContentBlock { kind: "text", text: b2 },
        ];

        compact_tool_output(&mut content, None);
        assert!(content[0].text.contains("[ALERT: OUTPUT_COMPACTED_TO_PRESERVE_CONTEXT]"));
        assert!(content[1].text.contains("[ALERT: OUTPUT_COMPACTED_TO_PRESERVE_CONTEXT]"));
        std::env::remove_var("OZYMEM_COMPACT_THRESHOLD_CHARS");
    }

    #[test]
    fn test_compact_json_value_spillover() {
        let temp_dir = std::env::temp_dir().join(format!(
            "ozymem_test_json_compactor_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let project_path = temp_dir.to_str().unwrap();

        let large_text = "delegated tool output line\n".repeat(600);
        let mut val = serde_json::json!({
            "content": [
                {
                    "type": "text",
                    "text": large_text
                }
            ],
            "isError": false
        });

        compact_json_value(&mut val, Some(project_path));

        let text_out = val["content"][0]["text"].as_str().unwrap();
        assert!(text_out.contains("[ALERT: OUTPUT_COMPACTED_TO_PRESERVE_CONTEXT]"));
        assert!(text_out.contains("URI: ozymem://blob/"));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_compact_json_value_under_threshold() {
        let small_text = "small payload";
        let mut val = serde_json::json!({
            "content": [
                {
                    "type": "text",
                    "text": small_text
                }
            ]
        });

        compact_json_value(&mut val, None);
        assert_eq!(val["content"][0]["text"].as_str().unwrap(), small_text);
    }

    fn impact_entry(path: &str, depth: u32, severity: &str) -> ImpactEntry {
        ImpactEntry {
            file_path: path.to_string(),
            depth,
            function_count: 2,
            lesson_count: 1,
            language: "python".to_string(),
            severity: severity.to_string(),
            functions: vec!["do_work".to_string(), "helper".to_string()],
            start_line: 1,
            end_line: 40,
            reason: "imports the target module".to_string(),
            suggestion: "review callers before changing the signature".to_string(),
        }
    }

    #[test]
    fn test_format_impact_is_compact_and_keeps_verdict_visible() {
        let mut impacts = Vec::new();
        for i in 0..24 {
            let depth = if i < 12 { 1 } else { 2 };
            impacts.push(impact_entry(
                &format!("C:/proj/backend/app/modules/mod{i}/service.py"),
                depth,
                if i % 3 == 0 { "breaking" } else { "warning" },
            ));
        }

        let text = format_impact(&impacts, "C:/proj/backend/app/core/models.py");

        assert!(!text.contains("```mermaid"), "mermaid must not be injected");
        assert!(!text.contains("reason:"), "per-file reasons must be dropped");
        assert!(!text.contains("C:/proj/backend/app/"), "paths must be relativized");
        assert!(text.contains("D1 ("), "depth 1 section must be present");
        assert!(text.contains("[BREAKING]"), "breaking entries must be tagged");
        assert!(
            text.len() < 1_400,
            "compact blast radius must stay small, got {} chars",
            text.len()
        );
    }

    #[test]
    fn test_format_impact_zero_radius_is_single_line() {
        let text = format_impact(&[], "src/app.ts");
        assert!(text.contains("[INFO: ZERO_BLAST_RADIUS]"));
        assert!(text.lines().count() == 1);
    }
}





