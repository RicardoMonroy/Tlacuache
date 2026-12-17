//! Preview content loading (logic only, no rendering)

pub mod external;
pub mod text;

pub use text::{PreviewContent, TextPreview, load_preview};
