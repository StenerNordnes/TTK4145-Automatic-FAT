use automatic_fat_orchestrator::parser::FATTest;

fn main() {
    println!("Hello, world!");
    let test = FATTest::new("CAB-NORMAL.yml").expect("Could not read test file");

    println!("{test:?}");
}
