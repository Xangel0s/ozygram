# Ozygram Evidence Report (AHORA vs DESPUES)

- ANTES: `scripts/evidence_baseline.json` (2026-12-14T20:42:35Z)
- DESPUES: `scripts/evidence_after.json` (2026-12-15T14:22:57Z)
- Tokenizer: tiktoken `cl100k_base` (BPE real)

| Metrica | Ahora | Despues | Delta | Metodo |
| :--- | ---: | ---: | ---: | :--- |
| Tokens fijos AGENTS.md | 8488 | 855 | -89.9% | tiktoken encode(AGENTS.md) |
| Tokens fijos tools/list (6 tools) | 1352 | 943 | -30.3% | tiktoken encode(JSON result) |
| Coste fijo combinado por turno | 9840 | 1798 | -81.7% | AGENTS + tools/list |
| doctor_syntax: tokens salida | 85 | 85 | +0.0% | tiktoken encode(text), 5 runs |
