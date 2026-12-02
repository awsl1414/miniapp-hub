# speedtest.cn 节点来源观测样本（2026-12-02）

本目录是[节点来源调研](../../node-source-research.md)的原始证据。所有观测均为公开、无需登录、低强度：每类参数集 ≤10 轮，单次响应 ≤64 KiB，无写入、无压测、无绕过鉴权。依赖 Python 3.9+ 与 `openssl` CLI。

## 结论要点

`nodes-api.speedtest.cn` 的 `domainType=2` 是 HTTPS 池开关：带上它并配 `https=1` 才返回 `https="1"`、DNS 主机、`https/wss` 端点的节点。不带它时返回 `https="0"`、IP 字面量、`http/ws` 的明文池。

## 文件

| 文件 | 内容 |
| --- | --- |
| `api_probe.py` → `out_api_probe.json` | 14 组参数/UA/Referer 变体，记录条数、`https` 标记、主机形态、`meta.ip` |
| `param_isolation.py` → `out_param_isolation.json` | 逐键剔除，定位 `domainType` 为切换开关 |
| `domaintype_matrix.py` → `out_domaintype_matrix.json` | `domainType` 取值 × `https` × `limitNodePage` 组合 |
| `fetch_https_nodes.py` → `out_https_nodes.json` | 网页前端参数的完整 15 条 HTTPS 节点原始记录 |
| `node_tls_probe.py` → `out_https_tls.json` | 15 条逐节点 TLS 握手 + `GET /hello` |
| `out_https_stability.json` | 同一参数集连续 3 轮，验证池稳定 |
| `alt_sources_probe.py` → `out_alt_sources.json` | 其他 speedtest.cn 主机、Ookla 公开接口等 13 个端点 |
| `community_https_probe.py` → `out_community_https.json` | 社区表 35 条 HTTPS 节点的 TLS + `/hello` |
| `sample_CN.csv` | 社区表固定样本 `speedtest.cn-CN-ID@ee73bff:CN.csv`，SHA-256 `c563f6c3…` |
| `sample_librespeed_servers.json` | LibreSpeed 官方公开实例列表快照（23 条） |
| `SHA256SUMS` | 上述文件校验和 |

## 复现

```sh
cd docs/miniapps/precision-speed/fixtures/node-source-20261202
python3 -I param_isolation.py > out_param_isolation.json
python3 -I domaintype_matrix.py > out_domaintype_matrix.json
python3 -I fetch_https_nodes.py > out_https_nodes.json
python3 -I node_tls_probe.py < out_https_nodes.json > out_https_tls.json
python3 -I alt_sources_probe.py > out_alt_sources.json
python3 -I community_https_probe.py < sample_CN.csv > out_community_https.json
sha256sum -c SHA256SUMS
```

节点会下线或改变行为，复现的条数与可达性不必与样本逐字节一致；`domainType=2` 切换 HTTPS 池这一点是稳定结论。

## 脱敏

样本不含 Cookie、令牌、账号或私有凭据；节点主机名、IP、响应头与正文均来自公开接口与公开网页产物。`meta.ip` 是本机出口地址，已在公开接口自身返回中，未额外关联。
