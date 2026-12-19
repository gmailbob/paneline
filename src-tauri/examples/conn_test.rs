//! Run the app's connection Test against an ssh alias: `cargo run --example conn_test -- <alias>`.
#[tokio::main]
async fn main() {
    let alias = std::env::args().nth(1).unwrap_or_else(|| "c8gn".into());
    let t = paneline_lib::types::ConnTarget::Alias { alias };
    println!("{:#?}", paneline_lib::ssh::test_connection(&t).await);
}
