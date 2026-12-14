# Ozygram Workspace - Agent Guide

## Workspace Overview
- `ozygram/`: Ozy memory engine, Rust crates (`ozymem-parser`, `ozymem-core`, `ozymem-cli`, `ozymem-server`), Python brain (`python/ozy-brain`: Dreamer RSI, outbox consumers, scanner).
- `crmnew/api-geofal-crm/`: FastAPI backend for Geofal CRM.
- `crmnew/crm-geofal/`: Next.js 16 App Router frontend dashboard.

Arquitectura histórica detallada (v1.3-v3.6): ver `docs/AGENT_ARCHITECTURE_HISTORY.md`. No cargar ese documento salvo que se necesite detalle de una capacidad concreta.

## Protocolo Obligatorio (Ozygram First)

### 1. Exploración, búsqueda y edición
- Para descubrir arquitectura o relaciones frontend/backend, seguir el flujo Grafo + AST:
  1. `ozy_context(action="task", query="<requisito o módulo>")` o `ozy_explore(action="search"|"route", ...)`.
  2. Trazabilidad de contratos: `ozy_graph(action="endpoint_dependents"|"incoming"|"impact", ...)`.
  3. Extracción quirúrgica: `ozy_get_symbol` o `ozy_context(action="file", lod="contracts")` / `ozy_view_skeleton`.
- `ozy_search_literal` NO es herramienta de exploración inicial. Usarlo solo para validar cadenas literales fijas (nombre exacto de tabla, ruta de API, rol) después de localizar el módulo con AST.
- Antes de editar un archivo, simular el cambio en RAM: `ozy_patch(action="simulate", ...)` o `ozy_refactor(action="simulate", ...)`. Solo aplicar tras `[STATUS: APPROVED: NO CONTRACT BREAKAGE]` o verificación equivalente.
- Validar sintaxis con `ozy_doctor(action="syntax", file_path="...")` (< 5 ms). Ejecutar `npm run type-check` una sola vez al final como prueba de humo, nunca en bucles de prueba y error.
- Prohibido `Select-String`, `findstr`, `dir /s` o `Get-ChildItem -Recurse` para buscar código en PowerShell (congela Windows). Usar `ozy_context`/`ozy_graph` o `rg -F`.
- Prohibido encadenar lecturas parciales del mismo archivo ("chunk sliding"). Si el archivo supera ~150 líneas, localizar el símbolo/bloque con AST y leer solo el rango necesario.
- Prohibido crear o ejecutar scripts ad-hoc de Python para reemplazar texto/código o inspeccionar Excel/XML. Usar las herramientas nativas.
- Al inspeccionar archivos, respetar las alertas `[ALERT: GOTCHA_PREVENTION]` inyectadas por `ozy_context`.

### 2. Planificación
- Tareas de planificación, auditoría de módulo, diseño arquitectónico, refactor multi-módulo o conexión frontend/backend: ejecutar `ozy_plan(goal="...")` en el primer turno y basar la secuencia de edición en su salida (orden topológico + blast radius).

### 3. Excel / OpenXML
- Inspección de `.xlsx`/`.xls`: usar `ozy_doctor(action="excel_data", file_path="...")`; nunca `openpyxl`/`pandas` ad-hoc.
- Error Excel `HRESULT 0x808c0002` o namespaces faltantes: ejecutar `ozy_doctor(action="templates", path="...", auto_fix=true)` y sanitizar namespaces en el backend (`sanitize_openxml_worksheet_text` / `clean_xml_namespaces`) antes de responder o guardar.
- Scaffolding de módulos de laboratorio: usar `ozy_doctor(action="scaffold_lab", source_module="<hermano>", target_module="<nuevo>", module_code="<SUxx>", module_title="<titulo>")`, nunca escribirlos desde cero.
- Para nuevos módulos de laboratorio, se recomienda particionar en subagentes Backend/OpenXML y Frontend/UI con contratos compartidos.

## Convenciones Activas
- SOLID, DRY, KISS. Cambios no destructivos: respaldar datos/archivos antes de modificaciones estructurales.
- Commits convencionales: `feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `perf:`.
- Cobertura mínima 80% con idempotencia y casos borde.
- Zero-Emoji: logs, tags, commits, Mermaid y salidas MCP usan badges textuales (`[ALERT: ...]`, `[STATUS: ...]`).
- Búsqueda literal exacta con `rg -F` o `grep_search` literal para símbolos/rutas; evitar regex frágiles.
- Memoria Git-first en `.ozy/memories/<kind>/*.md` (YAML frontmatter: `id`, `kind`, `topic_key`, `title`, `author`, `date`, `severity`, `applies_to`, `tags`). SQLite WAL en `.ozymem/memory.db`; grafo `memory_nodes`/`memory_edges`.
- Outbox resiliente (`app/services/outbox.py`) y migraciones SQL idempotentes (`ozy_doctor(action="audit_migrations")`).
- Evidencia antes de claims: usar telemetría/benchmarks con tokenizer real (`tiktoken`), no estimaciones `chars/4`.

## Tool Precedence Protocol (Native Ozygram First)
1. `ozy_patch(action="apply"|"simulate"|"replace_symbol")` / `ozy_refactor` > edición manual.
2. `ozy_plan(goal="...")` > plan manual a ciegas.
3. `ozy_context` / `ozy_explore` / `ozy_graph` > lectura masiva o grep.
4. `ozy_memory(action="search"|"save"|...)` para conocimiento persistente.
5. `ozy_doctor(action="status"|"code"|"audit_migrations"|"templates"|"syntax"|"excel_data")`.

Tools canónicos expuestos por defecto (6): `ozy_explore`, `ozy_refactor`, `ozy_plan`, `ozy_doctor`, `ozy_memory`, `ozy_read_blob`. Aliases legacy siguen disponibles bajo flag para compatibilidad.
