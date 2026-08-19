use std::sync::LazyLock;

pub mod logger;
pub mod parser;

static TESTS_FOLDER: LazyLock<String> =
    LazyLock::new(|| std::env::var("TESTS_FOLDER").unwrap_or_else(|_| "fat_tests".to_string()));
