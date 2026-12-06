# Design

## 1. 候选级 `downloadUrl` 与响应级 `download`

两种下行方式各有自己的地址位置，各只有一条路径：

| 方式 | 地址位置 | 候选条数 |
| --- | --- | --- |
| `direct` | 响应级 `download.url`（部署方配置的固定直链） | 最多 6 |
| `node` | 每条候选的 `downloadUrl`（该节点自己的 `/download`） | 最多 6 |

`DownloadSource { url: Option<String>, source }`：`direct` 构造时把地址写进 `url` 并按 requestdomain 核对；`node` 构造时 `url` 为 `None`，序列化时整键省略。客户端在 `node` 模式只读候选的 `downloadUrl`，在 `direct` 模式只读响应级 `url`；`download.source` 两种模式都有，客户端靠它分派协议，不靠 URL 形状猜。

节点模式的 `downloadUrl` 逐条核对应用 `requestdomain`：没登记的候选不下发（客户端一定取不到），而不是整条响应 503，也不是下发一个必然失败的地址。全部候选都没登记时响应自然为空 → `503`。

选这个形状而不是「响应级 `url` 仍然存在、候选地址可选」：后者就是被否掉的双路径，会让客户端必须判断「候选有没有」再决定量哪个地址，也让契约无法回答「这条候选该测哪个下行」。

## 2. 排序：为什么运营商是独立比较键

权重按需求给定：运营商 +1000、同市 +500、同省 +300、距离 `max(0, 200 - km/10)`、新鲜度 `50 × (1 - age/window)`、健康档位 healthy +200 / degraded +0。

其余各项合计可达 `500 + 300 + 200 + 50 + 200 = 1250`，超过运营商项的 1000。若只按总分排序，「同城跨网但健康」的节点会压过「同网但异地」的节点，违背「同运营商优先于跨运营商」这条硬约束。因此 `Rank { operator_match: bool, score: f64 }`：先比 `operator_match`，再比 `score`，最后按候选 ID 字典序。这等价于给运营商一个高于其余所有加分之和的权重，也是需求里那张表的意图。

`f64` 参与比较时用 `total_cmp`，不用 `partial_cmp`：分数由距离与新鲜度算出，理论上不会出现 NaN（坐标已限定在合法范围），但 `total_cmp` 让排序在异常输入下仍有全序，不会 panic 也不会退化成不稳定排序。

距离用 haversine 从节点 `lat`/`lon` 与用户省份的省会坐标算。XDB 只给到省市与运营商，给不出经纬度，所以用户侧以省会坐标为近似；同市/同省加分承担更细的地理信号。没有地域提示（不开启归属、入口不可信、XDB 查不到）时只有新鲜度与健康档位参与，同分按 ID，顺序仍可复现。

`Position` 只在两个坐标都合法时构造；采集层也把坐标当一对处理：任一缺失、越界或不是数字就整对丢弃。半对坐标算出来的距离看起来合理但是错的，比没有距离更糟。

## 3. 健康三档与落库形状

```text
Health {
    binding: MeasurementBinding,   // 归属：目录代、端点代、双栏代、适配器、指纹
    completed_at_ms: u64,          // 本轮完成时刻，新鲜度与「不得晚于当前」都读它
    expires_at_ms: u64,
    current_round: String,
    failure_streak: u32,           // 连续未达 healthy 的轮数
    evidence: HealthEvidence,      // Healthy { completion } | Degraded | Dead
}
```

`binding` 从 `Completion` 上移到 `Health`：`degraded`/`dead` 没有本轮双向测量，但仍必须绑定当前目录代与端点代，否则旧代证据会被继承。`Completion` 因此只描述「这一轮的双向测量」（轮次、两端的有效字节与耗时、消耗载荷）。

`valid_for(binding, budget, now, deadline)` 是唯一的读侧判定：归属、轮次、截止、完成时刻都成立，`Healthy` 还要 `Completion` 自洽；`Degraded` 只需归属与窗口成立；`Dead` 永远返回 false。这样「退场标记永不进候选」不依赖调用方记得额外过滤，也不会出现两个地方各判一次。

## 4. `dead` 为什么留标记而不是删干净

删证据会把连续失败轮数一起清零。若「连续 3 轮只到降档」判 `dead` 后恢复成「无证据」，下一轮重新测量又从 streak=1 开始，只到降档的节点会以 2/3 的节奏无限反弹回候选——等于这条规则没有效果。因此 `dead` 的处理是：先删同一 `endpoint_revision` 的健康与计量（失败关闭语义不变：旧证据不能继续放行），再写一条 `tier: dead` 的标记行。

标记行不是可发布证据：`assemble` 在读侧就把 `tier: dead` 的节点排除，`valid_for` 也拒它；计量行不补写（额度声明只属于还能测的节点），所以它在证据链上也不成立。它只保留 `failure_streak`，让降档升级是单调的。节点仍在轮换里，一次真正成功的测量会写回 `healthy` 并把 streak 归零，所以退场可在下一轮自愈。

## 5. 并发

一轮内的节点互不依赖：各自建 TLS 连接、各自写自己的两张行。因此整轮 `stream::iter(probes).buffer_unordered(PROBE_CONCURRENCY)`。先把每个节点的 future 建好再交给 `buffer_unordered`，避免闭包返回 future 时的生命周期推断问题。

失败关闭在并发下仍是逐节点的：硬失败或降档到顶只对当前节点 `clear_node_evidence` + 写标记，其它节点的写入不受影响。数据库错误向上返回，让作业整体失败（不吞错）。

`Counts` 保持三个字段不变（任务层不接收新字段）：`measured` 计「写入可发布证据」（healthy + degraded），`failed` 计退场，`skipped` 不变。healthy 与 degraded 的区分只在逐节点日志的 `tier` 字段里。

## 6. TTL 与覆盖周期

覆盖周期 = ⌈可测节点数 / `max_nodes`⌉ × 排程周期（健康作业 `:02`/`:32`，30 分钟）。当前目录的 HTTPS 池十几个成员，`max_nodes: 16` 一轮覆盖全部，因此覆盖周期 = 30 分钟，`ttl_ms: 3600000`（60 分钟）= 2 × 覆盖周期。

不把这条约束写成运行期校验：排程周期在 `config/scheduler.yaml`，运行期读不到 cron，硬编码 30 分钟会把同一件事写在两处。约束写在配置注释、`configuration-reference.yaml` 与文档里，`Settings::validated` 只校验区间（60000–7200000）。

## 7. 取舍记录

- **不改 `Endpoints::fingerprint`**：`download_url` 仍不进端点指纹。换直链地址不该让既有健康证据整体失效，节点模式的地址变化本身由目录切版带动端点代次。
- **不迁移旧健康记录**：`HealthRecord` 形状变化后旧行解码失败被当成无证据，等下一轮健康测量重建。项目未发版，不留兼容读取路径。
- **不把排序做进客户端契约**：顺序只是「先给客户端哪些节点探测」的提示，最终选站仍由客户端按实测延迟完成；Hub 的顺序不构成测量结论，也不进排行榜。
- **MUST NOT 保存 `distance`**：接口返回的是服务端相对它看到的请求来源算的距离，随请求锚点变化，对具体用户没有意义。
