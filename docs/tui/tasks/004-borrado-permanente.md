# 004 — Borrado permanente (Shift+Supr) con confirmación

**Modelo sugerido:** gpt-6.1-sol, esfuerzo medium (reutiliza la cola y los diálogos existentes,
pero es una operación destructiva: el cuidado importa más que la cantidad de código).

## Objetivo

ADR-007 y UI_SPEC §6: `Shift+Supr` borra permanentemente los elementos marcados (o el que está bajo
el cursor), **siempre** tras una confirmación explícita que muestra cuántos archivos y cuánto
ocupan. Hoy `Action::Delete` (`Shift+Supr`) solo muestra «El borrado permanente aún no está
disponible».

## Diseño

1. **Core — `crates/tlacuache-tui-core/src/fs/ops_runner.rs`**:
   - Nueva variante `OpRequest::Delete { sources }` (con `kind()` → `OperationKind::Delete` y
     `sources()`), ejecutada por la misma cola (`run`/`spawn`).
   - Borrado recursivo **propio** (no `remove_dir_all` de una sola llamada) para poder: revisar la
     cancelación entre archivos, reportar progreso por archivo (`completed_files`/`completed_bytes`
     usando `tree_size` como total) y seguir con los demás elementos si uno falla (el error va a
     `OpReport::errors`, igual que en copiar).
   - **Nunca seguir enlaces simbólicos**: un enlace se borra como enlace (`symlink_metadata`), aunque
     apunte a una carpeta; el destino queda intacto.
   - Salvaguardas, rechazadas con error y sin tocar nada: la raíz `/`, la carpeta personal
     (`$HOME`) o cualquiera de sus ancestros, y rutas vacías o relativas.
   - Si se cancela a la mitad, lo ya borrado queda borrado (no hay vuelta atrás); el reporte lo
     indica con `cancelled`.
2. **Confirmación — `ui/dialogs.rs` y `app.rs`**:
   - `App::request_delete` (despachado desde `Action::Delete`): toma los `operation_targets()`; si
     no hay nada, «No hay nada seleccionado».
   - Diálogo de confirmación **peligroso**, distinto del normal: borde y título en rojo, título
     «Borrar permanentemente», texto «¿Borrar permanentemente «nombre»?» o «… N elementos?», una
     línea con el total («12 archivos · 3.4 MB») y «Esta acción no se puede deshacer.».
   - El total se calcula con `tree_size` **en un hilo aparte** (una carpeta enorme no debe congelar
     la UI): mientras tanto se muestra «Calculando tamaño…» y el diálogo se actualiza al terminar.
     Se puede confirmar antes de que acabe el cálculo.
   - **Enter no confirma** en este diálogo (evita borrar por reflejo): solo `s`/`S` confirma;
     `Esc`, `n`/`N` y Enter cierran sin hacer nada. La línea de ayuda lo dice: «S borrar · Esc
     cancelar». El diálogo normal no cambia.
   - Al confirmar: limpia las marcas y encola `OpRequest::Delete`.
   - El borrado permanente **ignora** `general.confirm_trash`: siempre pide confirmación.
3. **Cola y mensajes — `ui/ops_panel.rs`**: verbo «Borrando» en la línea de progreso y
   resumen «Borrados: N elementos» (con omitidos/errores/cancelado como las demás operaciones).
   Al terminar, los paneles se refrescan como ya ocurre.

## Fuera de alcance

Deshacer, vaciar la papelera, borrar dentro de archivos comprimidos.

## Criterios de aceptación

- `Shift+Supr` sobre un archivo, una carpeta con contenido y varios marcados muestra el diálogo
  rojo con conteo y tamaño correctos; `s` borra; `Esc`/`n`/Enter no borran nada.
- Un enlace simbólico a una carpeta se borra sin tocar la carpeta destino.
- Intentar borrar `$HOME` o `/` (por ejemplo, desde el panel en `/home`) no borra nada y muestra el
  error.
- Con un archivo sin permiso de borrado entre varios, se borran los demás y se reporta el error.
- La UI sigue respondiendo mientras se calcula el tamaño de una carpeta grande.

## Pruebas requeridas

- Core (con `tempfile`): borra archivo, carpeta anidada y varios; enlace a carpeta borra solo el
  enlace; salvaguardas de `/`, `$HOME` y ancestros (sin borrar nada: usa rutas que la salvaguarda
  debe rechazar antes de tocar el disco); error parcial por permisos (carpeta padre `chmod 555`,
  restaurando al final) continúa con el resto; cancelación entre archivos.
- Diálogo: Enter/Esc/n no confirman, `s` sí; el total aparece cuando llega el cálculo.
- App: `Shift+Supr` → `s` borra y refresca el panel; con `confirm_trash = false` igual pide
  confirmación.
- `cargo test --offline` en verde.
