use std::{net::SocketAddrV4, sync::LazyLock};
pub mod connection;
pub mod network;
pub mod parser;
pub mod protocol;
pub mod trace;

pub const SIMULATOR_EXTERNAL_PORT: u16 = 12346;

pub struct Config {
    pub compose_project: String,
    pub tests_folder: String,
    pub simulator_ips: Vec<SocketAddrV4>,
    pub num_floors: usize,
}

pub static CONFIG: LazyLock<Config> = LazyLock::new(|| {
    // Load .env file
    dotenvy::dotenv().ok();

    Config {
        compose_project: std::env::var("COMPOSE_PROJECT")
            .expect("COMPOSE_PROJECT env variable not set"),
        tests_folder: std::env::var("TESTS_FOLDER").unwrap_or_else(|_| "fat_tests".to_string()),
        simulator_ips: std::env::var("SIMULATOR_IPS")
            .expect("SIMULATOR_IPS environment variable must be set")
            .split(',')
            .map(|ip| {
                ip.trim()
                    .parse::<SocketAddrV4>()
                    .expect("Could not parse IP")
            })
            .collect(),
        num_floors: std::env::var("NUM_FLOORS")
            .expect("NUM_FLOORS environment variable must be set")
            .parse::<usize>()
            .expect("Could not parse NUM_FLOORS as usize"),
    }
});
