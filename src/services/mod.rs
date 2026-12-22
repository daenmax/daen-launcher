//! 网络代理：按设置创建 ureq 客户端，统一所有联网功能。

pub mod clipboard_service;
pub mod data_ops;
pub mod icon_service;
pub mod launcher;
pub mod proxy;
pub mod time_sync;
pub mod update_service;
pub mod wallpaper_service;
pub mod webnote;
pub mod wifi;

#[cfg(test)]
mod verification;
