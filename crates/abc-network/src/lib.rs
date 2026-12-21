//! P2P network layer of P2P Academic & Book Commons (Milestone 4).
//! Implemented in `node`; wire types live in `abc-protocol`.

#![forbid(unsafe_code)]

pub mod codec;
pub mod node;

pub use libp2p::{Multiaddr, PeerId};
pub use node::{
    spawn_node, NetworkTitleHit, NodeConfig, NodeHandle, PreservationPassReport, TrackerPeerHit,
};
