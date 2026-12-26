use lasso_api::config_history::compare;
fn main() -> anyhow::Result<()> {
    let cases: Vec<[String; 2]> = serde_json::from_reader(std::io::stdin())?;
    let actual = cases
        .iter()
        .map(|[a, b]| compare(a, b))
        .collect::<anyhow::Result<Vec<_>>>()?;
    serde_json::to_writer(std::io::stdout(), &actual)?;
    Ok(())
}
