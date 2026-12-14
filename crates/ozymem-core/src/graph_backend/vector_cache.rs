//! In-memory quantized vector cache for lesson embeddings.
//!
//! Avoids loading every embedding BLOB and computing cosine similarity from
//! scratch on each query. Vectors are stored as int8 + per-vector scale for a
//! fast first pass; the caller re-scores top candidates with exact f32 values.

#[derive(Debug, Clone)]
pub struct CachedVector {
    pub id: i64,
    pub q: Vec<i8>,
    pub scale: f32,
}

#[derive(Debug, Clone)]
pub struct LessonVectorCache {
    pub signature: String,
    pub version: String,
    pub dim: usize,
    pub entries: Vec<CachedVector>,
}

impl LessonVectorCache {
    pub fn quantize(vec: &[f32]) -> (Vec<i8>, f32) {
        let max_abs = vec
            .iter()
            .fold(0.0_f32, |acc, v| acc.max(v.abs()));
        let scale = if max_abs > 1e-12 { max_abs / 127.0 } else { 1.0 };
        let inv = if max_abs > 1e-12 { 1.0 / scale } else { 0.0 };
        let q = vec
            .iter()
            .map(|v| (v * inv).round().clamp(-127.0, 127.0) as i8)
            .collect();
        (q, scale)
    }

    pub fn from_vectors(
        signature: String,
        version: String,
        dim: usize,
        vectors: impl IntoIterator<Item = (i64, Vec<f32>)>,
    ) -> Self {
        let entries = vectors
            .into_iter()
            .filter_map(|(id, vec)| {
                if vec.len() != dim {
                    return None;
                }
                let (q, scale) = Self::quantize(&vec);
                Some(CachedVector { id, q, scale })
            })
            .collect();
        Self {
            signature,
            version,
            dim,
            entries,
        }
    }

    /// Approximate cosine similarity search over int8-quantized vectors.
    /// Query is normalized internally; returns (lesson_id, approx_score).
    pub fn search(&self, query: &[f32], top_k: usize) -> Vec<(i64, f32)> {
        if query.len() != self.dim || self.entries.is_empty() || top_k == 0 {
            return Vec::new();
        }
        let norm = query.iter().map(|v| v * v).sum::<f32>().sqrt();
        if norm <= 1e-12 {
            return Vec::new();
        }
        let inv_norm = 1.0 / norm;
        let q_norm: Vec<f32> = query.iter().map(|v| v * inv_norm).collect();

        let mut scored: Vec<(i64, f32)> = self
            .entries
            .iter()
            .map(|entry| {
                let dot: f32 = entry
                    .q
                    .iter()
                    .zip(q_norm.iter())
                    .map(|(q, v)| (*q as f32) * *v)
                    .sum();
                let approx = (dot * entry.scale).clamp(-1.0, 1.0);
                (entry.id, approx)
            })
            .collect();
        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        scored.truncate(top_k);
        scored
    }
}
