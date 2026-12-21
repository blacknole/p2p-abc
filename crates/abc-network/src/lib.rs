//! P2P network layer of P2P Academic & Book Commons (Milestone 4).
//! Implemented in `node`; wire types live in `abc-protocol`.

#![forbid(unsafe_code)]

pub mod codec;
pub mod connect_code;
pub mod node;

pub use connect_code::{decode_connect_code, encode_connect_code, parse_node_address};

pub use libp2p::{Multiaddr, PeerId};
pub use node::{
    spawn_node, NetworkTitleHit, NodeConfig, NodeHandle, PreservationPassReport, TrackerPeerHit,
};
