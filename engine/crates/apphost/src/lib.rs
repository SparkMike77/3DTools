//! The window side shared by the 3DTools programs (3DTools and 3DTools FigureBuilder): the
//! engine process each window starts (the same program run with `--engine`), file dialogs,
//! questions, reading and writing files, and unsaved work kept safe.
//!
//! The commands are listed in each program's `tauri::generate_handler!` by path
//! (`apphost::engine_call`, ...). Meshes and projects cross as JSON text in raw request and
//! response bodies, with arrays in base64, so nothing large is parsed here.

pub mod cmd;
pub mod engine;
pub mod native;
pub mod recovery;

pub use cmd::{body, header, path_text, percent_decode, pick_one, save_as};
pub use engine::Engine;
pub use recovery::Recovery;
