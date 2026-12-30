mod activity;
mod adoption;
pub mod agent_programs;
#[cfg(test)]
mod alone;
#[cfg(unix)]
pub(crate) mod app_socket;
#[cfg(unix)]
pub mod app_start;
pub mod bus;
mod canvas;
pub mod change_sentence;
pub mod chat;
pub mod client;
pub mod content;
pub mod context;
pub mod core;
mod core_endpoint;
#[cfg(test)]
mod core_session;
pub mod core_shapes;
pub(crate) mod core_state;
pub mod diagnostics;
mod families;
pub mod folders;
mod front_door;
#[cfg(unix)]
pub mod install;
pub mod launch;
mod layout_parts;
mod layout_store;
pub mod observation;
mod offered;
mod panels;
mod profile_agents;
pub(crate) mod profile_lock;
mod prompts;
#[cfg(unix)]
pub mod release;
pub mod replies;
mod scope;
mod session_name;
pub(crate) mod settings;
pub(crate) mod spoken;
pub mod vessel_overview;
pub mod vessel_socket;
pub(crate) mod vessel_type;
pub mod voyager;
pub mod voyager_adapter;
pub mod workspace;

#[cfg(test)]
mod dock_tests;
#[cfg(test)]
mod tests;

pub mod wire;

pub mod voice;
