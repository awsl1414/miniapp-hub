# Tasks

## 1. 取证与分层

- [x] 1.1 全仓检索卡时间预算的位置，按性质分为单次外部调用、外部链、本地服务、后台任务、请求天花板、客户端请求六类。
- [x] 1.2 复核每条外部链的最坏耗时：凭证单次调用 2 秒（实测 0.254–0.285 秒）+ 判定/取号/送审一段，逐链与 `REQUEST_TIMEOUT_MS`（5000ms）对比。
- [x] 1.3 确认 `text_safety` / `media_safety` / `phone` 的 `MAX_BUDGET` 在 check 开始时即钳住整条「凭证 + 调用」链，2 秒会把慢凭证的判定挤没。

## 2. 代码

- [x] 2.1 链预算 2 秒 → 3.5 秒：`text_safety::MAX_BUDGET`、`media_safety::MAX_BUDGET`、`phone::MAX_BUDGET`、`community::REVIEW_BUDGET`、`users::profile::REVIEW_WINDOW`、`users::phone::WINDOW`。
- [x] 2.2 单次调用预算保持 2 秒：`access_token::REFRESH_BUDGET`、`wechat::DEFAULT_EXCHANGE_TIMEOUT`。
- [x] 2.3 小程序侧榜单/对比客户端预算 5000ms → 8000ms，对齐 `hub-trusted` 的既有约定。

## 3. 回归

- [x] 3.1 新增「慢凭证样本」：审核耗时约 2.4 秒（凭证逼近 2 秒上限 + 一次判定），在 3.5 秒预算下必须发布；该样本在 2 秒预算下会返回 `review_unavailable`。
- [x] 3.2 更新小程序榜单用例里断言请求 `timeoutMs`、以及按旧 5000ms 推进时钟的断言。

## 4. 文档与门禁

- [x] 4.1 在 `docs/wiki/timeouts.md` 落地全仓超时清单（位置、原值、新值、性质、最坏总耗时、与天花板余量、改或不改的理由），并从 `configuration.md` 与首页链接。
- [x] 4.2 `config/configuration-reference.yaml` 的请求超时一节补充分层说明。
- [x] 4.3 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo api-docs --check`、`cargo test --workspace --locked`；小程序 `tsc` 与榜单/对比用例。
