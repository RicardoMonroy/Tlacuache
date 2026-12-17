# AGENTS.md — Tlacuache TUI

Instrucciones para agentes de programación (Codex) que implementan tareas en este repositorio.
La planificación y la revisión las hace otro agente; tu trabajo es implementar **exactamente** el
brief de la tarea, con pruebas, y dejar el árbol listo para revisión.

## Proyecto

Gestor de archivos de doble panel para la terminal, en Rust (ratatui 0.28 + crossterm 0.28).

- `crates/tlacuache-tui-core/`: lógica pura, sin dependencias de UI (config, keymap, ordenamiento,
  filtro, historial, `fs/ops_runner.rs` para operaciones de archivos, `preview/`).
- `crates/tlacuache-tui/`: presentación (`app.rs` estado y despacho de acciones, `layout.rs`,
  `keys.rs` crossterm→`Key`, `ui/` paneles, diálogos, vista previa, ayuda F1, cola de operaciones).
- Especificación: `docs/UI_SPEC.md` (comportamiento y atajos), `docs/ARCHITECTURE.md`,
  `docs/DECISIONS.md` (ADRs). Si el brief y la spec chocan, manda el brief; menciónalo en tu resumen.
- Briefs de tareas: `docs/tasks/NNN-*.md`.

## Comandos

El sandbox no tiene red: usa siempre `--offline`.

```bash
cargo build --offline
cargo test --offline
```

No agregues dependencias nuevas (no se pueden descargar). Si crees que hacen falta, dilo en tu resumen.

## Convenciones

- Código, nombres y comentarios en **inglés**; textos visibles en la UI en **español** (con acentos).
- Imita el estilo del código vecino: densidad de comentarios, nombres, manejo de errores
  (`anyhow` en la app, `Result<_, String>` en helpers simples de `ops_runner`).
- La lógica va en el core con pruebas unitarias (`tempfile` para el sistema de archivos); el crate
  TUI solo conecta y dibuja.
- Atajos: se definen en `Action` / `default_bindings` de `crates/tlacuache-tui-core/src/keymap.rs`
  y se despachan en `App::run_action`. **Nunca** asignes una letra sin Ctrl/Alt como atajo por
  defecto: escribir letras activa el filtro rápido (UI_SPEC §6). Toda acción nueva necesita nombre
  snake_case para `[keys]`, descripción en español y grupo para la ayuda F1.
- Errores de operaciones de archivos: se muestran con `App::set_status`; un diálogo de texto se
  queda abierto si el nombre es inválido.
- Nunca escribas texto de archivos en la terminal sin sanear (ver `preview::text::sanitize_line`).

## Definición de terminado

1. Lo que pide el brief, con sus criterios de aceptación.
2. `cargo test --offline` en verde, con pruebas nuevas para la lógica nueva.
3. `cargo build --offline` sin advertencias nuevas en los archivos que tocaste.
4. **No hagas commits ni cambies de rama**; deja los cambios en el árbol de trabajo.
5. No toques archivos fuera del alcance del brief (ni `docs/`, salvo que el brief lo pida).
6. Termina con un resumen breve en español: qué cambiaste (archivos), cómo lo probaste, y cualquier
   duda o desviación del brief.
