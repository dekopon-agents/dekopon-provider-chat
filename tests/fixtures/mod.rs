pub(super) type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

pub(super) fn broker_fixture() -> serde_yaml_ng::Result<serde_yaml_ng::Value> {
    serde_yaml_ng::from_str(include_str!("broker.yaml"))
}
