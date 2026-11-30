#![forbid(unsafe_code)]

#[cfg(feature = "dev-fixtures")]
#[path = "../src/features/inspection/mod.rs"]
mod inspection;
#[cfg(feature = "dev-fixtures")]
#[path = "../src/features/projects/mod.rs"]
mod projects;
#[cfg(feature = "dev-fixtures")]
#[path = "../src/features/transcript/mod.rs"]
mod transcript;

#[cfg(feature = "dev-fixtures")]
#[path = "../src/features/transcript/fixture.rs"]
mod fixture;

#[cfg(feature = "dev-fixtures")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    fixture::run()
}

#[cfg(not(feature = "dev-fixtures"))]
fn main() {
    eprintln!("R1C verification requires the dev-fixtures feature.");
    std::process::exit(2);
}
