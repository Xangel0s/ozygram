# Ozygram Evidence Report (AHORA vs DESPUES)

- ANTES: `scripts/evidence_baseline.json` (2026-12-14T20:42:35Z)
- DESPUES: `scripts/evidence_after.json` (2026-12-14T21:25:32Z)
- Tokenizer: tiktoken `cl100k_base` (BPE real)

| Metrica | Ahora | Despues | Delta | Metodo |
| :--- | ---: | ---: | ---: | :--- |
| Tokens fijos AGENTS.md | 8488 | 1405 | -83.4% | tiktoken encode(AGENTS.md) |
| Tokens fijos tools/list (6 tools) | 1352 | 943 | -30.3% | tiktoken encode(JSON result) |
| Coste fijo combinado por turno | 9840 | 2348 | -76.1% | AGENTS + tools/list |
| doctor_syntax: tokens salida | 85 | 85 | +0.0% | tiktoken encode(text), 5 runs |
| doctor_syntax: latencia p50 ms | 13.825 | 8.947 | -4.88 | JSON-RPC perf_counter, 5 runs |
| doctor_syntax: latencia p95 ms | 14.722 | 11.287 | -3.43 | JSON-RPC perf_counter, 5 runs |
| explore_contracts: tokens salida | 136 | 133 | -2.2% | tiktoken encode(text), 5 runs |
| explore_contracts: latencia p50 ms | 51.499 | 56.479 | +4.98 | JSON-RPC perf_counter, 5 runs |
| explore_contracts: latencia p95 ms | 60.44 | 79.318 | +18.88 | JSON-RPC perf_counter, 5 runs |
| explore_impact: tokens salida | 15 | 15 | +0.0% | tiktoken encode(text), 3 runs |
| explore_impact: latencia p50 ms | 10.049 | 7.068 | -2.98 | JSON-RPC perf_counter, 3 runs |
| explore_impact: latencia p95 ms | 10.446 | 7.614 | -2.83 | JSON-RPC perf_counter, 3 runs |
| explore_search: tokens salida | 79 | 76 | -3.8% | tiktoken encode(text), 4 runs |
| explore_search: latencia p50 ms | 13.98 | 12.979 | -1.00 | JSON-RPC perf_counter, 4 runs |
| explore_search: latencia p95 ms | 16.817 | 26.337 | +9.52 | JSON-RPC perf_counter, 4 runs |
| explore_view_large: tokens salida | 1127 | 1127 | +0.0% | tiktoken encode(text), 5 runs |
| explore_view_large: latencia p50 ms | 11.804 | 9.199 | -2.61 | JSON-RPC perf_counter, 5 runs |
| explore_view_large: latencia p95 ms | 12.945 | 18.144 | +5.20 | JSON-RPC perf_counter, 5 runs |
| memory_save: tokens salida | 105 | 66 | -37.1% | tiktoken encode(text), 4 runs |
| memory_save: latencia p50 ms | 15.862 | 9.724 | -6.14 | JSON-RPC perf_counter, 4 runs |
| memory_save: latencia p95 ms | 16.335 | 12.59 | -3.75 | JSON-RPC perf_counter, 4 runs |
| memory_search: tokens salida | 515 | 255 | -50.5% | tiktoken encode(text), 5 runs |
| memory_search: latencia p50 ms | 10.189 | 8.754 | -1.44 | JSON-RPC perf_counter, 5 runs |
| memory_search: latencia p95 ms | 17.806 | 15.113 | -2.69 | JSON-RPC perf_counter, 5 runs |
| memory_similar: tokens salida | 8 | 8 | +0.0% | tiktoken encode(text), 3 runs |
| memory_similar: latencia p50 ms | 8.256 | 6.652 | -1.60 | JSON-RPC perf_counter, 3 runs |
| memory_similar: latencia p95 ms | 9.667 | 7.592 | -2.08 | JSON-RPC perf_counter, 3 runs |
| plan_simple: tokens salida | 312 | 303 | -2.9% | tiktoken encode(text), 2 runs |
| plan_simple: latencia p50 ms | 509.868 | 479.7 | -30.17 | JSON-RPC perf_counter, 2 runs |
| plan_simple: latencia p95 ms | 717.588 | 573.59 | -144.00 | JSON-RPC perf_counter, 2 runs |

## Notas de metodologia
- Las cifras se miden sobre un proyecto fixture determinista y un binario `target/debug/ozymem-server`.
- Los tokens usan el tokenizer BPE real de tiktoken, no estimaciones `chars/4`.
- La seccion de memoria y la de telemetria miden comportamiento de esta corrida; no se extrapola a otros repositorios.
