//! Vue 2 / Vue 3 路由扫描（vue-router 3/4）：`routes: [...]` 对象数组。
//!
//! 纯文本扫描；`component` 的本地 import 会解析成 `.vue` 文件，作为跳转目标。

use std::collections::BTreeMap;

use crate::js_source::{
    array_range, backtick, balanced_end, is_attr_char, is_attr_start, object_field, object_field_span, path_literal,
    quoted, resolve_route_path, skip_comment, skip_string, skip_ws, LineIndex,
};
use crate::scan::{Endpoint, HttpMethod};

/// 路由声明标记：Vue 3 的 `createRouter` 或 Vue 2 的 `new VueRouter`/`new Router`。
const MARKERS: [&str; 3] = ["createRouter(", "new VueRouter(", "new Router("];

/// 参数：`text` 为前端源码全文。
/// 核心流程：命中构造器标记，或同时出现路由字段（`path:` + `component`/`components`）才算路由文件。
pub fn looks_like_route_file(text: &str) -> bool {
    if MARKERS.iter().any(|marker| text.contains(marker)) {
        return true;
    }
    let has_component = text.contains("component") || text.contains("components:");
    has_component
        && text.contains("path:")
        && (text.contains("routes:") || text.contains("routes =") || text.contains("export default"))
}

/// 参数：`text` 为源码全文。
/// 核心流程：收集文件里的路由数组 → 逐数组解析对象；组件 import 解析成跳转目标。
pub fn scan(text: &str) -> Vec<Endpoint> {
    if !looks_like_route_file(text) {
        return Vec::new();
    }
    let lines = LineIndex::new(text);
    let imports = import_map(text);
    let mut out = Vec::new();
    for range in route_arrays(text) {
        parse_routes(text, range, "", false, &imports, &lines, &mut out, 0);
    }
    out
}

/// 参数：`text` 为源码全文。
/// 核心流程：找 `routes:` / `routes =` 后的数组，以及文件级 `export default [`；跳过注释与字符串。
fn route_arrays(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0usize;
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
        if !is_attr_start(b) {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let start = i;
        while i < text.len() && is_attr_char(text.as_bytes()[i]) {
            i += 1;
        }
        let name = &text[start..i];
        if name == "routes" {
            let after = skip_ws(text, i);
            let separator = matches!(text.as_bytes().get(after), Some(b':') | Some(b'='));
            let open = skip_ws(text, after + usize::from(separator));
            if separator && text.as_bytes().get(open) == Some(&b'[') {
                if let Some(close) = balanced_end(text, open) {
                    out.push((open + 1, close - 1));
                    i = close;
                    continue;
                }
            }
        } else if name == "export" {
            let after = skip_ws(text, i);
            if text[after..].starts_with("default") {
                let open = skip_ws(text, after + "default".len());
                if text.as_bytes().get(open) == Some(&b'[') {
                    if let Some(close) = balanced_end(text, open) {
                        out.push((open + 1, close - 1));
                        i = close;
                        continue;
                    }
                }
            }
        }
        continue;
    }
    out.sort();
    out.dedup();
    out
}

/// 参数：`range` 为数组内部区间，`parent` 为父级路径，`unresolved_parent` 表示前缀没解析出来。
/// 核心流程：数组里的每个顶层对象都是一条路由；`...spread` 之类直接跳过。
fn parse_routes(
    text: &str,
    range: (usize, usize),
    parent: &str,
    unresolved_parent: bool,
    imports: &BTreeMap<String, String>,
    lines: &LineIndex,
    out: &mut Vec<Endpoint>,
    depth: u8,
) {
    if depth > 8 {
        return;
    }
    let mut i = range.0;
    while i < range.1 {
        if let Some(next) = skip_comment(text, i) {
            i = next;
            continue;
        }
        let b = text.as_bytes()[i];
        if b == b'"' || b == b'\'' || b == b'`' {
            i = skip_string(text, i);
            continue;
        }
        if b == b'{' {
            let Some(close) = balanced_end(text, i) else { break };
            parse_route_object(text, i, close, parent, unresolved_parent, imports, lines, out, depth);
            i = close;
            continue;
        }
        i += text[i..].chars().next().map_or(1, char::len_utf8);
    }
}

/// 参数：`obj_start`/`obj_close` 为对象字节区间。
/// 核心流程：读 `path` 拼父路径 → 读 `component`/`components` 找跳转目标 → 有 `children` 就递归。
fn parse_route_object(
    text: &str,
    obj_start: usize,
    obj_close: usize,
    parent: &str,
    unresolved_parent: bool,
    imports: &BTreeMap<String, String>,
    lines: &LineIndex,
    out: &mut Vec<Endpoint>,
    depth: u8,
) {
    let inner = &text[obj_start + 1..obj_close.saturating_sub(1)];
    let path = object_field(inner, "path").and_then(|value| path_literal(&value));
    let (own_path, unresolved) = match path {
        Some((raw, resolved)) => (resolve_route_path(parent, &raw), unresolved_parent || !resolved),
        None => (resolve_route_path(parent, ""), unresolved_parent),
    };
    let component = object_field(inner, "component");
    let components = object_field(inner, "components");
    let target = component
        .as_deref()
        .and_then(|value| component_target(value, imports))
        .or_else(|| components.as_deref().and_then(|value| default_component_target(value, imports)));
    let redirect = object_field(inner, "redirect").is_some();
    let handler = if target.is_none() && component.is_none() && components.is_none() && redirect {
        "redirect".to_string()
    } else {
        handler_label(component.as_deref(), target.as_deref())
    };

    if object_field(inner, "path").is_some() {
        push_vue(out, own_path.clone(), handler, target, lines.line(obj_start), unresolved);
    }
    if let Some((start, end)) = object_field_span(inner, "children").and_then(|span| array_range(inner, span)) {
        parse_routes(
            text,
            (obj_start + 1 + start, obj_start + 1 + end),
            &own_path,
            unresolved,
            imports,
            lines,
            out,
            depth + 1,
        );
    }
}

/// 参数：`out` 为结果，`path`/`handler`/`module`/`line`/`unresolved` 为一条 Vue 路由。
/// 核心流程：统一填成无 HTTP 动词、`react=true` 的端点（前端路由共用同一套跳转逻辑）。
fn push_vue(
    out: &mut Vec<Endpoint>,
    path: String,
    handler: String,
    module: Option<String>,
    line: u32,
    unresolved: bool,
) {
    out.push(Endpoint {
        http_method: HttpMethod::RequestMapping,
        path,
        name: None,
        handler,
        line,
        unresolved,
        jaxrs: false,
        fastapi: false,
        react: true,
        vue: true,
        module,
    });
}

/// 参数：`value` 为 `component` 字段原文，`imports` 为同文件默认导入表。
/// 核心流程：`() => import('...')` 直接取模块；标识符查 import 表拿到模块字符串。
fn component_target(value: &str, imports: &BTreeMap<String, String>) -> Option<String> {
    if let Some(spec) = quoted_after(value, "import(").or_else(|| quoted_after(value, "require(")) {
        return Some(with_vue_ext(&spec));
    }
    let ident = value.trim();
    is_ident(ident).then(|| imports.get(ident).cloned()).flatten()
}

/// 参数：`value` 为 `components` 字段原文（`{ default: Layout, ... }`）。
/// 核心流程：取 `default` 的值，再按 `component` 的规则解析。
fn default_component_target(value: &str, imports: &BTreeMap<String, String>) -> Option<String> {
    let inner = value.trim().strip_prefix('{')?.strip_suffix('}')?;
    object_field(inner, "default").and_then(|value| component_target(&value, imports))
}

/// 参数：`value` 为表达式原文，`marker` 为 `import(` 或 `require(`。
/// 核心流程：跳过注释后取第一个字符串，兼容 Vue CLI 的 `require(['@/x'], resolve)`。
fn quoted_after(value: &str, marker: &str) -> Option<String> {
    let at = value.find(marker)? + marker.len();
    let rest = &value[at..];
    let mut i = 0usize;
    while i < rest.len() {
        if let Some(next) = skip_comment(rest, i) {
            i = next;
            continue;
        }
        let b = rest.as_bytes()[i];
        if b == b'"' || b == b'\'' || b == b'`' {
            let end = skip_string(rest, i);
            return quoted(&rest[i..end]).or_else(|| backtick(&rest[i..end]));
        }
        i += 1;
    }
    None
}

/// 参数：`value` 为标识符候选。
/// 核心流程：只由字母、数字、`_`、`$` 组成且首字符是字母/`_`/`$`。
fn is_ident(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else { return false };
    (first.is_alphabetic() || first == '_' || first == '$')
        && chars.all(|ch| ch.is_alphanumeric() || ch == '_' || ch == '$')
}

/// 参数：`text` 为源码全文。
/// 核心流程：逐行收集 `import X from '...'` 的默认导入（组件名 → 模块字符串）。
fn import_map(text: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for raw in text.lines() {
        let Some(rest) = raw.trim().strip_prefix("import ") else { continue };
        let Some((name, spec)) = parse_default_import(rest) else { continue };
        map.insert(name.to_string(), with_vue_ext(&spec));
    }
    map
}

/// 参数：`rest` 为 `import ` 之后的文本。
/// 核心流程：只认 `Name from '...'` 形式；具名导入与多行导入留给声明行跳转。
fn parse_default_import(rest: &str) -> Option<(String, String)> {
    let (name, after) = rest.split_once(" from ")?;
    let name = name.trim();
    if !is_ident(name) || !name.chars().next().is_some_and(|ch| ch.is_uppercase()) {
        return None;
    }
    let spec = after.trim();
    let spec = spec.split([';', ',']).next().unwrap_or(spec).trim();
    let spec = quoted(spec).or_else(|| backtick(spec))?;
    Some((name.to_string(), spec))
}

/// 参数：`spec` 为 import 里的模块字符串。
/// 核心流程：没有扩展名时补 `.vue`；其余原样交给索引层按声明文件目录解析。
fn with_vue_ext(spec: &str) -> String {
    let last = spec.rsplit('/').next().unwrap_or(spec);
    if last.contains('.') { spec.to_string() } else { format!("{spec}.vue") }
}

/// 参数：`component` 为组件字段原文，`target` 为解析出的模块字符串。
/// 核心流程：静态标识符优先用标识符名，懒加载用文件名（去 `.vue`），都没有时留空。
fn handler_label(component: Option<&str>, target: Option<&str>) -> String {
    if let Some(ident) = component.map(str::trim).filter(|ident| is_ident(ident)) {
        return ident.to_string();
    }
    let Some(spec) = target else { return String::new() };
    let mut parts = spec.rsplit('/');
    let file = parts.next().unwrap_or(spec);
    let stem = file.strip_suffix(".vue").unwrap_or(file);
    if stem == "index" {
        return parts.next().filter(|segment| !segment.is_empty() && *segment != "@").unwrap_or(stem).to_string();
    }
    stem.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(text: &str) -> Vec<String> {
        scan(text).into_iter().map(|endpoint| endpoint.path).collect()
    }

    #[test]
    fn vue3_nested_routes_are_scanned() {
        let text = r#"
import Home from '../views/Home.vue'
import Layout from '@/layouts/Layout.vue'

const router = createRouter({
  routes: [
    {
      path: '/',
      component: Layout,
      children: [
        { path: '', component: Home },
        { path: 'user/:id', component: () => import('../views/User.vue') },
      ],
    },
    { path: '/login', component: () => import(/* chunk */ '@/views/Login') },
  ],
})
"#;
        let found = scan(text);
        assert_eq!(found.iter().map(|endpoint| endpoint.path.as_str()).collect::<Vec<_>>(), ["/", "/", "/user/:id", "/login"]);
        assert_eq!(found[0].handler, "Layout");
        assert_eq!(found[2].handler, "User");
        assert_eq!(found[2].module.as_deref(), Some("../views/User.vue"));
        assert_eq!(found[3].module.as_deref(), Some("@/views/Login.vue"), "别名也补上 .vue");
        assert_eq!(found[0].line, 7, "行号指向对象起始行");
        assert!(found.iter().all(|endpoint| endpoint.react && !endpoint.unresolved));
    }

    #[test]
    fn vue2_new_vue_router_is_scanned() {
        let text = r#"
import VueRouter from 'vue-router'
import Home from '../views/Home.vue'

export default new VueRouter({
  routes: [
    { path: '/', component: Home },
    { path: '/about', component: () => import('../views/About.vue') },
  ],
})
"#;
        let found = scan(text);
        assert_eq!(found.iter().map(|endpoint| endpoint.path.as_str()).collect::<Vec<_>>(), ["/", "/about"]);
        assert_eq!(found[0].handler, "Home");
        assert_eq!(found[0].module.as_deref(), Some("../views/Home.vue"));
        assert_eq!(found[1].handler, "About");
    }

    #[test]
    fn a_bare_exported_route_array_is_scanned() {
        let text = "import Home from '../views/Home.vue'\nexport default [{ path: '/home', component: Home }]\n";
        assert_eq!(paths(text), ["/home"]);
    }

    #[test]
    fn components_default_and_redirects_are_handled() {
        let text = r#"
const routes = [
  { path: '/x', components: { default: () => import('../views/X.vue'), sidebar: S } },
  { path: '/old', redirect: '/new' },
]
"#;
        let found = scan(text);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].handler, "X");
        assert_eq!(found[0].module.as_deref(), Some("../views/X.vue"));
        assert_eq!(found[1].handler, "redirect");
        assert!(found[1].module.is_none());
    }

    #[test]
    fn dynamic_paths_are_marked_unresolved() {
        let found = scan("const routes = [{ path: ROUTES.user, component: U }]\n");
        assert_eq!(found.len(), 1);
        assert!(found[0].unresolved);
    }

    #[test]
    fn vue_cli_require_components_are_resolved() {
        let text = "import Router from 'vue-router'\nexport default new Router({ routes: [{ path: '/login', component: resolve => require(['@/views/login/index'], resolve) }] })\n";
        let found = scan(text);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].handler, "login");
        assert_eq!(found[0].module.as_deref(), Some("@/views/login/index.vue"));
    }

    #[test]
    fn a_file_without_route_fields_is_ignored() {
        assert!(!looks_like_route_file("const api = { path: '/x' }\n"));
        assert!(looks_like_route_file("const router = createRouter({ routes: [] })\n"));
        assert!(looks_like_route_file("export default [{ path: '/home', component: Home }]\n"));
    }
}
