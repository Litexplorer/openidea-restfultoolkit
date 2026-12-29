//! URL 拼装与路径归一化（US-E3-01 复制完整 URL）。
//!
//! 本迭代只做「拼装 + 归一化」，不处理 query 参数，也不替换 `{var}` 占位符。

/// 归一化 URL 路径。
///
/// 参数：`p` 为任意待归一化的路径片段，可含 `{var}` 占位符，允许前后空白。
/// 核心流程：去首尾空白 → 逐字符合并连续 `/` → 补前导 `/` → 去尾部 `/`
/// （根路径除外）；空串归一为 `/`，`{var}` 等内容原样保留。
pub fn normalize_path(p: &str) -> String {
    let mut out = String::with_capacity(p.len() + 1);
    for ch in p.trim().chars() {
        // 已有一个 `/` 时跳过后续的 `/`，即合并连续斜杠。
        if ch == '/' && out.ends_with('/') {
            continue;
        }
        out.push(ch);
    }
    if !out.starts_with('/') {
        out.insert(0, '/');
    }
    if out.len() > 1 && out.ends_with('/') {
        out.pop();
    }
    out
}

/// 拼装完整 URL。
///
/// 参数：`base_url` 为协议与主机（可带端口，如 `http://localhost:8080`）；
/// `base_path` 为上下文路径 + 类级映射；`method_path` 为方法级映射。
/// 核心流程：先去 `base_url` 末尾 `/`（去掉后为空则只返回相对路径）→
/// 用 `/` 拼接 `base_path` 与 `method_path` → 交给 `normalize_path` 统一归一化，
/// 因此片段之间的斜杠不会重复。
pub fn join_url(base_url: &str, base_path: &str, method_path: &str) -> String {
    let mut base = base_url.trim();
    // 保留 `http://` 这类协议后缀，只去主机后的多余斜杠。
    while base.ends_with('/') && !base.ends_with("://") {
        base = &base[..base.len() - 1];
    }
    let path = normalize_path(&format!("{}/{}", base_path.trim(), method_path.trim()));
    if base.is_empty() {
        return path;
    }
    format!("{}{}", base, path)
}

/// 参数：`url` 为完整 URL（`scheme://host[:port]...`）。
/// 核心流程：拆出 scheme、host 与显式端口 → host 转小写、缺省端口按
/// http=80 / https=443 补齐 → 返回规范化 origin（`scheme://host:port`）；
/// 相对地址、缺 host、非法端口返回 None。
pub fn origin(url: &str) -> Option<String> {
    let (scheme, rest) = url.trim().split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme.is_empty() || !scheme.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.')) {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, host_port)| host_port);
    if host_port.is_empty() {
        return None;
    }
    let (host, port_text) = if let Some(after_bracket) = host_port.strip_prefix('[') {
        let close = after_bracket.find(']')?;
        let host = &after_bracket[..close];
        if host.is_empty() {
            return None;
        }
        let remainder = &after_bracket[close + 1..];
        let port = if remainder.is_empty() {
            None
        } else {
            Some(remainder.strip_prefix(':')?)
        };
        (format!("[{}]", host.to_ascii_lowercase()), port)
    } else {
        match host_port.rsplit_once(':') {
            Some((host, port)) if !host.contains(':') => (host.to_ascii_lowercase(), Some(port)),
            Some(_) => return None,
            None => (host_port.to_ascii_lowercase(), None),
        }
    };
    if host.is_empty() {
        return None;
    }
    let port = match port_text {
        Some(text) if !text.is_empty() => text.parse::<u16>().ok()?,
        Some(_) => return None,
        None => match scheme.as_str() {
            "http" => 80,
            "https" => 443,
            _ => return None,
        },
    };
    Some(format!("{scheme}://{host}:{port}"))
}

/// 参数：`base` 为完整 base URL，`framework` 为路由来源，`path` 为归一化路径。
/// 核心流程：前端路由不推导 dev server 地址，只返回路径；其余拼完整 URL。
pub fn route_url(base: &str, framework: &str, path: &str) -> String {
    if framework == "react-router" || framework == "vue-router" {
        return path.to_string();
    }
    join_url(base, "", path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_blank_and_spaces() {
        assert_eq!(normalize_path(""), "/");
        assert_eq!(normalize_path("   "), "/");
        assert_eq!(normalize_path("  /api  "), "/api");
    }

    #[test]
    fn normalize_collapses_double_slashes() {
        assert_eq!(normalize_path("//api///v1//users"), "/api/v1/users");
        assert_eq!(join_url("http://localhost:8080", "/api/", "//users"), "http://localhost:8080/api/users");
    }

    #[test]
    fn normalize_strips_trailing_slash_but_keeps_root() {
        assert_eq!(normalize_path("/api/"), "/api");
        assert_eq!(normalize_path("/"), "/");
        assert_eq!(normalize_path("///"), "/");
        assert_eq!(normalize_path("api/"), "/api");
    }

    #[test]
    fn normalize_keeps_placeholder() {
        assert_eq!(normalize_path("/users/{id}/"), "/users/{id}");
        assert_eq!(normalize_path("{id}"), "/{id}");
    }

    #[test]
    fn join_full_url_with_port_and_placeholder() {
        assert_eq!(
            join_url("http://localhost:8080", "/api", "/v1/users/{id}"),
            "http://localhost:8080/api/v1/users/{id}"
        );
    }

    #[test]
    fn join_trailing_slash_in_base_url() {
        assert_eq!(join_url("http://localhost:8080/", "/api/", "/users/"), "http://localhost:8080/api/users");
        assert_eq!(join_url("http://localhost:8080/", "", ""), "http://localhost:8080/");
    }

    #[test]
    fn join_empty_base_returns_relative_path() {
        assert_eq!(join_url("", "/api", "/users"), "/api/users");
        assert_eq!(join_url("   ", "/api", ""), "/api");
    }

    #[test]
    fn react_routes_keep_only_the_path() {
        assert_eq!(route_url("http://localhost:5173", "react-router", "/users"), "/users");
        assert_eq!(route_url("http://localhost:8080", "spring", "/users"), "http://localhost:8080/users");
        assert_eq!(route_url("http://localhost:5173", "vue-router", "/users"), "/users");
    }

    #[test]
    fn origin_normalizes_scheme_host_and_port() {
        assert_eq!(origin("http://localhost:8080/api/users"), Some("http://localhost:8080".to_string()));
        assert_eq!(origin("HTTP://Example.COM:80/x?y=1#z"), Some("http://example.com:80".to_string()));
        assert_eq!(origin("https://example.com/x"), Some("https://example.com:443".to_string()));
        assert_eq!(origin("http://user:pass@localhost:8080/x"), Some("http://localhost:8080".to_string()));
        assert_eq!(origin("http://[::1]:9000/x"), Some("http://[::1]:9000".to_string()));
    }

    #[test]
    fn origin_distinguishes_scheme_host_and_port() {
        assert_ne!(origin("http://localhost:8080"), origin("https://localhost:8080"));
        assert_ne!(origin("http://localhost:8080"), origin("http://127.0.0.1:8080"));
        assert_ne!(origin("http://localhost:8080"), origin("http://localhost:8081"));
        assert_eq!(origin("http://localhost"), origin("http://localhost:80"));
        assert_eq!(origin("https://localhost"), origin("https://localhost:443"));
    }

    #[test]
    fn origin_rejects_relative_or_malformed_urls() {
        assert_eq!(origin("/api/users"), None);
        assert_eq!(origin("http://"), None);
        assert_eq!(origin("http://host:"), None);
        assert_eq!(origin("http://host:not-a-port"), None);
        assert_eq!(origin("http://[::1"), None);
    }
}
