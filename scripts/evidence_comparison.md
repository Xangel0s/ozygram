# Ozygram Evidence Report (AHORA vs DESPUES)

- ANTES: `scripts/evidence_baseline.json` (2026-12-14T20:42:35Z)
- DESPUES: `scripts/evidence_after.json` (2026-12-14T21:01:32Z)
- Tokenizer: tiktoken `cl100k_base` (BPE real)

| Metrica | Ahora | Despues | Delta | Metodo |
| :--- | ---: | ---: | ---: | :--- |
| Tokens fijos AGENTS.md | 8488 | 1405 | -83.4% | tiktoken encode(AGENTS.md) |
| Tokens fijos tools/list (6 tools) | 1352 | 927 | -31.4% | tiktoken encode(JSON result) |
| Coste fijo combinado por turno | 9840 | 2332 | -76.3% | AGENTS + tools/list |
| doctor_syntax: tokens salida | 85 | 85 | +0.0% | tiktoken encode(text), 5 runs |
| doctor_syntax: latencia p50 ms | 13.825 | 5.561 | -8.26 | JSON-RPC perf_counter, 5 runs |
| doctor_syntax: latencia p95 ms | 14.722 | 8.368 | -6.35 | JSON-RPC perf_counter, 5 runs |
| explore_contracts: tokens salida | 136 | 136 | +0.0% | tiktoken encode(text), 5 runs |
| explore_contracts: latencia p50 ms | 51.499 | 41.595 | -9.90 | JSON-RPC perf_counter, 5 runs |
| explore_contracts: latencia p95 ms | 60.44 | 44.583 | -15.86 | JSON-RPC perf_counter, 5 runs |
| explore_impact: tokens salida | 15 | 15 | +0.0% | tiktoken encode(text), 3 runs |
| explore_impact: latencia p50 ms | 10.049 | 4.329 | -5.72 | JSON-RPC perf_counter, 3 runs |
| explore_impact: latencia p95 ms | 10.446 | 4.403 | -6.04 | JSON-RPC perf_counter, 3 runs |
| explore_search: tokens salida | 79 | 79 | +0.0% | tiktoken encode(text), 4 runs |
| explore_search: latencia p50 ms | 13.98 | 8.446 | -5.53 | JSON-RPC perf_counter, 4 runs |
| explore_search: latencia p95 ms | 16.817 | 8.967 | -7.85 | JSON-RPC perf_counter, 4 runs |
| explore_view_large: tokens salida | 1127 | 1127 | +0.0% | tiktoken encode(text), 5 runs |
| explore_view_large: latencia p50 ms | 11.804 | 5.696 | -6.11 | JSON-RPC perf_counter, 5 runs |
| explore_view_large: latencia p95 ms | 12.945 | 15.746 | +2.80 | JSON-RPC perf_counter, 5 runs |
| memory_save: tokens salida | 105 | 66 | -37.1% | tiktoken encode(text), 4 runs |
| memory_save: latencia p50 ms | 15.862 | 4.442 | -11.42 | JSON-RPC perf_counter, 4 runs |
| memory_save: latencia p95 ms | 16.335 | 8.378 | -7.96 | JSON-RPC perf_counter, 4 runs |
| memory_search: tokens salida | 515 | 255 | -50.5% | tiktoken encode(text), 5 runs |
| memory_search: latencia p50 ms | 10.189 | 5.421 | -4.77 | JSON-RPC perf_counter, 5 runs |
| memory_search: latencia p95 ms | 17.806 | 21.89 | +4.08 | JSON-RPC perf_counter, 5 runs |
| memory_similar: tokens salida | 8 | 8 | +0.0% | tiktoken encode(text), 3 runs |
| memory_similar: latencia p50 ms | 8.256 | 3.968 | -4.29 | JSON-RPC perf_counter, 3 runs |
| memory_similar: latencia p95 ms | 9.667 | 4.239 | -5.43 | JSON-RPC perf_counter, 3 runs |
| plan_simple: tokens salida | 312 | 312 | +0.0% | tiktoken encode(text), 2 runs |
| plan_simple: latencia p50 ms | 509.868 | 268.526 | -241.34 | JSON-RPC perf_counter, 2 runs |
| plan_simple: latencia p95 ms | 717.588 | 285.152 | -432.44 | JSON-RPC perf_counter, 2 runs |

## Notas de metodologia
- Las cifras se miden sobre un proyecto fixture determinista y un binario `target/debug/ozymem-server`.
- Los tokens usan el tokenizer BPE real de tiktoken, no estimaciones `chars/4`.
- La seccion de memoria y la de telemetria miden comportamiento de esta corrida; no se extrapola a otros repositorios.
