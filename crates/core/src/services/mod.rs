//! Domain rules shared by the desktop and helper. Commands own admission and
//! supply connections and other I/O dependencies to services (Req 6, 8, 15).

pub mod agent_tags;
pub mod classification;
pub mod dashboard;
pub mod data_path;
pub mod evaluation;
pub mod folder;
pub mod media;
pub mod network_safety;
pub mod portable;
pub mod prompt;
pub mod prompt_type;
pub mod reference;
pub mod rules;
pub mod security;
pub mod settings;
pub mod sync;
pub mod updater;
pub mod version;
pub mod window;
