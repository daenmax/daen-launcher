//! 北京时间同步：NTP / HTTP 授时与设置系统时间（管理员 PowerShell Set-Date）。

use chrono::{DateTime, Local, TimeZone, Utc};
use crate::models::AppSettings;
use crate::services::proxy::create_agent;
use std::time::Duration;

pub const NTP_SERVERS: [(&str, &str); 6] = [
    ("Tools.Time.Server.Ntsc", "ntp.ntsc.ac.cn"),
    ("Tools.Time.Server.Aliyun", "ntp.aliyun.com"),
    ("Tools.Time.Server.Tencent", "ntp.tencent.com"),
    ("Tools.Time.Server.Huawei", "ntp.cn-north-1.myhuaweicloud.com"),
    ("Tools.Time.Server.Pool", "cn.pool.ntp.org"),
    ("Tools.Time.Server.Edu", "time.edu.cn"),
];

pub const HTTP_APIS: [(&str, &str); 3] = [
    ("Tools.Time.Api.Taobao", "https://acs.m.taobao.com/gw/mtop.common.getTimestamp/"),
    ("Tools.Time.Api.Suning", "https://f.m.suning.com/api/ct.do"),
    ("Tools.Time.Api.Baidu", "https://www.baidu.com"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncMethod {
    Ntp,
    Http,
}

#[derive(Debug, Clone)]
pub struct SyncResult {
    pub utc: DateTime<Utc>,
    pub source: String,
}

fn query_ntp(host: &str) -> Option<DateTime<Utc>> {
    use std::net::{ToSocketAddrs, UdpSocket};
    let addr_iter = (host, 123u16).to_socket_addrs().ok()?;
    let mut addrs: Vec<_> = addr_iter.collect();
    addrs.sort_by_key(|a| if a.is_ipv4() { 0 } else { 1 });
    addrs.truncate(3);
    let mut packet = [0u8; 48];
    packet[0] = 0x1B;
    for addr in addrs {
        for _ in 0..3 {
            let Ok(socket) = UdpSocket::bind("0.0.0.0:0") else {
                continue;
            };
            let _ = socket.set_read_timeout(Some(Duration::from_millis(4000)));
            let _ = socket.set_write_timeout(Some(Duration::from_millis(4000)));
            if socket.connect(addr).is_err() {
                continue;
            }
            let send_time = Utc::now();
            if socket.send(&packet).is_err() {
                continue;
            }
            let mut buf = [0u8; 48];
            let Ok(len) = socket.recv(&mut buf) else {
                continue;
            };
            let receive_time = Utc::now();
            if len < 48 {
                continue;
            }
            let seconds = u32::from_be_bytes([buf[40], buf[41], buf[42], buf[43]]);
            if seconds == 0 {
                continue;
            }
            let utc_secs = seconds as i64 - 2_208_988_800;
            let base = DateTime::<Utc>::from_timestamp(utc_secs, 0)?;
            let delta = receive_time.signed_duration_since(send_time) / 2;
            return Some(base + delta);
        }
    }
    None
}

fn query_http(settings: &AppSettings, url: &str) -> Option<DateTime<Utc>> {
    let agent = create_agent(settings, Duration::from_secs(15));
    let resp = agent.get(url).call().ok()?;
    if !(200..300).contains(&resp.status()) {
        return None;
    }
    let date_header = resp.header("date").map(|s| s.to_string());
    let body = resp.into_string().ok()?;
    let re = regex::Regex::new(r#"(?:t|currentTime|timestamp|now|sysTime)\s*:\s*"?(\d{10,13})"#).ok()?;
    if let Some(caps) = re.captures(&body) {
        let digits = caps.get(1)?.as_str();
        let mut ts: i64 = digits.parse().ok()?;
        if digits.len() <= 10 {
            ts *= 1000;
        }
        return DateTime::<Utc>::from_timestamp_millis(ts);
    }
    if let Some(date) = date_header {
        if let Ok(dt) = DateTime::parse_from_rfc2822(&date) {
            return Some(dt.with_timezone(&Utc));
        }
    }
    None
}

/// 获取北京时间（UTC 时间）。
pub fn get_beijing_time(
    settings: &AppSettings,
    method: SyncMethod,
    target: &str,
) -> Result<SyncResult, String> {
    match method {
        SyncMethod::Ntp => {
            query_ntp(target)
                .map(|utc| SyncResult {
                    utc,
                    source: target.to_string(),
                })
                .ok_or_else(|| crate::i18n::t("Tools.Time.ErrNtpFailed"))
        }
        SyncMethod::Http => {
            query_http(settings, target)
                .map(|utc| SyncResult {
                    utc,
                    source: target.to_string(),
                })
                .ok_or_else(|| crate::i18n::t("Tools.Time.ErrHttpFailed"))
        }
    }
}

/// 以管理员权限运行 PowerShell `Set-Date` 同步本地系统时间。
pub fn apply_system_time(utc: DateTime<Utc>) -> Result<(), String> {
    use windows::{
        Win32::{
            Foundation::CloseHandle,
            System::Threading::WaitForSingleObject,
            UI::{Shell::{SHELLEXECUTEINFOW, SEE_MASK_NOCLOSEPROCESS, ShellExecuteExW}, WindowsAndMessaging::SW_HIDE},
        },
        core::{HSTRING, PCWSTR},
    };
    let local = utc.with_timezone(&Local);
    let formatted = local.format("%Y-%m-%d %H:%M:%S").to_string();
    let params = format!(
        "-NoProfile -NonInteractive -Command \"Set-Date -Date '{}'\"",
        formatted
    );
    let verb = HSTRING::from("runas");
    let file = HSTRING::from("powershell.exe");
    let params_h = HSTRING::from(params.as_str());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params_h.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    let launched = unsafe { ShellExecuteExW(&mut info) };
    if launched.is_err() || info.hProcess.is_invalid() {
        if let Err(e) = &launched {
            let code = e.code().0;
            if (code & 0xFFFF) == 1223 {
                return Err(crate::i18n::t("Tools.Time.ErrUserCancelled"));
            }
        }
        let err = launched.err().map(|e| e.to_string()).unwrap_or_default();
        return Err(format!("{}: {}", crate::i18n::t("Tools.Time.ErrStartFailed"), err));
    }
    let wait = unsafe { WaitForSingleObject(info.hProcess, 60_000) };
    let _ = unsafe { CloseHandle(info.hProcess) };
    if wait.0 != 0 {
        return Err(crate::i18n::t("Tools.Time.ErrSetFailed"));
    }
    let now = Utc::now();
    let diff = (now - utc).num_seconds().abs();
    if diff <= 10 {
        Ok(())
    } else {
        Err(crate::i18n::t("Tools.Time.ErrSetFailed"))
    }
}

#[allow(dead_code)]
fn _unused_local() -> DateTime<Local> {
    Local::now()
}

#[allow(dead_code)]
fn _unused_tz() -> Option<DateTime<Local>> {
    Local.from_local_datetime(&chrono::NaiveDateTime::default()).single()
}
