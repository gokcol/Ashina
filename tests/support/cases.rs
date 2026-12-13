/// Use quick local defaults while allowing a longer run with PROPTEST_CASES.
/// ProptestConfig::with_cases would silently ignore the environment override.
pub fn cases(quick: u32) -> proptest::test_runner::Config {
    let mut config = proptest::test_runner::Config::default();
    if std::env::var_os("PROPTEST_CASES").is_none() {
        config.cases = quick;
    }
    config
}
