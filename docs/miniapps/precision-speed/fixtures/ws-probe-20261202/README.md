# speedtest.cn ver=2 节点观测样本（2026-12-02）

本目录是[协议报告](../../ws-protocol-research.md)的原始证据。所有观测均为公开、无需登录、低强度：每类不超过 5 轮，单帧不超过 64 KiB，另有一次 1 MiB 单帧回显用于确认分帧行为。脚本只读节点，不写入、不压测、不绕过鉴权。

## 文件

| 文件 | 内容 |
| --- | --- |
| `out1.json` | 首个节点上的 WS 握手、`PING`/`HI` 回显、1 KiB 与 64 KiB 二进制回显、关闭帧 |
| `out2.json` | `/download` 与 `/upload` 的 HTTP 响应头与回执正文 |
| `out3.json` | `/download?size=` 归一化、HEAD、路径变体、上传回执 |
| `out4.json` | `endDownload` 文本、无时间戳 `PING`、无效文本、未掩码帧 |
| `out5.json` | 控制帧 ping/pong、空闲、`/ws` 路径变体、无 Origin、子协议、普通 GET |
| `out6.json` | 5 轮下载/上传/WS 往返样本（字节数与耗时） |
| `out7.json` | 证书信任链、Range 请求、multipart 上传、非法 opcode |
| `out8.json` | 10 个候选文本命令的回显核对 |
| `out9.json` | ALPN、未掩码二进制、64 KiB 与 256 KiB 单帧回显 |
| `out10.json` | 另两个健康节点的横向核对，以及 30 秒空闲后的状态 |
| `out11.json` | 空闲关闭时序（静默 30 秒后 EOF，无 close 帧） |
| `out12.json` | 声明字节数与实际字节数不一致时的上传行为 |
| `out13.json` | 回执来源判定：声明 1000 只发 500 时服务端等待 |
| `out14.json` | 前端默认 `size=100000000` 与最小 `size=2` 的响应头 |
| `*.py` | 生成对应 `out*.json` 的脚本，依赖标准库与 `openssl` |
| `speedtest-chunk31.protocol-excerpt.js` | 前端 chunk 31 反混淆后的协议相关节选 |
| `SHA256SUMS` | 上述文件的校验和 |

## 复现

```sh
cd docs/miniapps/precision-speed/fixtures/ws-probe-20261202
python3 -I wsprobe.py > out1.json
python3 -I httpprobe.py > out2.json
# 其余脚本同理；脚本内主机与 IP 来自公开 nodes-api 节点池
sha256sum -c SHA256SUMS
```

观测节点在采集时为 `node-103-27-27-20.speedtest.cn:51090`（`103.27.27.20`）；横向核对使用 `node-116-77-75-235` 与 `node-111-20-163-124`。节点会下线或改变行为，复现结果不必与样本逐字节一致。

## 脱敏

样本不含 Cookie、令牌、账号或私有凭据。节点主机名、IP、响应头和回显正文均来自公开接口与公开网页产物。
