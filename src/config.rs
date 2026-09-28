use crate::protocol::ElevatorState;
use clap::Parser;
use std::net::ToSocketAddrs;
use std::net::{SocketAddr, SocketAddrV4};
use std::sync::LazyLock;

fn parse_simulator_ip(addr: &str) -> Result<SocketAddrV4, String> {
    let addr = addr.trim();
    // Resolves hostnames via DNS
    addr.to_socket_addrs()
        .map_err(|e| format!("Could not resolve '{addr}': {e}"))?
        .find_map(|s| {
            if let SocketAddr::V4(v4) = s {
                Some(v4)
            } else {
                None
            }
        })
        .ok_or_else(|| format!("No IPv4 address found for '{addr}'"))
}

#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
pub struct Config {
    #[arg(long, env = "COMPOSE_PROJECT_NAME")]
    pub compose_project: String,

    /// Path to folder containing tests
    #[arg(long, env = "TESTS_FOLDER", default_value = "fat_tests")]
    pub tests_folder: String,

    /// Path to result output folder
    #[arg(long, env = "RESULTS_FOLDER", default_value = "results")]
    pub results_folder: String,

    /// List of simulator IP-addresses
    #[arg(long, env = "SIMULATOR_IPS", value_delimiter = ',', value_parser = parse_simulator_ip)]
    pub simulator_ips: Vec<SocketAddrV4>,

    #[arg(long, env = "NUM_FLOORS")]
    pub num_floors: usize,

    /// Should test output log [`ElevatorState`]
    #[arg(long, env = "OUTPUT_VERBOSE", default_value_t = false)]
    pub verbose: bool,

    /// Maximum retries to restart a crashed elevator
    #[arg(long, env = "MAX_RETRIES", default_value_t = 2)]
    pub max_retries: u32,

    /// Minimum duration for a door to stay open
    #[arg(long, env = "DOOR_OPEN_MIN_DURATION", default_value_t = 2800)]
    pub door_open_min_duration_millis: u128,

    /// Specific test name to run. If omitted, runs all tests.
    #[arg(short, long)]
    pub test_name: Option<String>,
}

pub static CONFIG: LazyLock<Config> = LazyLock::new(|| {
    // Load .env file
    dotenvy::dotenv().ok();
    Config::parse()
});

impl Config {
    #[must_use]
    /// Used to skip serializing when verbose is not enabled
    pub fn is_not_verbose(_state: &ElevatorState) -> bool {
        !CONFIG.verbose
    }
}
