# Implementation Plan — Tlacuache TUI v0.1

## Core Crate (tlacuache-tui-core) - Pure Logic, No TUI Dependencies

### 1. Data Models and Basic Types
- [ ] `src/entry.rs` - FileEntry struct with metadata (name, size, dates, type, hidden flag)
- [ ] `src/sort.rs` - Natural sorting, directories first
- [ ] `src/filter.rs` - Quick filter (substring, case-insensitive, accent-insensitive)
- [ ] `src/age.rs` - Relative age calculation with color buckets
- [ ] `src/history.rs` - Back/forward history per tab
- [ ] `src/config.rs` - TOML configuration loading, defaults, merging
- [ ] `src/keymap.rs` - Action to keycode mapping, configurable
- [ ] `src/shell.rs` - Safe shell escaping for paths (POSIX single quotes)
- [ ] `src/theme.rs` - Theme loading from TOML, color structs
- [ ] `src/filetype.rs` - MIME type to category/icon mapping

### 2. Core Systems
- [ ] `src/ops/mod.rs` - Operation model (Copy, Move, Trash, Delete, Mkdir, Rename)
  - [ ] `src/ops/operation.rs` - Operation struct with state and progress
  - [ ] `src/ops/queue.rs` - Operation queue (FIFO, configurable concurrency)
  - [ ] `src/ops/journal.rs` - For undo functionality
  - [ ] `src/ops/resolver.rs` - Conflict resolution dialogs

### 3. Filesystem Access
- [ ] `src/fs/listing.rs` - Async directory listing (Gio or std::fs fallback)
- [ ] `src/fs/volumes.rs` - Volume/mount point detection (Gio or /proc/self/mounts)
- [ ] `src/fs/ops_runner.rs` - Execute operations with progress reporting

### 4. Preview Systems (Logic Only)
- [ ] `src/preview/text.rs` - Text preview with size limits
- [ ] `src/preview/markdown.rs` - Markdown to plain text conversion (logic)
- [ ] `src/preview/image.rs` - Image metadata extraction
- [ ] `src/preview/media.rs` - Video/audio metadata extraction
- [ ] `src/preview/pdf.rs` - PDF text extraction logic

### 5. Advanced Features (Logic Only)
- [ ] `src/search/mod.rs` - Recursive search by name/content
- [ ] `src/bulk_rename/mod.rs` - Regex-based renaming with preview
- [ ] `src/thumbnail/mod.rs` - Thumbnail generation and caching logic
- [ ] `src/notes/mod.rs` - Folder notes (.tlacuache-notes.md) logic

## TUI Crate (tlacuache-tui) - Ratatui/Crossterm Presentation Layer

### 1. Application Framework
- [ ] `src/app.rs` - Global state, configuration, theme management
- [ ] `src/event_handler.rs` - Crossterm event to action translation
- [ ] `src/layout.rs` - Screen layout: sidebar, panels, header

### 2. UI Components
- [ ] `src/ui/sidebar.rs` - Sidebar with volumes, places, favorites
- [ ] `src/ui/tab_page.rs` - Tab content: path bar, view, history
- [ ] `src/ui/path_bar.rs` - Breadcrumb + editable path (Ctrl+L)
- [ ] `src/ui/views/` - Different view implementations
  - [ ] `src/ui/views/miller_view.rs` - Column Miller view
  - [ ] `src/ui/views/list_view.rs` - Detailed list view (ColumnView equivalent)
  - [ ] `src/ui/views/icons_view.rs` - Icon grid view
- [ ] `src/ui/preview.rs` - Preview dispatcher (text, image, media, etc.)
- [ ] `src/ui/details.rs` - File details panel
- [ ] `src/ui/terminal.rs` - Embedded terminal (portable-pty + OSC 7)
- [ ] `src/ui/ops_panel.rs` - Operations progress panel
- [ ] `src/ui/theme_manager.rs` - Apply theme to Ratatui styles, generate Syntect theme
- [ ] `src/ui/dialogs/` - Modal dialogs
  - [ ] `src/ui/dialogs/confirm.rs` - Confirmation dialogs
  - [ ] `src/ui/dialogs/progress.rs` - Progress dialog
  - [ ] `src/ui/dialogs/bulk_rename.rs` - Bulk rename preview dialog

## Configuration and Resources

### 1. Default Configuration
- [ ] `src/config_default.toml` - Commented template config

### 2. Default Theme
- [ ] `resources/themes/nord.toml` - Default Nord theme

## Testing
- [ ] Unit tests for all core modules
- [ ] Integration tests for filesystem operations
- [ ] Basic TUI rendering tests (if possible)

## Installation Scripts
- [ ] `scripts/install-local.sh` - Install to ~/.local/bin
- [ ] `scripts/check-theme-contrast.py` - Theme validation script

## Key Milestones for v0.1 "lo uso a diario en la terminal"
1. Basic file listing and navigation in single panel
2. Dual panel toggle (F3)
3. Terminal embedded in panel (F4) with basic sync
4. File operations (copy/move/delete/create/rename)
5. Operations queue with progress
6. Sidebar with places and favorites
7. Basic preview (text only)
8. Configuration persistence
9. Basic keyboard shortcuts working

## Parallel Implementation Strategy

I will delegate different components to autonomous coding agents to work in parallel:

**Agent 1 (Claude Code)**: Core data models and filesystem listing
- entry.rs, sort.rs, filter.rs, age.rs, history.rs
- fs/listing.rs, fs/volumes.rs

**Agent 2 (OpenCode)**: Core systems and configuration
- config.rs, keymap.rs, shell.rs, theme.rs, filetype.rs
- ops/ (operation, queue, journal, resolver)
- fs/ops_runner.rs

**Agent 3 (Codex)**: TUI framework and basic UI
- app.rs, event_handler.rs, layout.rs
- ui/sidebar.rs, ui/tab_page.rs, ui/path_bar.rs
- ui/views/miller_view.rs (start with basic list view)

**Agent 4 (Hermes Agent Orchestration)**: Preview, terminal, and integration
- ui/preview.rs (text preview first)
- ui/terminal.rs (basic PTY)
- Integration testing and basic operations

After these agents complete their initial work, I will review, integrate, and then have them work on remaining components and polishing.