# 私有上传回归

本集合仅针对 `examples/bruno_private_files.rs` 启动的回环合成服务。示例使用独享 F1 测试库中的单次 UUID schema、临时私有目录和合成身份；没有签发、封存或读取夹具 HTTP 路由，也不调用微信。有效、错应用、错字段、超限、封存冲突和写意图失败分别断言状态和 `no-store`，错误同时核对响应代码。事务、并发、撤销和派生物读取由 Rust 用例验证。

先加载经批准的独享回环数据库环境。在仓库根目录执行：

```sh
export TURBOJPEG_SOURCE=vendor TURBOJPEG_STATIC=1
cargo build --locked --example bruno_private_files
fixture=$(mktemp -d)
export F1_BRUNO_ENV="$fixture/env.json"
# 用本机批准的数据库封装切到 F1 专库；命令从仓库根目录运行。
python3 "$F1_LOOPBACK_WRAPPER" run-f1 target/debug/examples/bruno_private_files &
server=$!
trap 'kill -TERM "$server" 2>/dev/null || true; wait "$server" || true; rm -rf "$fixture"' EXIT
until test -s "$F1_BRUNO_ENV"; do kill -0 "$server" || exit 1; sleep 0.25; done
mkdir -p target/bruno
(cd tests/bruno && bru run platform/private_files --env-file "$F1_BRUNO_ENV" \
  --reporter-skip-all-headers --reporter-skip-body \
  --reporter-junit ../../target/bruno/f1-junit.xml)
```

`F1_BRUNO_ENV` 必须尚不存在，示例以 0600 权限创建。它包含短期合成授权，不打印、不提交、不上传此文件及请求正文。结束后发送 TERM 让示例清理自己的 schema，再移除临时环境文件。不要以其它目标覆盖 `baseUrl`。
