//! glassd library: the parts of the daemon that are testable without a camera.
//!
//! [`server::Server`] owns the listening `SOCK_SEQPACKET` socket and fans each published
//! [`glass_proto::Packet`] out to every connected client without ever blocking the caller.

pub mod server;

pub use server::{PublishStats, Server};
