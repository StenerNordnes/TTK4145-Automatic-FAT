use crate::protocol::ElevatorState;
use std::net::ToSocketAddrs;
use std::net::{SocketAddr, SocketAddrV4};
use std::sync::LazyLock;

pub struct Config {
    pub compose_project: String,
    /// Path to folder containing tests
    pub tests_folder: String,
    /// Path to result output folder
    pub results_folder: String,
    /// List of simulator IP-addresses
    pub simulator_ips: Vec<SocketAddrV4>,
    pub num_floors: usize,
    /// Should test output log [`ElevatorState`]
    pub verbose: bool,
    /// Maximum retries to restart a crashed elevator
    pub max_retries: u32,
    /// Minimum duration for a door to stay open
    pub door_open_min_duration_millis: u128,
}

pub static CONFIG: LazyLock<Config> = LazyLock::new(|| {
    // Load .env file
    dotenvy::dotenv().ok();

    Config {
        compose_project: std::env::var("COMPOSE_PROJECT_NAME")
            .expect("COMPOSE_PROJECT_NAME env variable not set"),
        tests_folder: std::env::var("TESTS_FOLDER").unwrap_or_else(|_| "fat_tests".to_string()),
        results_folder: "results".to_string(),
        simulator_ips: std::env::var("SIMULATOR_IPS")
            .expect("SIMULATOR_IPS environment variable must be set")
            .split(',')
            .map(|addr| {
                let addr = addr.trim();
                // Resolves hostnames via DNS
                addr.to_socket_addrs()
                    .unwrap_or_else(|e| panic!("Could not resolve '{addr}': {e}"))
                    .find_map(|s| {
                        if let SocketAddr::V4(v4) = s {
                            Some(v4)
                        } else {
                            None
                        }
                    })
                    .unwrap_or_else(|| panic!("No IPv4 address found for '{addr}'"))
            })
            .collect(),
        num_floors: std::env::var("NUM_FLOORS")
            .expect("NUM_FLOORS environment variable must be set")
            .parse::<usize>()
            .expect("Could not parse NUM_FLOORS as usize"),
        verbose: std::env::var("OUTPUT_VERBOSE")
            .unwrap_or_else(|_| "false".to_string())
            .parse::<bool>()
            .expect("Could not parse OUTPUT_VERBOSE as boolean"),
        max_retries: std::env::var("MAX_RETRIES")
            .unwrap_or_else(|_| "2".to_string())
            .parse::<u32>()
            .expect("Could not parse MAX_RETRIES as u32"),
        door_open_min_duration_millis: 2800,
    }
});

impl Config {
    #[must_use]
    /// Used to skip serializing when verbose is not enabled
    pub fn is_not_verbose(_state: &ElevatorState) -> bool {
        !CONFIG.verbose
    }
}
