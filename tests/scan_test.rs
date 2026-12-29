//! `scan` 模块的集成测试：覆盖 Spring 注解识别、路径取值、行号与注释/字符串过滤。

use openidea_restful_toolkit::index::RouteIndex;
use openidea_restful_toolkit::scan::{class_base_path, scan_any, scan_file, HttpMethod};

// 覆盖点 1：没有任何映射注解的普通类 → 扫描结果为空，类级路径为空串。
#[test]
fn no_annotations_yields_nothing() {
    let src = "\
package demo;

public class PlainController {
    public void hello() {
    }
}
";
    assert_eq!(scan_file(src), Vec::new());
    assert_eq!(class_base_path(src), "");
}

// 覆盖点 2：类级 @RequestMapping("/api") + 方法级 @GetMapping("/users") →
// 路径取方法级 /users、方法为 Get、handler 为方法名，行号为 1 基的注解所在行。
#[test]
fn class_and_method_mapping_are_paired() {
    let src = "\
package demo;

@RestController
@RequestMapping(\"/api\")
public class UserController {
    @GetMapping(\"/users\")
    public List<User> listUsers() {
        return null;
    }
}
";
    let endpoints = scan_file(src);
    assert_eq!(endpoints.len(), 1);
    assert_eq!(endpoints[0].http_method, HttpMethod::Get);
    assert_eq!(endpoints[0].path, "/users");
    assert_eq!(endpoints[0].handler, "listUsers");
    // scan_file 的行号按 1 基计，记在 @GetMapping 所在的第 6 行。
    assert_eq!(endpoints[0].line, 6);
    assert_eq!(class_base_path(src), "/api");
}

// 覆盖点 3：@GetMapping 的数组写法 → 每个路径各产出一条（US-E1-01 的笛卡尔积要求）。
#[test]
fn array_mapping_produces_every_path() {
    let src = "\
@RestController
public class AbController {
    @GetMapping({\"/a\", \"/b\"})
    public void both() {
    }
}
";
    let endpoints = scan_file(src);
    assert_eq!(endpoints.len(), 2);
    assert!(endpoints.iter().all(|e| e.http_method == HttpMethod::Get && e.handler == "both"));
    assert_eq!(endpoints[0].path, "/a");
    assert_eq!(endpoints[1].path, "/b");
}

// 覆盖点 4：@GetMapping 无参数。实现要求注解带括号才会进入待定状态，
// 因此 @GetMapping() 产出空串 path；裸写 @GetMapping 不会产生端点，这里一并断言。
#[test]
fn mapping_without_a_path_keeps_an_empty_path() {
    let with_parens = "\
@RestController
public class RootController {
    @GetMapping()
    public void root() {
    }
}
";
    let endpoints = scan_file(with_parens);
    assert_eq!(endpoints.len(), 1);
    assert_eq!(endpoints[0].path, "");

    let bare = "\
@RestController
public class BareController {
    @GetMapping
    public void bare() {
    }
}
";
    assert_eq!(scan_file(bare), Vec::new());
}

// 覆盖点 5：方法级 @RequestMapping(value = "/x", method = RequestMethod.POST)
// → 按 method 属性识别为 Post，而不是笼统的 RequestMapping。
#[test]
fn request_mapping_reads_the_method_attribute() {
    let src = "\
@RestController
public class PostController {
    @RequestMapping(value = \"/x\", method = RequestMethod.POST)
    public void create() {
    }
}
";
    let endpoints = scan_file(src);
    assert_eq!(endpoints.len(), 1);
    assert_eq!(endpoints[0].http_method, HttpMethod::Post);
    assert_eq!(endpoints[0].path, "/x");
    assert_eq!(endpoints[0].handler, "create");
}

// 覆盖点 6：注释里的假注解（// 行注释、/* */ 块注释）与字符串里的 "@GetMapping"
// 都不应被识别为路由，扫描结果为空。
#[test]
fn fake_annotations_in_comments_and_strings_are_ignored() {
    let src = "\
@RestController
public class FakeController {
    // @GetMapping(\"/fake\")
    /*
     * @PostMapping(\"/also-fake\")
     */
    public void real() {
        String s = \"@GetMapping(/fake)\";
    }
}
";
    assert_eq!(scan_file(src), Vec::new());
}

// 覆盖点：前端文件走 React 扫描，后端文件仍走注解扫描，互不影响。
#[test]
fn scan_any_dispatches_frontend_files_to_the_react_scanner() {
    let tsx = "export const App = () => (\n  <Route path=\"/users\" element={<Users />} />\n);\n";
    let endpoints = scan_any("src/App.tsx", tsx);
    assert_eq!(endpoints.len(), 1);
    assert_eq!(endpoints[0].path, "/users");
    assert!(endpoints[0].react);
    assert_eq!(endpoints[0].http_method, HttpMethod::RequestMapping);

    let java = "@RestController\n@RequestMapping(\"/api\")\npublic class C {\n    @GetMapping(\"/a\")\n    public void a() {}\n}\n";
    assert_eq!(scan_any("src/C.java", java).len(), 1, "Java 仍走 Spring 扫描");
}

// 覆盖点：.js 里的 vue-router 配置走 Vue 扫描器，不会被 React 的空结果覆盖。
#[test]
fn scan_any_dispatches_vue_router_files() {
    let js = "import Home from '../views/Home.vue'\nconst router = new VueRouter({ routes: [{ path: '/home', component: Home }] })\n";
    let endpoints = scan_any("src/router/index.js", js);
    assert_eq!(endpoints.len(), 1);
    assert_eq!(endpoints[0].path, "/home");
    assert!(endpoints[0].react);
}

// 覆盖点：内联 JSX 里的多字节字符（中文）按字符边界扫描，不 panic，路由照常产出。
#[test]
fn localized_inline_jsx_keeps_scanning() {
    let tsx = "import {createBrowserRouter} from \"react-router-dom\";\n\nexport const router = createBrowserRouter([{path:\"/hello\", element:<h1>欢迎</h1>}]);\n";
    let endpoints = scan_any("src/routes.tsx", tsx);
    assert_eq!(endpoints.len(), 1, "{endpoints:?}");
    assert_eq!(endpoints[0].path, "/hello");
}

#[test]
fn class_mapping_reads_only_path_attributes_and_indexes_each_alias() {
    for args in [
        r#"name = "操控3", value = {"web/operate", "mapi/operate"}"#,
        r#"value = {"web/operate", "mapi/operate"}, name = "操控3""#,
        r#"produces = "application/json", path = {"web/operate", "mapi/operate"}"#,
        r#"/* mapping */ value = {"web/operate", /* "removed" */ "mapi/operate"}"#,
        r#"{"web/operate", "mapi/operate"}"#,
    ] {
        let src = format!(r#"import org.springframework.web.bind.annotation.RequestMapping;
@RestController
@RequestMapping({args})
public class OperationController {{
    @GetMapping({{"/a", "/b"}})
    public void run() {{}}
}}"#);
        assert_eq!(class_base_path(&src), "web/operate");
        let index = RouteIndex::from_files(vec![("src/Operation.java".into(), src)]);
        let paths: Vec<&str> = index.routes.iter().map(|r| r.path.as_str()).collect();
        assert_eq!(paths, ["/web/operate/a", "/mapi/operate/a", "/web/operate/b", "/mapi/operate/b"]);
    }
}

#[test]
fn a_class_mapping_with_only_metadata_has_no_prefix() {
    let src = r#"@RequestMapping(name = "用户管理", headers = "version=1")
public class Users {
    @GetMapping("/users")
    public void list() {}
}"#;
    assert_eq!(class_base_path(src), "");
    let index = RouteIndex::from_files(vec![("src/Users.java".into(), src.into())]);
    assert_eq!(index.routes.len(), 1);
    assert_eq!(index.routes[0].path, "/users");
}

#[test]
fn only_class_path_literals_can_create_aliases() {
    let src = "public class Users {\n    @RequestMapping(\"/list\")\n    public void list() {}\n}";
    assert_eq!(class_base_path(src), "");
    for args in [r#""/api" + "/v1""#, "BASE_PATH"] {
        let source = format!("@RequestMapping({args})\n{src}");
        let index = RouteIndex::from_files(vec![("Users.java".into(), source)]);
        assert_eq!(index.routes.len(), 1);
        assert!(!index.routes[0].path.contains("BASE_PATH"));
    }
}

#[test]
fn kotlin_class_aliases_ignore_other_annotations() {
    let src = r#"@Tag("Ops") @RequestMapping(name = "管理", path = ["/a", "/b"])
class Controller {
    @GetMapping("/list")
    fun list(): String = "ok"
}"#;
    let index = RouteIndex::from_files(vec![("Ops.kt".into(), src.into())]);
    let paths: Vec<_> = index.routes.iter().map(|r| r.path.as_str()).collect();
    assert_eq!(paths, ["/a/list", "/b/list"]);
}

// 覆盖点：类前缀只取所属类型声明上的 @RequestMapping，不会被上一个方法的注解带偏。
#[test]
fn class_prefix_ignores_earlier_method_mappings() {
    let src = "\
@RestController
@RequestMapping(\"/api\")
public class Demo {
    @RequestMapping(value = \"/first\", method = RequestMethod.GET)
    public String first() {
        return \"ok\";
    }

    @GetMapping(\"/second\")
    public String second() {
        return \"ok\";
    }
}
";
    let index = RouteIndex::from_files(vec![("src/Demo.java".into(), src.into())]);
    let got: Vec<(&str, &str)> = index.routes.iter().map(|r| (r.method.as_str(), r.path.as_str())).collect();
    assert_eq!(got, vec![("GET", "/api/first"), ("GET", "/api/second")]);
}

// 覆盖点：嵌套类型里没有自己的 @RequestMapping 时，外层类的类级路径仍然生效。
#[test]
fn nested_type_without_mapping_keeps_the_outer_prefix() {
    let src = "\
@RequestMapping(\"/api\")
public class Outer {
    public static class Inner {
        @GetMapping(\"/inner\")
        public String inner() {
            return \"ok\";
        }
    }
}
";
    let index = RouteIndex::from_files(vec![("src/Outer.java".into(), src.into())]);
    assert_eq!(index.routes.len(), 1);
    assert_eq!(index.routes[0].path, "/api/inner");
}
