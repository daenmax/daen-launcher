//! 剪贴板监听线程（800ms 轮询序列号）。

use crate::platform::clipboard as win_clipboard;
use crate::state::Host;

pub const POLL_INTERVAL_MS: u64 = 800;

pub fn start_monitor(host: Host) {
    std::thread::spawn(move || {
        let mut last_seq = win_clipboard::sequence_number();
        let mut was_enabled = false;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(POLL_INTERVAL_MS));
            let settings = host.settings_snapshot();
            if !settings.clipboard_enabled {
                was_enabled = false;
                continue;
            }
            if !was_enabled {
                was_enabled = true;
                last_seq = win_clipboard::sequence_number();
                continue;
            }
            let seq = win_clipboard::sequence_number();
            if seq == last_seq {
                continue;
            }
            last_seq = seq;
            if seq == host.clipboard_own_sequence() {
                continue;
            }
            if let Some(capture) = win_clipboard::capture() {
                host.clipboard_accept_capture(capture);
            }
        }
    });
}
