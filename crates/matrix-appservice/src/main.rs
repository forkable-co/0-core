//! Thin binary — serve the Matrix application service. All wiring lives in the library
//! (`matrix_appservice::run`), per the thin-binary-over-library convention.

#[tokio::main]
async fn main() -> std::io::Result<()> {
    matrix_appservice::run().await
}
