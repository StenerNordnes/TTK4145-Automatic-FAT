pub mod config;
pub mod elevator;
pub mod fat;
pub mod harness;
pub mod network;
pub mod protocol;
pub mod runner;
pub mod trace;

/// Port on extended simulator for command injections and state observations. 
/// Defined in [`simulator/Dockerfile`]
pub const SIMULATOR_EXTERNAL_PORT: u16 = 12346;
