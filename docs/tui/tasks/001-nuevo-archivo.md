# 001 — Nuevo archivo vacío (Ctrl+Alt+N)

**Modelo sugerido:** gpt-6.1-sol, esfuerzo medium (función acotada que toca core y TUI).

## Objetivo

UI_SPEC §6 define «Nuevo archivo vacío — Ctrl+Alt+N». Hoy solo existe «Nueva carpeta» (F7).
Agrega la acción equivalente para archivos, reutilizando el mismo flujo de diálogo.

## Alcance

1. **Core — `crates/tlacuache-tui-core/src/fs/ops_runner.rs`**: función
   `pub fn create_file(parent: &Path, name: &str) -> Result<PathBuf, String>`, análoga a
   `create_dir`:
   - valida el nombre con `validate_name`;
   - si ya existe algo con ese nombre (archivo, carpeta o enlace, incluso roto) devuelve
     `Err("ya existe «nombre»")` y **no** toca lo existente; créalo de forma atómica
     (`OpenOptions::create_new`), no con comprobar-y-luego-crear;
   - crea un archivo de 0 bytes y devuelve su ruta.
2. **Keymap — `crates/tlacuache-tui-core/src/keymap.rs`**: nueva `Action::NewFile`
   - nombre para `[keys]`: `new_file`;
   - atajo por defecto: `Ctrl+Alt+N`;
   - descripción: «Nuevo archivo vacío»; mismo grupo que `NewDirectory` («Archivos»);
   - inclúyela en la lista de todas las acciones para que aparezca en la ayuda F1.
3. **TUI — `crates/tlacuache-tui/src/app.rs` y `ui/dialogs.rs`**:
   - `InputPurpose::NewFile(PathBuf)` (carpeta donde se crea);
   - `App::request_new_file`, igual que `request_mkdir`: título «Nuevo archivo», texto
     «Nombre del nuevo archivo en <ruta corta>»;
   - al enviar: llama a `ops_runner::create_file`; si va bien, cierra el diálogo, refresca los
     paneles y deja el cursor sobre el archivo nuevo (como hace Mkdir); si falla, muestra el error
     en la barra de estado y deja el diálogo abierto;
   - despacho en `App::run_action`.

Fuera de alcance: plantillas de archivo, abrir el archivo en un editor, cambios en el header,
cambios en `docs/`.

## Criterios de aceptación

- `Ctrl+Alt+N` abre el diálogo; Enter con «notas.txt» crea `notas.txt` vacío en la carpeta del
  panel activo y lo selecciona.
- Un nombre existente, vacío, `.`/`..` o con `/` muestra un error y no crea ni modifica nada.
- `new_file = "Ctrl+Alt+F"` en `[keys]` remapea la acción (lo cubre el mecanismo existente; agrega
  una prueba del parseo/round-trip del nombre si las demás acciones la tienen).
- La acción aparece en la ayuda F1 en el grupo «Archivos».

## Pruebas requeridas

- Core: `create_file` crea un archivo vacío; rechaza nombre existente (archivo, carpeta y enlace
  simbólico roto) sin modificarlo; rechaza nombres inválidos.
- Keymap: `Ctrl+Alt+N` resuelve a `NewFile` por defecto; `new_file` es un nombre válido en config.
- `cargo test --offline` en verde.
