# Design

## 响应级下载源的类型

`CandidatePublication` 增加 `download: DownloadSource`，`DownloadSource { url, source }` 用结构体而不是裸字符串，只放当前需要的字段。`source` 是与部署配置、成绩行 `download_source` 同值的来源标签：客户端按它分派下行协议（镜像 `Range` 分段、节点 `?size=`），不比对主机名或 URL 形状。读侧在启动时把配置解析成 `DownloadPlan`（`Mirror(url)` / `Node`），投影只按它取一个值；没有「按候选回退」的路径，也没有旧形状的读取分支。

## node 模式为什么只下发一条候选

`node` 模式意味着下载要打节点。响应级只有一个 `download.url`，而一条响应里的候选可以来自不同节点、各自有不同的 `/download`。可选做法：

1. `node` 模式下只下发 1 条候选。
2. `node` 模式下由 Hub 选一个「代表节点」，其余候选的下载也走它。
3. 按候选分组下发多个下载地址（回到候选级字段，被用户裁定排除）。

选 1。理由是成绩的可归属性：成绩按 `(nodeId, methodId)` 归档与分组，客户端选中的候选决定 `nodeId`。若下载取自甲节点而客户端选中乙节点，榜单会把甲节点的下行速率记在乙节点名下，这是数据错误而不是精度损失。选 2 会引入这个问题，且「代表节点」的选法没有业务依据（目录顺序不表达质量）。选 3 违背裁定。

代价：`node` 模式下客户端没有选站余地。`node` 是可选的部署配置，接受这个代价；`tuna` 模式不受影响，仍按目录顺序出满 `MAX_PUBLISHED_CANDIDATES`。

> 本变更当时把模板默认值写成镜像（`tuna`）。公共镜像站随后实测都按 `Referer` 或频率封禁微信小程序流量，模板默认值已改为 `node`、镜像源默认关闭，见 `hub-download-source-default-node`。`download_source` 这个配置键本身仍没有缺省值，与本节结论一致。

## 端点校验与指纹

候选只剩 `socketUrl` 与 `uploadUrl`，`validated()` 要求两者同主机同端口；`fingerprint()` 去掉下载部分。节点自带的 `/download` 仍是端点事实的一部分（`Endpoints::download_url`），只用于 `node` 模式的响应级取值，不参与候选校验与指纹。

指纹变化会让所有既有健康证据失效一次：`EndpointFacts.endpoint_fingerprint` 与重算值不等，节点被排除，直到下一轮采集桥接重写端点事实、健康作业重测。这是契约重做的必然代价，不做兼容。

## 镜像地址的判据与客户端同一套

`mirror_url` 除了 `https` 绝对地址、无 query 与 fragment，还要求必须有路径（`/` 之后至少一个字符）。这条不是新增口味，而是与客户端 DTO 同一条判据：`candidate-dto-v1.ts` 的 `downloadSource` 只接受 `https://<host>/<至少一个字符>`，裸 origin 或根路径不构成一次下载，会让 `parseCandidateDtoV1` 整批返回 `undefined`。Hub 若放行，就是启动预检通过、服务正常、客户端永远测不到下行——同一件事在两层各说一套。因此校验用规范化后的路径判断（只更严、不更松），并在启动期拒绝。

## 响应级下载地址的准入

`download.url` 无论来自镜像还是节点，都按目标应用的 `requestdomain` 证据核对。理由：客户端必须能真的请求到这个地址，而「哪个域名能请求」的唯一权威是当前微信双栏证据；镜像没登记时整条响应 `503`，而不是下发一个客户端必然失败的地址。这条规则对两种来源相同，没有按来源分支。

## 成绩的可比性

`methodId` 保持 `speedtest-cn-v3`：延迟仍是 WSS PING 三次取最小，下行仍是 HTTP 分片合计，上传仍是 `POST /upload` 定长分段。变的是下载打到哪个主机，不是读数口径；升版会把同一方法的历史样本切成两组，让百分位统计凭空缩水。

但换源前后「同一节点的下行样本」不是同一个量，必须事后可查。方案选择：

- 让客户端在成绩摘要里上报下载源：客户端从响应里只拿到 URL，无法可靠判断镜像还是节点（要比对主机），且这是可伪造的自报字段。
- Hub 在受理时按部署配置落库：Hub 拥有这个事实，不需要客户端改动。

选后者：`precision_speed_private_rounds` 追加 `download_source` 列（`tuna` / `node`），由启动期解析的 `DownloadPlan::token()` 在写入时带上。本变更之前的行没有这个事实，留 `NULL`，不回溯填充一个猜的值。榜单排序与分组不变（仍按 `(nodeId, methodId)` 与下行速率），只影响记录。
