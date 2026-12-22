//! Windows 平台能力：窗口、单实例、外壳执行、注册表、剪贴板、托盘、热键、钩子等。

pub mod clipboard;
pub mod icon;
pub mod shell;
pub mod toast;
pub mod tray;
pub mod win;

pub use win::*;
