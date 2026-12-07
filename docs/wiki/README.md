# Miniapp Hub 使用指南

第一次启动用开发 PostgreSQL，无需微信、Redis 或 OTLP。要确认某项能力是否随标准启动提供、是否只能在受控环境演练，或生产还缺哪些验收，先查[功能状态](status.md)。

| 你要做什么 | 从这里开始 |
| --- | --- |
| 第一次启动 | [主机 Rust + PostgreSQL，或用 Compose 启动](local.md#本地启动) |
| 接入小程序 | [登记应用、用 wx.login 换会话并验证](applications.md) |
| 配置与部署 | [配置文件和环境变量](configuration.md) · [请求与依赖超时](timeouts.md) · [部署、探针、升级和恢复](deployment.md) |
| 管理本人资料 | [资料与隐私](privacy.md) · [设置和清除本人头像](privacy.md#设置和清除本人头像) · [验证和解绑本人手机号](privacy.md#验证查看和解绑本人手机号) |
| 接入微信能力 | [稳定凭证、回调和客服](wechat.md) · [私有文件与文本审核](content.md) · [图片异步审核（内部，默认关闭）](content.md#图片异步审核) |
| 运行维护与接口验证 | [Redis](local.md#可选-redis) · [接口范围与 OpenAPI 预览](../api/README.md#接口范围) · [隔离 Bruno 演练](local.md#api-契约与-bruno) |
| 接入 Precision Speed | [匿名选站、健康检查和社区](precision-speed.md) · [自查本次连接的公网出口](precision-speed.md#自查本次连接的公网出口) |
| 验证 CRUD 链路 | [示例小程序：条目 CRUD 靶子](miniprogram-demo.md) · [隔离 Bruno 演练](miniprogram-demo.md#用-bruno-跑完整闭环) |
| 排错 | [按症状找原因](local.md#故障速查) · [探针、日志和请求 ID](local.md#探针和日志) |
