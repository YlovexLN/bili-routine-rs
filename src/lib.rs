//! bili-routine-rs 鈥?B 绔欐瘡鏃ヤ换鍔¤嚜鍔ㄥ寲宸ュ叿銆?//!
//! Copyright (C) 2026 bili-routine-rs contributors
//!
//! This program is free software: you can redistribute it and/or modify it under
//! the terms of the GNU Affero General Public License as published by the Free
//! Software Foundation, version 3 only. See the LICENSE file for details.
//!
//! This program is distributed in the hope that it will be useful, but WITHOUT
//! ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS
//! FOR A PARTICULAR PURPOSE.

pub mod bilibili;
pub mod config;
pub mod crypto;
pub mod error;
pub mod notify;
pub mod redact;
pub mod scheduler;
pub mod store;
pub mod tasks;
pub mod web;

#[cfg(test)]
mod selftests;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub use config::Settings;
pub use error::{AppError, AppResult};
