# Identidad visual — Tlacuache TUI

Esta guía define los elementos de marca que deben mantenerse consistentes en toda la documentación, materiales promocionales y la interfaz de usuario de Tlacuache TUI (y, por extensión, de la versión GUI cuando corresponda). Se basa en la marca establecida para el proyecto Tlacuache Browser.

## Logo

### Versiones disponibles

- **Logotipo completo** (`logo-app.svg`): la palabra "Tlacuache" en tipografía personalizada junto con el símbolo del tlacuache (opossum) estilizado.
- **Logotipo mono** (`logo-mono-prompt.svg`): solo el símbolo, útil para favicons, iconos de aplicaciones en entornos minimalistas.
- **Lockup horizontal** (`lockup-horizontal-dark.svg` y `lockup-horizontal-light.svg`): logotipo completo acompañado del eslogan "Gestor de archivos para Linux" (o su traducción según contexto), en variantes para fondo oscuro y claro.
- **Lockup consola** (`lockup-consola.svg`): versión optimizada para mostrar en terminales de ancho reducido (símbolo + texto en una línea).

### Uso

- El logotipo completo se usa en encabezados de documentación, pantallas de presentación, materiales de marketing.
- El logotipo mono se usa como favicon del sitio web, en botones de la UI que lanzan la aplicación, y en contextos donde el espacio es muy limitado.
- Los lockups se usan en presentaciones, posters y documentación donde se quiere mostrar tanto el nombre como el propósito del proyecto de forma compacta.
- **No** alterar los colores, proporciones o elementos del logo. Siempre usar los archivos SVG proporcionados.
- Si se necesita una versión rasterizada, exportar desde el SVG a PNG en múltiplos de 24px (24, 48, 96, 192) para asegurar nitidez en diferentes densidades de pantalla.

## Tipografía

### Texto de interfaz (UI)

- **Predeterminada**: la tipografía sans-serif del sistema (ej. `system-ui`, `sans-serif` en CSS).
- En la versión TUI, se usa la fuente monoespaciada configurada por el usuario (o la del tema) para todo el texto mostrado en la terminal, ya que las TUI están limitadas a lo que la terminal puede renderizar.
- En documentación y sitios web, se puede usar:
  - **Encabezados**: `JetBrains Mono Bold` o cualquier sans-serif geométrico.
  - **Cuerpo**: `JetBrains Mono` o `Source Code Pro` para bloques de código y datos técnicos; `Inter`, `Lato` o `Open Sans` para prose general.

### Tipografía monoespaciada recomendada

El proyecto asume que el usuario tendrá una fuente monoespaciada de buena calidad instalada. Se sugiere fuertemente una de las siguientes (todas con licencia libre):

- **[JetBrains Mono](https://www.jetbrains.com/lp/mono/)** (SIL Open Font License 1.1) – usada por defecto en los temas y capturas de pantalla.
- [Fira Code](https://github.com/tonsky/FiraCode) (MIT) – con ligaduras populares para programación.
- [Hack](https://sourcefoundry.org/hack/) (MIT) – diseñada específicamente para código fuente.
- [IBM Plex Mono](https://github.com/IBM/plex) (SIL Open Font License 1.1)
- [Cascadia Code](https://github.com/microsoft/CascadiaCode) (MIT) – desarrollada por Microsoft para Windows Terminal.

En la documentación, cuando se muestre una captura de pantalla de la TUI, se asumirá que se usa JetBrains Mono a menos que se indique lo contrario.

## Paleta de marca

Los colores de la marca se derivan del tema **Nord** (predeterminado) pero se pueden resumir en:

- **Azul norte** (`#88C0D0`) – usado en acentos, enlaces y elementos interactivos.
- **Gris ártico** (`#D8DEE9`) – texto principal sobre fondos oscuros.
- **Nevada polar** (`#2E3440`) – fondo principal en modo oscuro.
- **Aurora verde** (`#A3BE8C`) – usato para indicar éxito, operaciones completadas, estados positivos.
- **Aurora roja** (`#BF616A`) – usado para errores, advertencias y elementos de peligro.

Estos colores aparecen en el logo (el símbolo del tlacuache suele ser `#88C0D0` sobre fondo `#2E3440`).

## Voz y tono

### En la interfaz de usuario

- Los mensajes deben ser **claros, concisos y útiles**.
- Evitar jerga técnica innecesaria; cuando sea necesario un término técnico, ofrecer una explicación breve o un enlace a documentación.
- Usar el **imperativo amable** para acciones: "Guardar cambios", "Actualizar vista", "Reintentar operación".
- Los mensajes de error deben explicar **qué salió mal** y **cómo solucionarlo** si es posible.
- Los toast (mensajes temporales) deben durar entre 3 y 5 segundos, salvo que requieran interacción (ej. "Operación cancelada. Pulse Enter para reintentar").
- La documentación y los mensajes en pantalla están escritos principalmente en **español** (idioma primario del proyecto), pero se estructura para facilitar traducciones futuras (i18n).

### En documentación y comunicaciones oficiales

- Mantener un tono **didáctico y accesible**, asumiendo que el lector puede ser un usuario intermedio de Linux pero no necesariamente un experto en Rust o desarrollo de TUI.
- Usar ejemplos concretos y capturas de pantalla (o ascii-art cuando corresponda) para ilustrar conceptos.
- Preferir la voz activa: "El usuario puede cambiar de panel con Tab" en lugar de "Se puede cambiar de panel con Tab".
- Al referirse al proyecto, usar **"Tlacuache TUI"** para distinguirlo de la versión GUI cuando sea necesario; en contextos donde se habla de funcionalidades comunes a ambas versiones, usar simplemente **"Tlacuache"**.

## Uso en materiales de terceros

- Se permite y se fomenta el uso de los logos y materiales de marca en:
  - Artículos de blog, reseñas y videos que hablen de Tlacuache TUI o Tlacuache Browser.
  - Presentaciones en conferencias o meetups.
  - Materiales educativos (tutoriales, cursos, etc.).
- **No** se permite:
  - Usar los logos en contextos que impliquen endorsamiento o afiliación sin permiso explícito (ej. afirmar que otro producto es "oficialmente recomendado por Tlacuache" sin acuerdo).
  - Alterar los logos (colores, formas, proporciones) excepto para escalarlos uniformemente.
  - Usar los logos en materiales ofensivos, discriminatorios o ilegales.

## Archivos de referencia

Los archivos SVG mencionados se encuentran en el repositorio bajo:
- `branding/logo-app.svg`
- `branding/logo-mono-prompt.svg`
- `branding/lockup-horizontal-dark.svg`
- `branding/lockup-horizontal-light.svg`
- `branding/lockup-consola.svg`
- `branding/concepts/` (bosquejos y exploraciones de diseño, no para uso directo en producción)

Para obtener los archivos en formato PNG o en otras resoluciones, generar a partir de los SVG con una herramienta como `inkscape` o `rsvg-convert`:
```bash
rsvg-convert branding/logo-app.svg -w 256 -h 256 -o logo-app-256px.png
```