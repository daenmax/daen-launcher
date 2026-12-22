//! 网络代理客户端创建与连通性测试。

use crate::models::{AppSettings, ProxyMode};
use std::time::Duration;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

pub const UA_BROWSER: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/132.0.0.0 Safari/537.36";

fn system_http_proxy() -> Option<String> {
    let subkey = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
    let enabled = crate::platform::reg_get_dword(HKEY_CURRENT_USER, subkey, "ProxyEnable").unwrap_or(0);
    if enabled == 0 {
        return None;
    }
    let server = crate::platform::reg_get_string(HKEY_CURRENT_USER, subkey, "ProxyServer")?;
    let server = server.trim();
    if server.is_empty() {
        return None;
    }
    // ProxyServer 可能是 "host:port" 或 "http=host:port;https=host:port"
    let chosen = if server.contains('=') {
        server
            .split(';')
            .find_map(|part| {
                let (scheme, addr) = part.split_once('=')?;
                if scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http") {
                    Some(addr.to_string())
                } else {
                    None
                }
            })
            .or_else(|| server.split(';').next().and_then(|p| p.split_once('=').map(|(_, v)| v.to_string())))?
    } else {
        server.to_string()
    };
    Some(format!("http://{chosen}"))
}

fn proxy_url(mode: ProxyMode, host: &str, port: i32, user: &str, pwd: &str) -> Option<String> {
    let host = host.trim();
    if host.is_empty() || !(1..=65535).contains(&port) {
        return None;
    }
    let scheme = match mode {
        ProxyMode::Socks5 => "socks5",
        _ => "http",
    };
    let auth = if user.trim().is_empty() {
        String::new()
    } else {
        format!("{}:{}@", url_encode_component(user), url_encode_component(pwd))
    };
    Some(format!("{scheme}://{auth}{host}:{port}"))
}

fn url_encode_component(s: &str) -> String {
    percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// 创建 ureq Agent（统一代理设置）。
pub fn create_agent(settings: &AppSettings, timeout: Duration) -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new()
        .timeout(timeout)
        .user_agent(UA_BROWSER);
    match settings.proxy_mode {
        ProxyMode::None => {
            builder = builder.try_proxy_from_env(false);
        }
        ProxyMode::System => {
            if let Some(url) = system_http_proxy() {
                if let Ok(proxy) = ureq::Proxy::new(&url) {
                    builder = builder.proxy(proxy);
                }
            } else {
                builder = builder.try_proxy_from_env(true);
            }
        }
        ProxyMode::Http | ProxyMode::Socks5 => {
            let url = proxy_url(
                settings.proxy_mode,
                &settings.proxy_host,
                settings.proxy_port,
                &settings.proxy_username,
                &settings.proxy_password,
            );
            if let Some(url) = url {
                match ureq::Proxy::new(&url) {
                    Ok(proxy) => {
                        builder = builder.proxy(proxy);
                    }
                    Err(_) => {
                        if let Some(sys) = system_http_proxy() {
                            if let Ok(proxy) = ureq::Proxy::new(&sys) {
                                builder = builder.proxy(proxy);
                            }
                        } else {
                            builder = builder.try_proxy_from_env(true);
                        }
                    }
                }
            } else if let Some(sys) = system_http_proxy() {
                if let Ok(proxy) = ureq::Proxy::new(&sys) {
                    builder = builder.proxy(proxy);
                }
            } else {
                builder = builder.try_proxy_from_env(true);
            }
        }
    }
    builder.build()
}

/// 代理连通性测试（使用传入参数而非已保存设置）。
pub fn test_proxy(
    mode: ProxyMode,
    host: &str,
    port: i32,
    user: &str,
    pwd: &str,
) -> Result<(), String> {
    let mut settings = AppSettings::default();
    settings.proxy_mode = mode;
    settings.proxy_host = host.trim().to_string();
    settings.proxy_port = port;
    settings.proxy_username = user.to_string();
    settings.proxy_password = pwd.to_string();
    let agent = create_agent(&settings, Duration::from_secs(10));
    match agent.get("https://www.baidu.com/").call() {
        Ok(resp) => {
            let status = resp.status();
            if (200..300).contains(&status) {
                Ok(())
            } else {
                Err(format!("HTTP {status}"))
            }
        }
        Err(e) => Err(e.to_string()),
    }
}
