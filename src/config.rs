use std::net::ToSocketAddrs;
use std::net::{SocketAddr, SocketAddrV4};
use std::sync::LazyLock;

pub struct Config {
    pub compose_project: String,
    pub tests_folder: String,
    pub results_folder: String,
    pub simulator_ips: Vec<SocketAddrV4>,
    pub num_floors: usize,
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
    }
});
