use std::{net::SocketAddrV4, sync::LazyLock};
pub mod connection;
pub mod parser;
pub mod trace;

pub const SIMULATOR_EXTERNAL_PORT: u16 = 12346;

pub static TESTS_FOLDER: LazyLock<String> =
    LazyLock::new(|| std::env::var("TESTS_FOLDER").unwrap_or_else(|_| "fat_tests".to_string()));

pub static SIMULATOR_IPS: LazyLock<Vec<SocketAddrV4>> = LazyLock::new(|| {
    std::env::var("SIMULATOR_IPS")
        .expect("SIMULATOR_IPS environment variable must be set")
        .split(",")
        .map(|ip| ip.parse::<SocketAddrV4>().expect("Could not parse IP"))
        .collect()
});

pub static NUM_FLOORS: LazyLock<usize> = LazyLock::new(|| {
    std::env::var("NUM_FLOORS")
        .expect("NUM_FLOORS environment variable must be set")
        .parse::<usize>()
        .expect("Could not parse NUM_FLOORS as usize")
});
