//! P2P network layer of P2P Academic & Book Commons (Milestone 4).
//! Implemented in `node`; wire types live in `abc-protocol`.

#![forbid(unsafe_code)]

pub mod codec;
pub mod node;

pub use node::{spawn_node, NodeConfig, NodeHandle, PreservationPassReport};
