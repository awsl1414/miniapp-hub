.DEFAULT_GOAL := help

DOCS_PORT ?= 8081
PROBE_URL ?= http://127.0.0.1:5150
SUITE ?= sessions
SCHEDULER_CONFIG ?= config/scheduler.yaml
export DOCS_PORT PROBE_URL SUITE SCHEDULER_CONFIG

.PHONY: help dev scheduler routes health openapi openapi-check openapi-target docs fmt fmt-check lint check test verify bruno spec-check

help:
	@printf '%s\n' \
	  '开发服务（前台运行，Ctrl+C 停止）' \
	  '  make dev              启动本机 Hub，沿用 .env 和开发配置' \
	  '  make scheduler        启动独立调度进程；只起 HTTP 服务时定时任务不会运行' \
	  '  make routes           检查开发配置并列出路由，不启动服务' \
	  '  make health           检查健康和就绪，可设置 PROBE_URL' \
	  'API 文档' \
	  '  make docs             校验 OpenAPI 后启动 Scalar，可设置 DOCS_PORT（默认 8081）' \
	  '  make openapi          从 Rust 源码更新 docs/api/openapi.json' \
	  '  make openapi-check    核对 API 设计与生成物、源码同步及文档计数' \
	  '  make openapi-target   列出设计差异，并导出可导入的 target/api/api-design.json' \
	  '代码与接口验证' \
	  '  make fmt              格式化 Rust 源码' \
	  '  make check            依次检查格式、Clippy 和 OpenAPI' \
	  '  make test             运行工作区测试；先准备 TEST_DATABASE_URL' \
	  '  make verify           依次执行 check 和 test' \
	  '  make bruno SUITE=candidates  运行指定 Bruno 套件，默认 sessions' \
	  '  make spec-check       严格校验 OpenSpec'

dev:
	./scripts/dev

# `make dev` 只起 HTTP 服务：loco 的 start 不带 flag 时是 StartMode::ServerOnly，
# 调度器压根不启动，run_on_start 和 cron 都不会触发。定时任务必须由独立的
# scheduler 子命令驱动。run_on_start 只决定「进程启动瞬间是否额外跑一次」，
# 关闭它的作业仍按各自 cron 周期运行。
scheduler:
	@set -a; . ./.env; set +a; \
	cargo loco --environment development scheduler --config "$$SCHEDULER_CONFIG"

routes:
	./scripts/dev routes

health:
	curl --noproxy '*' --fail --silent --show-error --max-time 5 "$${PROBE_URL%/}/_health"
	@printf '\n'
	curl --noproxy '*' --fail --silent --show-error --max-time 5 "$${PROBE_URL%/}/_readiness"
	@printf '\n'

openapi:
	cargo api-docs

openapi-check:
	cargo api-docs --check
	python3 -B scripts/check-api-design.py
	python3 -B scripts/check-api-docs-counts.py

openapi-target:
	cargo api-docs --check
	python3 -B scripts/check-api-design.py --allow-drift
	python3 -B scripts/render-api-json.py target/api/api-design.json

docs: openapi-check
	npx --yes @scalar/cli@latest document serve docs/api/openapi.json --watch --port "$$DOCS_PORT" --no-input

fmt:
	cargo fmt --all

fmt-check:
	cargo fmt --all -- --check

lint:
	cargo clippy --workspace --all-targets --locked -- -D warnings

check: fmt-check
	$(MAKE) lint
	$(MAKE) openapi-check

test:
	cargo test --workspace --locked

verify: check
	$(MAKE) test

bruno:
	python3 tests/bruno/run.py "$$SUITE"

spec-check:
	OPENSPEC_TELEMETRY=0 openspec validate --all --strict --no-interactive
