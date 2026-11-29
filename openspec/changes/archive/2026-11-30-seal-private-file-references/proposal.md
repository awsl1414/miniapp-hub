## Why

F1 封存成功后，丢失应答或业务事务回滚会留下没有到期时间的对象。关闭这个窗口，同时保留 R2 的会话撤销顺序。

## What Changes

- 未绑定封存到期失去读取和绑定资格；域事务可精确绑定、释放及对账。
- 回收按持久代次领取；旧的无到期封存隔离待签收，不自动推断归属。
- 上传和封存的持久检查以所需行锁取得后的 PostgreSQL 时钟为准。

## Capabilities

### Modified Capabilities

- `miniapp-private-files`：增加封存引用生命周期和回收边界；不增 HTTP 路由。

## Impact

F1 私有文件库、Local、任务和测试；为 M1、P2、B3 提供领域端口，不迁实际用户对象。
