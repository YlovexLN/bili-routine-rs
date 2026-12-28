//! 跨模块测试（集成式单元测试）。
//!
//! 放在 lib 内部的 `selftests/` 子模块，可以访问 crate 内部类型，
//! 又不会与 Cargo 的集成测试目录（包根下的 `tests/`）冲突。

mod config_example;
mod security;
