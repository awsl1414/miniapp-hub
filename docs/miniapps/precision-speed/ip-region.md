# Precision Speed 离线 IP 归属

## 固定构件

使用 ip2region 社区发布版 [`v3.19.0`](https://github.com/lionsoul2014/ip2region/releases/tag/v3.19.0) 对应的提交 [`d003e9ea1cbce169488cea7d7de3ac6d6fd00249`](https://github.com/lionsoul2014/ip2region/tree/d003e9ea1cbce169488cea7d7de3ac6d6fd00249)。两个文件均为 XDB v3、4 字节指针、向量索引，记录为 UTF-8 的 `国家|省份|城市|ISP|国家两字母代码`。

| 家族和上游文件 | 字节 | SHA-256（对官方提交中的原始字节实测） |
| --- | ---: | --- |
| IPv4 [`ip2region_v4.xdb`](https://raw.githubusercontent.com/lionsoul2014/ip2region/d003e9ea1cbce169488cea7d7de3ac6d6fd00249/data/ip2region_v4.xdb) | 11122742 | `a12ad5aca1277d67e525efcda531a20cc0d654ff4f087150d45bc17fca4bc260` |
| IPv6 [`ip2region_v6.xdb`](https://raw.githubusercontent.com/lionsoul2014/ip2region/d003e9ea1cbce169488cea7d7de3ac6d6fd00249/data/ip2region_v6.xdb) | 37277813 | `939f6b46bd2b8bec3cf7c5ceb8ba782266ae9b1f35b5ba7916700dec0b7506ed` |

**数据。** [固定版数据说明](https://github.com/lionsoul2014/ip2region/blob/d003e9ea1cbce169488cea7d7de3ac6d6fd00249/data/README_zh.md)列出了上述两个 XDB，[官方社区说明](https://www.ip2region.net/search/demo)区分 GitHub/Gitee 仓库的免费数据与另售的商用数据。根 `LICENSE.md` 的许可声明针对软件；固定版 `data/` 未单独声明数据许可证或再分发条款。部署方从官方固定提交直接取得这些免费文件，在 Hub 内离线使用，不需要账号、密钥或按次配额。保留来源和校验记录，不随 Hub、镜像或安装包再分发数据；需要向第三方转发、镜像或销售时，应另向上游核实数据授权。免费版不定期更新，无精度或更新频率承诺。

**软件。** [根许可证](https://github.com/lionsoul2014/ip2region/blob/d003e9ea1cbce169488cea7d7de3ac6d6fd00249/LICENSE.md)允许按 Apache-2.0 或 MIT 使用、修改和分发软件，所用 [Rust 清单](https://github.com/lionsoul2014/ip2region/blob/d003e9ea1cbce169488cea7d7de3ac6d6fd00249/binding/rust/ip2region/Cargo.toml)声明 Apache-2.0、最低 Rust 1.89。分发软件遵守 Apache-2.0 的许可证、声明和修改标注等要求。Cargo 锁定同一官方稳定发布提交中的 `ip2region 0.2.1` 及其 `maker 0.2.0`，在稳定 Rust 1.100.0 验证。Crates.io 上同名 `ip2region 0.1.0` 来自另一个仓库，不是此双栈实现；不用可变的 `master`，避免向量索引和字段格式随上游分支变动。

## 准备、加载和回退

1. 在服务工作树之外准备一个境内部署目录（下文用 `XDB_DIR` 表示）。使用表中固定链接获取文件，按原名存放，并创建以下 `SHA256SUMS`：

   ```text
   a12ad5aca1277d67e525efcda531a20cc0d654ff4f087150d45bc17fca4bc260  ip2region_v4.xdb
   939f6b46bd2b8bec3cf7c5ceb8ba782266ae9b1f35b5ba7916700dec0b7506ed  ip2region_v6.xdb
   ```

2. 运行 `(cd "$XDB_DIR" && shasum -a 256 -c SHA256SUMS)`。清单预期值来自已审核版本，而不是从待验文件临时生成。限制部署目录写权限，进程只需读取权限及可写、容量足够的本地临时目录。文件不提交 Git，也不在服务启动或处理请求时下载。
3. 启动或后台装载方调用 `OfflineRegionLookup::reload(directory, COMMUNITY_V3_19_0).await`，记录版本和加载结果，不记录地址或原始归属记录。组件对两个文件分别复制、校验长度、散列、头和向量索引，再整体发布。上游客户端每次读取会重开文件；运行时仅访问私有临时副本，来自同一不可变快照，外部目录的替换不会影响查询。每个家族缓存 512 KiB 向量索引，不把整个数据文件缓存进进程。预留当前和待发布两对临时副本的磁盘空间（本版约 97 MB 合计，另为尚有在途读者的旧版本留余量），单个文件上限 128 MiB。进程异常退出后，由部署维护方清理不再使用的 `precision-speed-xdb-` 临时目录；不要删除运行中实例的目录。
4. 更新时先在新目录备齐同版的两个文件，并从独立审核记录传入同一版的 `XdbChecksums`。后台只处理一个装载任务；两文件都核验成功才替换当前版本，失败保留原版本，首次失败则没有归属提示。不要把一新一旧手工拼成一对。回退时传入上一版目录和其原始校验值，经相同校验后统一切换；新查询读新快照，开始中的查询可结束于旧快照。

## 候选模块接线

候选模块可注入 `Arc<dyn RegionLookup>`；生产实现为 `OfflineRegionLookup`，受控测试可直接构造 `RegionHint`。调用方先完成授权、代理判断和可信公网来源筛选，再向 `lookup(IpAddr)` 传入地址；本模块接受 IPv4、IPv6 和 IPv4 映射 IPv6，不替代入口验证。默认本地预算 10 毫秒，单实例最多四个阻塞任务，不等待空闲槽；超时丢弃提示，已经开始的阻塞读取仍占槽直至退出。缺少完整快照、文件读取异常、查询超时、繁忙或结果未知时均返回 `None`，由调用方按通用条件选站。此模块不连接网络，不持久化或记录地址。

`RegionHint` 只包含省、市和运营商的可选规范值。目录侧可复用 `normalize_province`、`normalize_city` 和 `Operator::from_name` 比较短名、省市后缀、自治区全称及常用运营商别名。只采用 `中国` / `CN` 的记录，排除港澳台；未知或空字段不参与匹配。省份限于大陆行政区，城市去掉 `市` 或 `地区` 后缀后保留中文短名，运营商只识别移动、电信、联通、广电的明确别名。任一已知字段都可以作为弱提示；数据不用于确认实际位置或接入运营商。

## 离线复验

```sh
cargo test --locked --lib miniapps::precision_speed::ip_region
PRECISION_SPEED_XDB_DIR="$XDB_DIR" cargo test --locked --lib \
  miniapps::precision_speed::ip_region::tests::verified_community_artifacts_are_compatible \
  -- --ignored --exact
```

第一条按 [合成记录](../../../tests/fixtures/precision_speed/ip_region/records.tsv) 在临时目录生成双栈 XDB，覆盖双栈匹配、未知、损坏、缺失、预算、部分更新和完整切换。样例只使用文档保留网段，不改变入口公网判定。生成步骤：测试里的 `fixture` 按版本和家族筛选行；写 256 字节头和零填充向量表，按行拼接 UTF-8 记录，再写分段地址、长度、数据偏移及向量桶首尾偏移。时间字段为零，IPv4 地址用小端、IPv6 用网络字节序。`fixture_hashes_are_reproducible` 固定并检查四份生成文件的 SHA-256。

第二条不会下载文件，通过生产加载路径核验公开构件并读取[上游 Rust 文档](https://github.com/lionsoul2014/ip2region/blob/d003e9ea1cbce169488cea7d7de3ac6d6fd00249/binding/rust/README_zh.md)给出的 IPv4 样例、由公开 IPv6 样例去除主机位得到的地址，以及保留地址。期望结果为福建福州（运营商未知）、广东深圳电信和无提示；不是对真实用户出口的验收。
