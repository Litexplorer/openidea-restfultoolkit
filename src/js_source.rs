//! JS/TS 源码的通用扫描工具：跳过字符串与注释、括号配平、按行号定位、读对象字段。
//!
//! React 与 Vue 两个路由扫描器共用，避免各自维护一套易错的字节级扫描逻辑。

use crate::url;

/// 行号索引：把字节偏移换算成 1 基行号。
pub(crate) struct LineIndex {
    starts: Vec<usize>,
}

impl LineIndex {
    /// 参数：`text` 为源码全文。
    /// 核心流程：记录每行起点（首行 0 与每个换行后的位置）。
    pub(crate) fn new(text: &str) -> Self {
        let mut starts = vec![0usize];
        starts.extend(text.match_indices('\n').map(|(at, _)| at + 1));
        Self { starts }
    }

    /// 参数：`pos` 为字节偏移。
    /// 核心流程：二分最后一个不大于 `pos` 的行起点，返回 1 基行号。
    pub(crate) fn line(&self, pos: usize) -> u32 {
        match self.starts.binary_search(&pos) {
            Ok(i) => i as u32 + 1,
            Err(i) => i as u32,
        }
    }
}

/// 参数：`text` 与引号起始位置 `open`。
/// 核心流程：按引号类型扫到配对的收尾引号，返回收尾之后的位置；未闭合返回末尾。
pub(crate) fn skip_string(text: &str, open: usize) -> usize {
    let quote = text.as_bytes()[open];
    let mut i = open + 1;
    while i < text.len() {
        let b = text.as_bytes()[i];
        if b == b'\\' {
            i += 2;
            continue;
        }
        if b == quote {
            return i + 1;
        }
        i += 1;
    }
    text.len()
}

/// 参数：`text` 与当前位置 `i`。
/// 核心流程：命中 `//` 或 `/*` 时返回注释之后的位置，否则返回 None。
/// 只按字节比较与查找：`i` 可能落在多字节字符中间，按 `str` 切片会 panic。
pub(crate) fn skip_comment(text: &str, i: usize) -> Option<usize> {
    let rest = text.as_bytes().get(i..)?;
    if rest.starts_with(b"//") {
        return Some(rest.iter().position(|b| *b == b'\n').map_or(text.len(), |n| i + n));
    }
    if rest.starts_with(b"/*") {
        return Some(
            rest[2..].windows(2).position(|w| w == b"*/").map_or(text.len(), |n| i + 2 + n + 2),
        );
    }
    None
}

/// 参数：`text` 与左括号位置 `open`。
/// 核心流程：按同类括号配平，返回右括号之后的位置。
/// 无括号可配时按整字符前进，保证下一次 `text[i..]` 落在字符边界上。
pub(crate) fn balanced_end(text: &str, open: usize) -> Option<usize> {
    let open_b = *text.as_bytes().get(open)?;
    let close_b = match open_b {
        b'{' => b'}',
        b'(' => b')',
        b'[' => b']',
        _ => return None,
    };
    let mut depth = 0usize;
    let mut i = open;
    while i < text.len() {
        if let Some(next) = skip_comment(text, i) {
            i = next;
            continue;
        }
        let b = text.as_bytes()[i];
        if b == b'"' || b == b'\'' || b == b'`' {
            i = skip_string(text, i);
            continue;
        }
        if b == open_b {
            depth += 1;
            i += 1;
            continue;
        }
        if b == close_b {
            depth -= 1;
            if depth == 0 {
                return Some(i + 1);
            }
            i += 1;
            continue;
        }
        i += text[i..].chars().next().map_or(1, char::len_utf8);
    }
    None
}

/// 参数：`text` 与位置 `i`。
/// 核心流程：跳过空白，返回第一个非空白字节位置。
pub(crate) fn skip_ws(text: &str, mut i: usize) -> usize {
    while i < text.len() {
        let ch = text[i..].chars().next().unwrap_or(' ');
        if !ch.is_whitespace() {
            break;
        }
        i += ch.len_utf8();
    }
    i
}

/// 参数：标识符首字节。
/// 核心流程：属性名只由字母、数字、`_`、`$`、`-` 组成。
pub(crate) fn is_attr_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'$'
}

/// 参数：同上。
pub(crate) fn is_attr_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$' || b == b'-'
}

/// 参数：`text` 与字节区间。
/// 核心流程：去掉区间两端的 ASCII 空白。
pub(crate) fn trim_span(text: &str, (mut start, mut end): (usize, usize)) -> (usize, usize) {
    while start < end && text.as_bytes()[start].is_ascii_whitespace() {
        start += 1;
    }
    while end > start && text.as_bytes()[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    (start, end)
}

/// 参数：`inner` 为一个对象字面量内部的文本，`key` 为字段名。
/// 核心流程：只认对象顶层的 `key:`；键可带单双引号；返回值原文（可能含引号或花括号）。
pub(crate) fn object_field(inner: &str, key: &str) -> Option<String> {
    object_field_span(inner, key).map(|(start, end)| inner[start..end].to_string())
}

/// 参数：`inner` 为一个对象字面量内部的文本，`key` 为字段名。
/// 核心流程：同 `object_field`，但返回字段值在 `inner` 里的字节区间（供递归解析数组）。
pub(crate) fn object_field_span(inner: &str, key: &str) -> Option<(usize, usize)> {
    let mut i = 0usize;
    let mut depth = 0usize;
    while i < inner.len() {
        if let Some(next) = skip_comment(inner, i) {
            i = next;
            continue;
        }
        let b = inner.as_bytes()[i];
        if b == b'"' || b == b'\'' || b == b'`' {
            let end = skip_string(inner, i);
            if depth == 0 && b != b'`' && &inner[i + 1..end.saturating_sub(1)] == key {
                let after = skip_ws(inner, end);
                if inner.as_bytes().get(after) == Some(&b':') {
                    return field_value_span(inner, skip_ws(inner, after + 1));
                }
            }
            i = end;
            continue;
        }
        match b {
            b'{' | b'(' | b'[' => {
                depth += 1;
                i += 1;
                continue;
            }
            b'}' | b')' | b']' => {
                depth = depth.saturating_sub(1);
                i += 1;
                continue;
            }
            _ => {}
        }
        if depth == 0 && is_attr_start(b) {
            let name_start = i;
            while i < inner.len() && is_attr_char(inner.as_bytes()[i]) {
                i += 1;
            }
            if &inner[name_start..i] == key {
                let after = skip_ws(inner, i);
                if inner.as_bytes().get(after) == Some(&b':') {
                    return field_value_span(inner, skip_ws(inner, after + 1));
                }
            }
            continue;
        }
        i += 1;
    }
    None
}

/// 参数：`text` 与字段值起点。
/// 核心流程：引号/括号值按配对收尾，裸值读到顶层逗号或换行，返回去空白后的字节区间。
fn field_value_span(text: &str, start: usize) -> Option<(usize, usize)> {
    let first = *text.as_bytes().get(start)?;
    if first == b'"' || first == b'\'' {
        return Some((start, skip_string(text, start)));
    }
    if first == b'{' || first == b'[' {
        return Some((start, balanced_end(text, start).unwrap_or(text.len())));
    }
    let mut i = start;
    let mut depth = 0usize;
    while i < text.len() {
        let b = text.as_bytes()[i];
        match b {
            b'{' | b'(' | b'[' => depth += 1,
            b'}' | b')' | b']' => depth = depth.saturating_sub(1),
            b',' | b'\n' if depth == 0 => break,
            _ => {}
        }
        i += 1;
    }
    Some(trim_span(text, (start, i)))
}

/// 参数：`text` 与一个参数区间。
/// 核心流程：区间是数组字面量时返回其内部 `[start, end)`，否则 None。
pub(crate) fn array_range(text: &str, span: (usize, usize)) -> Option<(usize, usize)> {
    let (start, end) = trim_span(text, span);
    if text.as_bytes().get(start) != Some(&b'[') {
        return None;
    }
    let close = balanced_end(text, start)?.min(end);
    Some((start + 1, close.saturating_sub(1)))
}

/// 参数：`value` 为属性/字段值原文。
/// 核心流程：剥掉一层引号；花括号表达式里再剥引号或反引号；模板串含 `${` 视为未解析。
pub(crate) fn path_literal(value: &str) -> Option<(String, bool)> {
    let raw = value.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some(inner) = quoted(raw) {
        return Some((inner, true));
    }
    let expr = raw.strip_prefix('{').and_then(|rest| rest.strip_suffix('}')).map(str::trim).unwrap_or(raw);
    if let Some(inner) = quoted(expr) {
        return Some((inner, true));
    }
    if let Some(inner) = backtick(expr) {
        let resolved = !inner.contains("${");
        return Some((inner, resolved));
    }
    Some((expr.to_string(), false))
}

/// 参数：`text` 为一段文本。
/// 核心流程：首尾是同一对单双引号时返回中间内容。
pub(crate) fn quoted(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    if bytes.len() >= 2 && (bytes[0] == b'"' || bytes[0] == b'\'') && bytes[bytes.len() - 1] == bytes[0] {
        return Some(text[1..text.len() - 1].to_string());
    }
    None
}

/// 参数：`text` 为一段文本。
/// 核心流程：首尾是反引号时返回中间内容。
pub(crate) fn backtick(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    (bytes.len() >= 2 && bytes[0] == b'`' && bytes[bytes.len() - 1] == b'`').then(|| text[1..text.len() - 1].to_string())
}

/// 参数：`value` 为布尔字段原文。
/// 核心流程：无值或 `{true}` 算 true，其余算 false。
pub(crate) fn attr_true(value: &str) -> bool {
    let raw = value.trim();
    if raw.is_empty() {
        return true;
    }
    let inner = raw.strip_prefix('{').and_then(|rest| rest.strip_suffix('}')).map(str::trim).unwrap_or(raw);
    inner == "true"
}

/// 参数：`parent` 为父级前缀，`raw` 为子路由路径原文。
/// 核心流程：绝对路径重置前缀，相对路径接在父级后面，最后统一归一化。
pub(crate) fn resolve_route_path(parent: &str, raw: &str) -> String {
    let raw = raw.trim();
    if raw.is_empty() {
        return url::normalize_path(parent);
    }
    if raw.starts_with('/') {
        return url::normalize_path(raw);
    }
    url::normalize_path(&format!("{parent}/{raw}"))
}
