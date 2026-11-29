//! Bases in the window: the views, the filter editor and the map. What a base is, reads and
//! computes is the core's (`notes_core::bases`).
pub use notes_core::bases::*;
// for the views, which take these from here
use expr::Env;
use yaml_rust2::Yaml;
use yaml_rust2::yaml::Hash;
pub mod filter_ui;
pub mod map;
pub mod ui;
