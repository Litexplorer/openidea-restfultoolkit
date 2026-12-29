# Restful Toolkit

Spring / JAX-RS / Kotlin / FastAPI / React / Vue route indexing for OpenIDEA. Routes come from
plain text scanning (no PSI), so it works in the WASM sandbox.

## Finding routes

Press `Shift` twice to open Search Everywhere, then switch to the **Routes** tab. Typing a URL
fragment filters the list as you type, and each tab remembers its own query.

`All` mixes routes with ordinary text matches; `Routes` shows routes only.

Narrow the list by source suffix: append `.ext` to the path. `/api.java` keeps Java routes,
`/playback.ts` keeps TypeScript (`.ts`/`.tsx`), `/users.py` keeps Python, `/api.kt` keeps Kotlin.
`ext:java` and `fw:vue` are the explicit forms.

![Search Everywhere, All tab](docs/images/search-everywhere-all.png)
![Search Everywhere, Routes tab with the `/api.java` suffix filter](docs/images/search-everywhere-routes.png)

For example:

- Type `/api/v1/users` in the Routes tab: the Java `GET /api/v1/users/{id}` route is listed;
  Enter opens its controller.
- Narrow by source: `/playback.ts` keeps TypeScript routes, `/config fw:vue` keeps Vue routes,
  `/orders ext:java` keeps Java routes.
- Search by folder: `RecommendPlatform` lists the routes declared under that directory.

## React routes (Vite + react-router)

`.tsx`, `.jsx`, `.ts` and `.js` files are scanned for react-router declarations:

- JSX: `<Route path="/admin"><Route path="users" element={<Users />} /></Route>` and `index` routes
- Data routers: `createBrowserRouter([...])` and `useRoutes([...])` objects with nested `children`
- Route config DSL: `@react-router/dev/routes` `route()`, `index()`, `prefix()` and `layout()` calls with nested arrays
- v7 `route(path, module, ...)` entries jump to the module file (`app/routes/...`); if it is missing the jump
  falls back to the config line
- `element`, `Component` and `lazy: () => import(...)` supply the display name
- Paths that are not literals (constants, template strings with `${}`) are kept as written and
  marked unresolved, the same way Spring constants are

React routes copy as paths only (no dev-server origin is inferred), and `Go to Route` opens the
`<Route>` / route-object line (or the v7 route module).

Upgrading the plugin keeps an older but compatible index visible, and clears file signatures so the
next refresh re-scans everything in place instead of showing an empty tree. Component files are not resolved; the jump targets the declaration.

## Vue routes (vue-router 3/4)

`.js` and `.ts` route configs are scanned for `createRouter({ routes: [...] })` (Vue 3) and
`new VueRouter({ routes: [...] })` (Vue 2), including nested `children`, `path: ''`, absolute
child paths and `components: { default: ... }`. `component: Home` is resolved through the
file's default import and `() => import('@/views/X.vue')` / `require(['@/views/X'], resolve)`
through the `@/` alias, so the jump lands on the `.vue` file; when a component cannot be resolved the jump falls back to the route
declaration. Redirect-only entries are indexed as `redirect` without a jump target.

## Search filters

Same-path routes from different files stay apart with a source filter in the Routes search:

- `/playback.ts` — TypeScript sources only (`ts` covers `.ts` and `.tsx`; `js` covers `.js`/`.jsx`)
- `/playback ext:py` — explicit extension filter (`ext:ts`, `ext:tsx`, `ext:py`, `ext:java`, `ext:kt`)
- `/playback fw:react` — framework filter (`react`, `spring`, `jaxrs`, `fastapi`)

Queries also match the source file and module name, so typing a folder such as `Web` or
`RecommendPlatform` finds the routes declared there. Every result carries a source tag
(`[tsx] ANY /playback`), and a `.ext` suffix only filters when it
still leaves a hit; otherwise the query is retried literally, so real dotted paths such as
`/api/report.json` keep working.

## Settings (Settings › Plugins › Restful Toolkit)

| Key | Type | Default | Meaning |
|---|---|---|---|
| `baseUrl` | string | `http://localhost:8080` | Fallback base URL when no config file gives a port/context-path |
| `requestTimeoutMs` | integer | `30000` | Timeout for *Send Request* |
| `extraHeaders` | string | empty | `Name: Value` lines sent only when the request origin matches `extraHeadersOrigin` (or `baseUrl`'s origin) |
| `extraHeadersOrigin` | string | empty | Explicit `scheme://host[:port]` allowed to receive `extraHeaders`; empty binds them to `baseUrl`'s origin |
| `groupBy` | `module` / `controller` | `module` | Tree grouping |
| `activeProfile` | string | empty | Overrides `spring.profiles.active` |
| `maxDepth` | integer | `4` | JSON nesting limit |
| `lineEnding` | `lf` / `crlf` | `crlf` | Bulk Value line ending |
| `skipSerialVersionUid` | boolean | `true` | Leave `serialVersionUID` out |
| `excludeTests` | boolean | `true` | Do not index routes from test sources, dependencies (`node_modules/`, `dist/`) or `*.test.*`/`*.spec.*` files |
| `excludeGlobs` | string | see schema | Comma/newline separated globs; filters at index time so tree, search, copy and endpoints agree |
| `projectPrefixFilter` | string | empty | Keep only routes whose file path contains this text |

Test, dependency and build files are filtered while the index is built, and the rebuild
message reports how many were excluded. When the project root has several first-level directories that
produce routes, the tree (and the Go to Route picker) prefixes entries with the
sub-project name.

## Permissions and why

The plugin asks for the smallest set its commands need. Everything optional can be refused one by
one; the plugin then degrades with a readable message instead of failing.

| Capability | Why |
|---|---|
| `project.read`, `editor.read` | Scan project files as plain text (no PSI) and read the editor at the caret to resolve the route under it |
| `events`, `files-changed` | Refresh the route index incrementally when sources change |
| `storage` | Keep the route index per project between sessions; it never leaves the machine |
| `clipboard` | Copy Full URL, Copy Query Param and Copy RequestBody JSON write to the clipboard |
| `net:localhost`, `net.http:localhost` | **Send Request** calls the local dev server (default `http://localhost:8080`) and shows the JSON response. Nothing outside loopback is contacted |

## Commands

- `Restful Toolkit: Rebuild Route Index` — full rebuild (diagnostics in `<plugin dir>/diagnostics.json`)
- `Restful Toolkit: Go to Route` — self-drawn popup search bar (`Ctrl+Alt+\`, macOS `Meta+Alt+\`; ↑/↓, Enter jumps, Esc closes the popup; if the search box is not focused on open, press `Tab` or click it to focus); `Go to Route (Legacy Picker)` keeps the old picker
- `Restful Toolkit: Copy Full URL` / `Copy Query Param` / `Copy RequestBody JSON`
- `Restful Toolkit: Class to JSON` / `Compressed JSON` / `Bulk Value`
- `Restful Toolkit: Send Request` — response lands in the details pane
