//! 各小程序独有的业务逻辑。
//!
//! # 目录约定
//!
//! 一个小程序 = 一个 `src/miniapps/<name>/` 目录 + 一个 `src/controllers/miniapps/<name>.rs`
//! 入口，两处职责不重叠：
//!
//! | 位置 | 放什么 |
//! | --- | --- |
//! | `src/miniapps/<name>/` | 这个小程序自己的规则：校验、状态判定、表读写、运行时装配。不处理 HTTP，不解析请求。 |
//! | `src/controllers/miniapps/<name>.rs` | 路径常量、`routes()`、请求解析、错误到状态码的映射、utoipa 注解。只调用本模块的方法。 |
//! | `src/dtos/<name>.rs` | 这个应用自己的请求/响应形状与 OpenAPI schema，只被本应用控制器引用。 |
//! | `src/models/`、`migration/` | 表结构和行映射；`Model` 的业务方法实现留在 `src/miniapps/<name>/`。 |
//!
//! `src/miniapps/<name>/` 内部按这个应用自己的业务切分，跨应用同名同层不是目标。
//! Precision Speed 按 catalog / community / ip_region / results 分，示例小程序
//! 只有 items，两者形状不同是正常的。
//!
//! # 接入一个新小程序的登记点
//!
//! 1. 本文件声明 `pub(crate) mod <name>;`
//! 2. `src/controllers/miniapps/<name>.rs` 提供 `routes()`，并在 `src/app.rs` 的
//!    `routes()` 里 `add_route`
//! 3. 需要按应用键解析绑定时，在 `src/platform/applications/products.rs` 的
//!    `Product` 加一个变体，并使用 `PlatformRuntime::get` 的 `products.resolve`；
//!    只有需要平台中间件改变默认行为的入口（不缓存、超时按依赖不可用、公开
//!    入口的请求 ID 与日志处理）才在 `src/controllers/miniapps/mod.rs` 的
//!    `ROUTE_POLICIES` 里声明策略
//! 4. 客户端可见的接口登记进 `src/openapi.rs`，并同步 `docs/api/`
//!
//! 没有必须实现的 trait：各小程序的装配方式差别很大（匿名候选、社区运行时、
//! 无状态 CRUD），统一成一个 trait 只会得到一半是空实现的方法。
//!
//! # 共同点放在哪
//!
//! 换一个小程序还会用到的能力（会话、鉴权、隐私、审核、存储）属于平台，放
//! `src/platform/`；只有一个应用会用的逻辑留在本目录，不因为「写得挺好」就上提。
//! 调用方向是单向的：小程序可以调用平台能力，平台不依赖任何具体小程序。
//!
//! 按应用键解析绑定是平台规则，所以 `Product`、`ProductBindings` 在
//! `src/platform/applications/`；不得在每个小程序里各写一份应用表。HTTP 层的
//! 请求解析、路径与错误映射形状相近，但错误信封和状态码各应用不同，因此留在
//! 各自控制器，不合并成通用提取器。

pub(crate) mod miniprogram_demo;
pub mod precision_speed;
