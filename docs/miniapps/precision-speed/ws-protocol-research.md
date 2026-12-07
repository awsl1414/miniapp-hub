# speedtest.cn ver=2 节点测速协议调研

观测日期 2026-12-02，Hub 基线 `dev@7f4a42d`。节点来自公开 `nodes-api.speedtest.cn` 节点池，观测对象是 `ver=2`、`hello v3.5.5`、端口 51090 的节点。脚本与原始样本在 [`fixtures/ws-probe-20261202/`](fixtures/ws-probe-20261202/README.md)。本文区分**实测观察**（附样本文件与十六进制）与**推断**（前端代码或协议常识，未经节点确认）。

## 结论

- **吞吐不走 WebSocket。** 实测与前端代码都表明 `/ws` 只用于延迟与节点确认；下载走 `GET /download?size=N` 的 HTTP 字节流，上传走 `POST /upload` 的 HTTP 请求体。前端把 `downloadProtocol` 与 `uploadProtocol` 固定为 `"http"`（`chunk31.deobfuscated.js` 第 5828-5829 行），`pingType` 才是 `"websocket"`。原调研报告中「真实上下行由前端 `pingType="websocket"` 在 `wss://.../ws` 上完成」一句不成立。
- **WS 应用层协议极简：文本帧原样回显。** 握手与首帧不需要凭据、子协议或鉴权参数；无 JSON 或二进制命令。客户端发什么文本，服务端就回什么文本；连接静默 30 秒后服务端直接 EOF，不发 close 帧。（`out1.json`、`out4.json`、`out5.json`、`out8.json`、`out11.json`）
- **延迟口径**有两套，都基于 `PING` 回显：选站阶段新开一条 WS，`onopen` 发 `PING <Date.now()>`，最多 3 轮取最小值，2.5 秒超时；测速阶段复用一条 `HI` 确认后的长连接，每轮测速发一个 `PING <ts>`。注意两套类计算 RTT 的方式不同：选站类和 pingTest 用相邻收到的帧时间差，busyPing 长连接用同序号的收−发差（见第二节）。
- **下载可实现**：`/download?size=N` 按 `N` 返回字节流，其中小于 10 MiB 的 `N` 被服务端抬到 10 MiB；`size` 缺失、非法或溢出时退化为 8 字节存活标记。
- **上传回执可实现**：`POST /upload` 正文实收字节数由响应体 `upload size:<N>` 返回。回执来自服务端解析的 Content-Length，不是 TCP 已读字节：声明 1000 只发 500 时服务端挂起等待，不回执（`out12.json`、`out13.json`）。
- **协议已足够实现客户端双向测量**，不需要节点侧配合。T3 的 `V1MeasurementAdapter` 是纯客户端工作；T2 的 `adapter_id` 可登记为 `speedtest-cn-v2`，但发布门的一致性要求需要 Hub 侧补一处投影（见「Hub 适配器契约建议」）。
- **对既有表述的更正**：OpenSpec 设计第 4 条「真实门」要求可观测协议覆盖「状态和消息方向、轮次关联、下载有效边界/累计/终止、上传实收归因」；本协议可以全部满足。本报告交付时[联调状态](integration-status.md#3-测量适配器测速本身)里的「按节点协议实现 `wss://` 延迟、下载、上传测量」一句不准确；该页已按实测更正：只有延迟走 `wss://`，下载与上传走同一主机的 HTTPS 路径。T3 照旧句实现会拿不到任何吞吐数据。

## 一、连接与握手

### 实测观察

- **升级请求**：`GET /ws` + `Upgrade: websocket` + `Connection: Upgrade` + `Sec-WebSocket-Version: 13` + 随机 `Sec-WebSocket-Key`。响应 `HTTP/1.1 101 Switching Protocols`，返回 `Upgrade`、`Connection`、`Sec-WebSocket-Accept`，`Accept` 与 `SHA1(key + 258EAFA5-E914-47DA-95CA-C5AB0DC85B11)` 的 base64 一致（`out7.json` 之外由 `wsprobe` 系列逐次核验）。
- **不需要 Origin。** 不带 `Origin` 也返回 101 并能收发（`out5.json` `no_origin`）。
- **不需要子协议。** 请求 `Sec-WebSocket-Protocol: speedtest` 时响应头不含 `Sec-WebSocket-Protocol`，仍 101（`out5.json` `subproto`）。
- **不协商扩展。** 请求 `Sec-WebSocket-Extensions: permessage-deflate` 时响应不含该头，二进制回显仍是原始字节（`wsprobe7.py` 输出）。
- **路径**：只有 `/ws` 精确路径。`/ws/` 返回 `404 page not found`；`/ws?ver=2`、`/ws?x=1` 都返回 101（`out5.json`）。查询参数无作用。
- **ALPN**：节点同时接受 `http/1.1` 与 `h2`。若协商到 `h2` 再发 HTTP/1.1 升级请求，服务端按 HTTP/2 帧解析，升级失败。客户端必须强制 `http/1.1` 或不做 ALPN 协商（`out9.json`、`wsprobe7.py`）。
- **TLS**：TLS 1.3，证书 `*.speedtest.cn`，由 GDCA 签发，有效期至 2027-02-11，默认信任库可校验通过（`out7.json` `tls_verified`）。
- **不需要首帧或鉴权参数。** 101 响应后可直接发帧；无欢迎帧、无非回显帧（`out1.json` `leftover_after_101_hex` 为空）。

### 推断

- 服务端实现是 Go 的 `golang.org/x/net/websocket` 或类似库：错误关闭帧文本是 `bad MASK`、`bad opcode 3`，与 Go 库的措辞一致。这解释了「未掩码帧被拒」「非 1/2/8/9/10 opcode 被拒」的行为，也说明每个连接都是独立 echo 处理器。

## 二、延迟测量

### 实测观察

| 场景 | 请求 | 响应 | 样本 |
| --- | --- | --- | --- |
| 文本回显 | `PING 1796150306950`（18 字节） | 同字节文本，opcode 1 | `out1.json` |
| 大写无关 | `ping 1` | 原样 `ping 1` | `out4.json` |
| 任意文本 | `hello`、`{}`、`HI`、`download`、`endDownload`、`GET /download?size=1024` | 均原样回显 | `out4.json`、`out8.json` |
| 二进制回显 | 1 KiB / 64 KiB / 256 KiB / 1 MiB 随机字节，opcode 2 | 同字节、同长度、单帧 FIN=1 | `out1.json`、`out9.json` |
| 控制帧 | opcode 9 `abc` | opcode 10 `abc` | `out5.json` |
| 未掩码帧 | 未掩码文本或二进制 | 关闭码 1002 `bad MASK` | `out4.json`、`out9.json` |
| 非法 opcode | opcode 3 | 关闭码 1002 `bad opcode 3` | `out7.json` |
| 客户端 close | close 1000 | 回 close 1000（`03e8`），无额外数据 | `out1.json` |
| 空闲超时 | 静默 30 秒 | 服务端 30.0 秒发送 FIN，无 close 帧 | `out11.json` |
| 活跃保活 | 每 10 秒 PING 一次，共 40 秒 | 每次正常回显，连接不断 | 补充观测 |

- 回显延迟：首节点 `PING` 往返 6.9–11.0 ms，二节点 10.1 ms，三节点 42.7 ms；64 KiB 二进制回显约 47–52 ms（`out1.json`、`out6.json`、`out10.json`）。这些数字只说明链路量级，不是节点负载指标。
- 服务端不发送主动消息。空闲 30 秒后直接 FIN，没有 close 帧；`send` 后 `recv` 得到 EOF（`out11.json`、`out10.json` `idle_30s`）。
- `/hello` 仍可用，返回 `hello v3.5.5`（`out2.json`）；但 `/hello` 是 HTTP 请求，前端在 `websocket` 模式下不把它用于测量。`/ping` 在节点上 `404`，前端 `/ping` 只对 `is_cdn=1` 的 CDN 节点走 HTTP 分支，当前公开池中 `is_cdn` 均为 `"0"`，该分支不适用。

### 前端口径（实测反混淆源码）

```js
// 选站阶段的独立 WS 类（chunk31 第 2226-2297 行）：新开连接，onopen 发 PING。
// 每收到回显，RTT = 本次收到 − 上次收到（a 初值是 onopen 前的 Date.now()）；
// 共 3 轮后取最小值，2.5 秒超时。第 3 帧只记录、不再发。
this.wsContent = "PING ";
this.wsTime = 2500;
this.pingCount = 3;
let s = 0, a = Date.now(); const u = [];
ws.onopen = () => { ws.send("PING " + Date.now()); };
ws.onmessage = (d) => {
  const r = Date.now();
  if (d.data.includes("ERROR")) return fail;
  u.push(r - a); a = r;
  if (++s < this.pingCount) ws.send("PING " + r);
  if (s === this.pingCount) done(Math.min(...u));
};
```

- 这条连接在选站时 `close(!1)` 只清除超时、**不关闭连接**；`close()` 的默认值才是 `ws.close()`。
- 独立 WS 类由另一套 `pingTestList` 使用（`chunk31` 第 2825-2850 行按 `appType` 选 `wx-mini` / `douyin-mini` / `kuaishou-mini` / `baidu-mini` / 浏览器变体），它有自己的节点列表。测速页的 `pingTest`（第 5840 行的 `new T()`）是另一套类：非 CDN 节点走 `runPing` 的 `HI` + 11 帧逻辑，`is_cdn=1` 才走 HTTP ping。两者协议相同，统计口径不同。

```js
// pingTest 类（chunk31 第 3846-3925 行）：onopen 发 "HI"，之后每收到一帧发下一个 PING。
// u 统计已收到的帧数；第 2 帧后确认节点；u<=10 时发下一帧 PING，共发出 10 个时间戳；
// u==11 时用这 10 个时间戳的相邻差算 IQM。closeAll 只关闭其他候选节点，不关闭本连接。
let u = 0;
p.onopen = () => p.send("HI");
p.onmessage = (t) => {
  if (t.data.includes("ERROR")) return pingError(i);
  u++;
  closeAll(i);
  if (u === 2) confirmNodeInfoCallback(wsNodeList[i]);
  if (u <= 10) { const now = Date.now(); l.push(now); p.send("PING " + now); }
  if (u === 11) { /* convertPing(l) + getIqm */ }
};
```

- 延迟取 **IQM**（去掉上下四分位后按四分位加权平均），抖动取相邻 RTT 差的绝对值的平均（`chunk31.deobfuscated.js` 第 4185-4290 行 `convertJitter`、`convertPing`、`getIqm`）。
- **前端两处延迟算法不同**：pingTest 与独立 WS 类记录的是「**相邻两次收到帧的时间差**」，不是「本次发送到本次收到」；busyPing 用的才是 `receiveList[i] − sendList[i]` 的同序号收发差（第 4696-4716 行）。前者依赖「收到上一帧后立刻发下一帧」，误差包含本地发送与事件循环开销；后者更接近真实 RTT。
- 小程序分支使用 `wx.connectSocket({ url })`，`onOpen` / `onMessage` 与浏览器一致（`chunk31.deobfuscated.js` 第 2352 行的 `wx.connectSocket`，及同结构的三份平台分支）。

### 推断

- `HI` 是「确认节点」的语义：pingTest 收到 2 帧后才回调确认，第 3 帧起才开始计 PING。服务端对 `HI` 也原样回显，所以回显本身不含语义，`HI` 只是前端约定的首帧。
- 服务端不校验文本内容与时间戳，回显是原样字节。因此最小延迟测量只需「发一帧、等一帧、取时间差」，不必模仿 11 帧序列。前端 11 帧是为了取 IQM 和抖动。

## 三、下载测量

### 实测观察

- `GET /download` 无 `size` 或 `size` 非法（`0`、`-1`、`abc`、`1.5`、`1e8`、空、超大整数溢出）时返回 8 字节文本 `download`，`text/plain`，`Content-Length: 8`（`out2.json`、`out3.json`、`out14.json`）。
- `GET /download?size=N` 对正整数 `N`：
  - `N < 10 MiB` 时 `Content-Length` 恒为 `10485760`（10 MiB），即服务端抬到最小值；
  - `N ≥ 10 MiB` 时 `Content-Length` 等于 `N`；
  - `Content-Type: application/octet-stream`，`Content-Disposition: attachment; filename=download`，正文全是 `0x00`（`out3.json`、`out6.json`、`out14.json`）。
- 前端请求的默认 `size` 是 `100000000`（约 100 MB，`chunk31.deobfuscated.js` 第 5863 行 `downloadFileSize = 1e8`），实际 URL 为 `GET <downloadUrl>?size=100000000&r=<Math.random()>`（第 6917-6921 行）。`r` 只是防缓存参数。
- 服务端忽略 `Range` 请求头：`Range: bytes=0-65535` 仍返回 `200` 和完整 `Content-Length`（`out7.json`）。
- 三个节点行为一致（`out10.json`）。
- CDN 节点（`is_cdn=1`）走另一条 URL 构造，优先 `download_urls.download`，否则 `<download_base_url|downloadUrl 去查询串去尾斜杠>/download?r=...`，不带 `size`（`chunk31.deobfuscated.js` 第 6034-6048 行）。当前公开池没有 `is_cdn=1` 节点。

### 前端口径

- 4 条并发 XHR（`maxDownloadConnect = 4`），每条 `GET <url>?size=<downloadFileSize>&r=<random>`。
- 用 `XMLHttpRequest.progress` 的 `loaded` 累加**实际到达字节**，`bytesTransferred` 是有效载荷口径。
- 下载上限 `downloadCapBytes`（初始 10 MiB，网速 ≥180 Mbps 时抬到 12 MiB）及其到量 abort 都**只对 `is_cdn=1` 节点生效**（`chunk31.deobfuscated.js` 第 6555-6575 行设置、第 6869-6877 行判断）。普通节点不设字节上限，靠时长结束。「到量 abort」不是所有节点的行为。
- 测速时长上限 15 秒（`downloadTime = 15e3`），到点后 `abort()`（第 6578-6582 行的结束判断）。普通节点实际以时长结束，而不是以字节上限结束。

### 推断

- `size` 的语义是「要多少字节」，不是「限速」。服务端把小于 10 MiB 的请求抬到 10 MiB，说明 10 MiB 是服务端认为有意义的最小样本。
- 下载的有效字节数应以客户端实际读到的字节为准，不能用 `Content-Length`，因为服务端会抬高最小值，也可能在客户端 abort 时还没发完。

## 四、上传测量

### 实测观察

- `POST /upload` 正文任意字节，响应 `200` 和纯文本 `upload size:<N>`，其中 `N` 是服务端按 `Content-Length` 解析并实际收满的字节数（`out2.json`、`out3.json`、`out6.json`）。
- `Content-Type` 无要求：不设、`application/octet-stream`、`multipart/form-data` 都按整个请求体计（`out3.json`、`out7.json`）。
- 分块传输（`Transfer-Encoding: chunked`）时回执为 `upload size:-1`，即服务端不解析 chunked（`httpprobe5.py` 输出）。
- 声明 `Content-Length: 1000` 只发 500 字节：服务端 4 秒内不响应（等待剩余字节）；声明 500 发 1000 字节：回执 `upload size:500`，多余字节被丢弃（`out12.json`、`out13.json`）。
- `GET /upload` 返回 `405`（`out5.json` `upload_get`）。

### 前端口径

- 4 条并发 XHR，`POST <uploadUrl>?r=<random>`，`Content-Type: application/octet-stream`，正文是一个 `Blob`。
- Blob 内容：浏览器用 `uploadFileSize = 1e8`（100 MB）的全零 `ArrayBuffer` 构造；iOS 用 1 MiB 随机 `Uint32Array` 构造（`chunk31.deobfuscated.js` 第 6202-6218 行）。iOS 分支另有「探测上传是否可用」的 1 MiB `judgeUploadBlob` 前置请求。
- 字节数取 `XMLHttpRequest.upload.onprogress` 的 `loaded` 累加；服务端回执只用于确认（前端没有解析 `upload size:` 的代码）。

### 推断

- 回执语义是「服务端收满 Content-Length」，可以作为 `upload_end_receipt.server_received_bytes` 的来源。但它不是应用层协议字段，格式固定为 `upload size:<N>`，任何解析都必须以 `<N>` 与客户端声明一致为准。
- 服务端不做应用层校验，所以上传的完整性只能靠客户端字节数 + 回执 N 相同来证明。

## 五、错误与取消

### 实测观察

| 情形 | 服务端行为 | 样本 |
| --- | --- | --- |
| 非 `GET /ws` 的普通请求 | `400 Bad Request`，带 `Sec-WebSocket-Version: 13` | `out5.json` |
| 未掩码帧 | close 1002 `bad MASK` | `out4.json`、`out9.json` |
| 非法 opcode（3） | close 1002 `bad opcode 3` | `out7.json` |
| 客户端 close 1000 | 回 close 1000 | `out1.json` |
| 静默 30 秒 | FIN，无 close 帧 | `out11.json` |
| 超过 30 秒后再写 | 写成功但读到 EOF（半开连接） | `out11.json` |
| 文本含 `ERROR` | 服务端照常回显，不特殊处理；前端把它当失败 | `out4.json` |
| `/ws/` | `404 page not found` | `out5.json` |
| `/download?size` 非法 | 8 字节 `download` | 第三节 |

- 前端把回显文本包含 `ERROR` 当作失败（`chunk31.deobfuscated.js` 第 3879 行、第 4732 行），但实测服务端不会主动发 `ERROR`。
- 取消：WS 用 `close(1000)`；HTTP 用 `xhr.abort()`。前端在超时（15 秒）、达到下载上限、切换节点、页面卸载时都会 abort。

### 推断

- 30 秒空闲是服务端的连接保活上限，前端在测速期间每轮 worker（约 100 ms 间隔）都会发 PING，所以不会触发。延迟测量如果保持长连接，必须保证间隔 < 30 秒。
- 半开状态（服务端已 FIN、客户端仍可写）意味着客户端必须用心跳或读超时主动发现断连，不能只依赖写成功。

## 六、未确定项

以下无法从公开观测或前端产物确定，任何实现都需要写清假设：

1. **服务端是 Go 库还是自定义实现。** 错误文本与 Go 库一致，但不足以定论。若后续节点更换实现，回显、错误文本、空闲超时都可能变。
2. **`HI` 的语义。** 前端在收到 2 帧后才确认节点，但服务端对 `HI` 也只是回显。前端为什么要求 2 帧（而不是 1 帧）无法从产物判断。
3. **`endDownload` 的用途。** 常量 `splitContent = "endDownload"` 会作为 `startSend(e)` 的参数发出去（`chunk31.deobfuscated.js` 第 6608-6612 行的 `busyPing.startSend(getSplitContent())`，触发第 4672-4676 行的 `wsCase.send`），但服务端同样只回显，前端随后也不解析这个回显。无法确定它是「通知服务端下载结束」还是仅仅被当作一个分隔标记。
4. **10 MiB 最小下载、30 秒空闲、`upload size:-1` 是否为所有节点共用。** 只核对了 3 个节点，且都来自同一实现版本 `v3.5.5`。
5. **`is_cdn=1` 分支的真实行为。** 公开池没有 CDN 节点，只能从源码推断。
6. **上传回执在慢网络或服务端超时下的行为。** 未测：未验证服务端是否有上传超时、部分收满后是否回执。
7. **`/download` 是否有速率限制或频率限制。** 未测：低强度观测不足以发现限速。
8. **小程序 `wx.connectSocket` 在同一协议下的实际行为。** 协议层已由浏览器 WebSocket 验证；小程序宿主是否对文本/二进制帧做额外处理（如自动解压、字符串截断）需要在真实小程序里确认。

## 七、对 T3 实现的直接指导

### 延迟

```text
1. wss 连接：GET /ws，TLS SNI=<host>，显式或省略端口均可；强制 http/1.1 或不做 ALPN。
2. 等 101，校验 Sec-WebSocket-Accept。
3. send 文本帧 "PING <客户端单调时钟毫秒>"。
4. recv 一帧，若 opcode=1 且 data 包含 "ERROR" → 失败；否则 RTT = 收到时刻 − 发送时刻。
5. 重复 N 轮（前端 N=3，取最小值；11 帧取 IQM 是前端自己的统计口径，非协议要求）。
6. 取消：close(1000)；超时 2.5 秒（选站）或阶段预算（测速）。
7. 不要在 30 秒内无帧；长连接场景每轮测速周期发 PING 即可。
```

- 不要用 `/hello` 做延迟，它是 HTTP 请求，不是 WS 往返，也不是 TCP RTT。
- `PING` 后面必须带客户端时间戳（前端用 `Date.now()`），但服务端不解析它；实现可发任意文本，但为了与节点现有行为一致，建议保持 `PING <ts>`。
- 抖动按相邻 RTT 差绝对值平均；口径与前端一致更利于成绩比较。

### 下载

```text
1. GET https://<host>:51090/download?size=<N>&r=<random>
   - N 建议 ≥ 10 MiB（服务端最小 10 MiB）；小于 10 MiB 时 Content-Length 仍为 10 MiB。
2. 读正文，按实际收到字节累加；不要信 Content-Length 作为有效字节。
3. 结束条件：达到客户端字节上限、达到阶段时长、达到轮次预算；到点 abort。
4. 不能把 /download 无 size 的 8 字节响应当作成功样本。
5. 取消：xhr.abort()；不计已 abort 的字节为完整样本，按项目「部分/无有效完结不算成功」处理。
```

- 单轮实现建议：1 条连接、`size` 取 10 MiB 级别即可；下发的 `budget` 每方向「10 秒或流量上限，先到先停」，到量或到点任一先满足就停。
- 不要依赖 `Range`，节点忽略它。
- 有效字节口径：客户端实际读到的字节；`download_end.effective_bytes` 应使用这个值。

### 上传

```text
1. POST https://<host>:51090/upload?r=<random>
   Content-Type: application/octet-stream
   正文：<N> 字节随机或零填充（N 受阶段预算和总预算约束）
2. 读响应体，匹配 ^upload size:(\d+)$。
3. 服务端收满 Content-Length 才回执；N 应与正文长度一致，回执数值应等于 N。
4. N 必须小于阶段与总预算；不要发 chunked，服务端回 -1。
5. 取消：xhr.abort()；abort 后不得构造回执。
```

- `upload_end_receipt.server_received_bytes` 取回执里的 `<N>`，并与客户端发送字节交叉校验；不一致即失败。
- 若回执不是 `upload size:<N>`（例如超时、连接断开、`-1`），按失败处理，不续期健康。
- iOS 分支的 1 MiB 探测请求是前端兼容性措施，协议层不要求。

### 版本与端点

- 节点 `ver` 必须是 `"2"`；`hello` 以 `hello v3.5.` 开头。
- WS 与 HTTP 同一主机、同一 51090 端口；`/ws`、`/download`、`/upload`、`/hello` 共用这一 authority。
- 不改写端点、不加查询参数（`r` 除外）。

## 八、Hub 适配器契约建议

### `adapter_id` 命名与版本

建议值：`speedtest-cn-v2`。

- 依据：协议与 `ver=2`、`current_version=v3.5.5` 绑定；公开池当前全部 `ver=2`，`ver=1` 是 Ookla/LibreSpeed 2.11，不得共用同一 `adapter_id`。
- 版本策略：`adapter_id` 只在下述任一变化时升版，并在 `endpoint_revision` 上体现：WS 回显语义、`/download` 的 `size` 语义、`/upload` 回执格式、必需端点集合、鉴权或首帧要求。节点实现变化但协议不变时不需升版。
- 命名必须满足 `token()`：1–128 个 ASCII 字母数字或 `._-`，`speedtest-cn-v2` 满足。
- Hub 的 `supported(adapter_id)` 是发布门注入的闭包（`publication_gate.rs:433`），`speedtest-cn-v2` 需加入白名单后才会被投影。

### 三类测量的最小可验证定义

| 测量 | 客户端发送 | 期望回执或结束 | 失败判定 | 取消 |
| --- | --- | --- | --- | --- |
| 延迟 | WS 文本帧 `PING <ts>`；阶段内 ≥1 轮 | 同连接收到一帧非 `ERROR` 文本帧 | 101 失败、2.5 秒/阶段预算超时、close 1002、收到含 `ERROR` 的帧 | `close(1000)`；不产生延迟样本 |
| 下载 | `GET /download?size=N&r=<random>`，N ≥ 10 MiB 且 ≤ 预算 | 客户端读到的有效字节 ≥1，且完成一轮（到上限或阶段结束） | 8 字节 `download`、非 200、正文截断、abort 前无有效字节 | `abort()`；不产生 `DownloadEnd` |
| 上传 | `POST /upload?r=<random>`，正文 N 字节 | 响应体 `upload size:<N>`，N 等于发送字节 | 非 200、回执格式不符、`upload size:-1`、N 不一致、超时 | `abort()`；不产生 `UploadReceipt` |

- 三类测量的**计时**：延迟用单调时钟差值；下载/上传用「首字节 / 首响应」到「结束」的单调时钟差，口径要与 `DownloadEnd.elapsed_ms` / `UploadReceipt.elapsed_ms` 的 1–`downloadMaxMs`／`uploadMaxMs`（默认 10000）对应。
- 轮次关联：`round` 必须在客户端生成，并同时出现在 `DownloadEnd.round` 与 `UploadReceipt.ack_round`；服务端不返回轮次，客户端不能从响应推导。
- 消耗计量：`ConsumedPayload.download_bytes` = 客户端实际读到的下载字节；`upload_bytes` = 客户端实际发送的正文字节。两者之和 ≤ `Budget.total_max_bytes`（默认 10 GB + 1 GB，由 `settings.products.precision_speed.budget` 配置）。

### 哪些字段必须由节点侧提供，哪些可由 Hub 推导

**节点侧（或公开网页接口）提供**：

- `id`、`host`、`province`、`city`、`operator`、`ver`、`current_version`
- `pingUrl`、`downloadUrl`、`uploadUrl`、`websocketUrl`
- `is_cdn`（决定是否走 CDN 分支；当前公开池全为 `0`）

**Hub 从探测推导**：

- `adapter_id`（由 `ver=2` 与端点集合推导）
- `endpoint_fingerprint`（四个 URL 的散列）
- 完成证据（`DownloadEnd`、`UploadReceipt`、`ConsumedPayload`）
- 健康有效期、预算消耗

**必须由节点侧确认、Hub 不能推导**：

- `size` 的最小值语义（当前观测为 10 MiB，但无文档，节点可能改）
- 空闲超时（当前 30 秒）
- 回执格式（`upload size:<N>`）
- 若节点升级 `ver`，协议是否变化

### 对 `publication_gate.rs` 的约束

**当前实现无法直接使用本协议的完成证据。** 原因：

1. `Endpoints` 只承载 `socket_url` 与 `control`（`publication_gate.rs:106-148`），`Candidate` 也只输出 `socketUrl` + `control`（第 30-49 行）。本协议需要下载与上传两个 HTTPS 端点，现有投影没有字段承载它们。
2. `Control` 只有 `HttpsRequest { url }` 与 `Socket` 两个变体（第 51-60 行）。本协议同时需要 WS 延迟和两个 HTTP 端点，无法用单个变体表达。
3. `Completion::is_valid`（第 341-368 行）要求 `download_end`、`upload_end_receipt`、`consumed_payload` 三者齐全，且 `elapsed_ms` 在 1–`downloadMaxMs`／`uploadMaxMs`（默认 10000 ms）、`effective_bytes`/`server_received_bytes` 在 1..=预算内。本协议可以产出这些值，前提是候选里能拿到 `downloadUrl` 与 `uploadUrl`。
4. `EndpointFacts`、`MeasurementBinding`、`Node`、`Member` 都已带 `adapter_id`（`publication_gate.rs:270`、第 296 行、第 384 行；`publication_facts.rs:44`），所以 `adapter_id` 本身不是阻塞点，阻塞点是端点与 `control` 的表达能力。

建议的最小改动方向（供 T2/T3 协调，不属本调研交付）：

- 在 `Control` 增加能同时表达 `socketUrl` + `downloadUrl` + `uploadUrl` 的变体，或让 `Endpoints` 直接持有三个 URL；新增字段必须进入 `Endpoints::fingerprint` 与 `Member`/`EndpointFacts` 的绑定。
- 在 `supported()` 白名单中加入 `speedtest-cn-v2`。
- 否则，即使实现了 `V1MeasurementAdapter`，候选也拿不到下载/上传 URL，`download_end` 与 `upload_end_receipt` 无法构造，发布门始终关门。

### 若协议无法逆向的替代方案

本协议已经可逆向且可复现，不需要退到替代方案。若未来节点更换实现导致回显或 `size` 语义失效，替代方案是**只下发握手质量、不使用吞吐**：候选只声明 `Control::Socket`，`Completion` 不构造 `download_end`/`upload_end_receipt`，`Completion::is_valid` 会直接返回 `false`。这等于关闭真实门，不能发布任何节点；它不是可接受的长期方案，只应作为故障时的明确降级，并触发重新调研。

## 九、验证过程

- 观测时间：2026-12-02 02:38–03:00 CST。
- 环境：本机 Linux，TLS 由系统信任库校验，节点为公开节点池中的 `node-103-27-27-20`、`node-116-77-75-235`、`node-111-20-163-124`。
- 强度：每类不超过 5 轮，单帧不超过 64 KiB；另有一次 1 MiB 单帧回显和一次 256 KiB 回显，用于确认单帧分帧行为，均只读、无写入。
- 前端产物：`www.speedtest.cn` 首页 + 235 个懒加载 chunk，反混淆脚本与节选见 fixtures。反混淆结果只保留协议相关片段，未修改任何线上资源。
- 内容提交：`d833b5ef4190cf917bbbc18418aa4aee9bf0349e`（报告、样本与脚本；用 `git show d833b5e --stat` 核对 35 个文件）。
- 补记提交：只追加内容提交的 SHA 与本节，不改报告结论。用 `git log -- docs/miniapps/precision-speed/ws-protocol-research.md` 可看到两条。
- 验证：`python3 -I -m py_compile` 通过（全部探测脚本）；`sha256sum -c SHA256SUMS` 通过（32 个文件）；报告与 fixtures README 的相对链接逐条解析存在。本次没有 Rust 代码改动，因此未运行 `cargo fmt` / `clippy` / `test` / `api-docs --check`。

## 十、需要下游更正的既有表述

本次只交付调研，没有改下列文档。它们把「WS 承载吞吐」当作现行前提，T2/T3 实施前应按本报告更正：

| 位置 | 现表述 | 应改为 |
| --- | --- | --- |
| [`integration-status.md:56`](integration-status.md#3-测量适配器测速本身) | 「按节点协议实现 `wss://` 延迟、下载、上传测量」 | 延迟走 `wss://`；下载与上传走同主机 HTTPS `/download`、`/upload`（已更正） |
| [`product-and-node-plan.md:40`](product-and-node-plan.md) | 「先核实探测和测速额度及 WebSocket 完整上下行口径」 | 完整上下行口径为 WS 延迟 + HTTP 下载字节 + HTTP 上传实收回执（已更正） |
| [`dispatch-plan.md:14`](dispatch-plan.md) | 「网页节点先验 WebSocket 完整上下行」 | 同上；WS 升级只能证明延迟通道可用（已更正） |
| [`verification.md:5`](verification.md) | 「网页目录、WebSocket 完整上下行……不在这些证据的范围内」 | 术语按同一口径调整，结论不变（已更正） |
| `common-test/speedtest-test` 的 `docs/speedtest-cn-reverse-engineering.md:127` | 「真实上下行由前端 `pingType="websocket"` 在 `wss://.../ws` 上完成」 | `pingType` 只决定延迟方式；吞吐端点是 HTTP（该仓只读，未修改） |

## 十一、参考

- 上游调研仓库：`common-test/speedtest-test` 的 `docs/speedtest-cn-reverse-engineering.md` 与 `scripts/health_check.py`（只读）。
- 现有节点探测实现：[`probe.rs`](../../../src/miniapps/precision_speed/catalog/web_job/probe.rs)、[`node.rs`](../../../src/miniapps/precision_speed/catalog/web_job/node.rs)、[`publication_gate.rs`](../../../src/miniapps/precision_speed/catalog/publication_gate.rs)。
- 产品与预算约束：[产品、配置与自维护测速节点规划](product-and-node-plan.md)、[OpenSpec 设计](../../../openspec/changes/archive/2026-12-07-add-precision-speed-testing/design.md)。
