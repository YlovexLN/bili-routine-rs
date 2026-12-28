//! `config.example.toml` 模板校验：合法 TOML、必需段齐全、任务段与 `TasksConfig` 同步。
//!
//! 替代原先 CI 里的 Python 脚本；随 `cargo test --workspace` 一起执行。

use std::collections::BTreeSet;

use crate::config::{parse_toml, TasksConfig};

const EXAMPLE: &str = include_str!("../../config.example.toml");

fn table() -> toml::value::Table {
    toml::from_str::<toml::Value>(EXAMPLE)
        .expect("config.example.toml 应为合法 TOML")
        .as_table()
        .expect("config.example.toml 顶层应为 TOML 表")
        .clone()
}

#[test]
fn parses_into_settings_with_empty_token() {
    let settings = parse_toml(EXAMPLE).expect("config.example.toml 应可解析为 Settings");
    assert!(
        settings.web.token.is_empty(),
        "config.example.toml 的 web.token 必须是空字符串"
    );
}

#[test]
fn declares_required_sections() {
    let t = table();
    for key in ["web", "schedule", "network", "tasks", "notify"] {
        assert!(
            t.get(key).is_some_and(|v| v.is_table()),
            "config.example.toml 缺少 [{key}] 段"
        );
    }
}

#[test]
fn task_sections_match_tasks_config() {
    let expected: BTreeSet<String> = serde_json::to_value(TasksConfig::default())
        .expect("TasksConfig 应可序列化")
        .as_object()
        .expect("TasksConfig 应序列化为对象")
        .keys()
        .cloned()
        .collect();
    let actual: BTreeSet<String> = table()
        .get("tasks")
        .and_then(|v| v.as_table())
        .expect("config.example.toml 缺少 [tasks] 段")
        .keys()
        .cloned()
        .collect();
    assert_eq!(
        actual, expected,
        "config.example.toml 的任务段与 TasksConfig 字段不一致"
    );
}
