mod activity;
mod adoption;
pub mod agent_programs;
#[cfg(test)]
mod alone;
#[cfg(unix)]
pub mod app_socket;
#[cfg(unix)]
pub mod app_start;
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
pub mod core_state;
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
pub mod profile_lock;
mod prompts;
#[cfg(unix)]
pub mod release;
pub mod replies;
mod scope;
mod session_name;
pub mod settings;
pub mod spoken;
pub mod vessel_overview;
pub mod vessel_socket;
pub mod vessel_type;
pub mod voyager_adapter;
pub mod voyager_agent;
pub mod voyager_binding;
pub mod voyager_command;
mod voyager_handoff;
mod voyager_start;
pub mod workspace;

#[cfg(test)]
mod dock_tests;
#[cfg(test)]
mod tests;

pub mod wire;

pub mod core_shapes {
    typify::import_types!("core-schema.json");
}

mod audio_io;
mod http1;
pub mod omni;
mod silero;
pub mod speech;
pub mod voice_adapter;
pub mod voice_layer;
pub mod voice_parts;
mod voice_pieces;
pub mod voice_reply;
pub mod voice_settings;
mod voice_speaker;
pub mod voice_talk_over;

use diagnostics as typing_trace;
