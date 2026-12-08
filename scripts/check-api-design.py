#!/usr/bin/env python3
"""按 `docs/api/api-design.yaml` 核对导出的 OpenAPI 是否仍符合设计。

`docs/api/api-design.yaml` 是 API 设计的唯一真相源，本身是标准 OpenAPI 3.1 文档，
可直接导入 ApiFox 或 Scalar。它记录每条操作的方法、路径、归属分组、认证、查询参数、
请求头，以及全局错误信封、状态码映射和启停门（分组用 x-gate 标注）。
`cargo api-docs` 只证明 JSON 与 Rust 源码同步，不能证明实现没有偏离设计。

用法：

    python3 -B scripts/check-api-design.py [--repo-root DIR] [--allow-drift]

默认在存在差异时以非零状态退出。`--allow-drift` 只列出差异、返回 0，用于
设计目标态已写定、实现尚未跟进时查看待办；`make openapi-check` 不带该参数。

设计变更时先改 `api-design.yaml`，再改实现与 `docs/api/README.md`，最后运行
`cargo api-docs`。
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

DESIGN_DOC = Path("docs/api/api-design.yaml")
CLIENT_DOC = Path("docs/api/openapi.json")
SERVICE_DOC = Path("docs/api/openapi-service.json")
HTTP_METHODS = ("get", "put", "post", "delete", "options", "head", "patch", "trace")
PATH_PATTERN = re.compile(r"^/api/v1/apps/\{app\}/([a-z0-9-]+)(?:/|$)")


class Failure(Exception):
    pass


def load_yaml(path: Path) -> dict:
    try:
        import yaml
    except ImportError as error:
        raise Failure(
            "缺少 PyYAML；CI 与本地验证需要它来读取 api-design.yaml"
        ) from error
    try:
        return yaml.safe_load(path.read_text(encoding="utf-8"))
    except FileNotFoundError as error:
        raise Failure(f"缺少设计文件 {path.name}；API 设计是唯一真相源，不能省略") from error


def load_json(path: Path) -> dict:
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except FileNotFoundError as error:
        raise Failure(f"缺少生成物 {path.name}；先运行 cargo api-docs") from error


def doc_operations(doc: dict) -> dict[str, dict]:
    """operationId → {method, path, operation}。"""
    operations = {}
    for path, item in doc["paths"].items():
        for method in item:
            if method not in HTTP_METHODS:
                continue
            operation = item[method]
            operation_id = operation.get("operationId")
            if not operation_id:
                raise Failure(f"{method.upper()} {path} 没有 operationId")
            if operation_id in operations:
                raise Failure(f"重复 operationId：{operation_id}")
            operations[operation_id] = {
                "method": method.upper(),
                "path": path,
                "operation": operation,
            }
    return operations


def normalize_security(security) -> tuple:
    """把 security 规约为可比较的形状。

    设计文件用 `[[sessionBearer]]` 表示「满足其一」，`[[a, b]]` 表示「同时满足」，
    `[]` 表示匿名。生成物里 `security: [{}]` 与 `security: []` 都表示匿名，
    按同一值处理；`[{}, {sessionBearer}]` 表示匿名或会话，保留这个区分。
    """
    if not security:
        return ()
    if isinstance(security[0], dict):
        requirements = tuple(tuple(sorted(requirement)) for requirement in security)
    else:
        requirements = tuple(tuple(sorted(requirement)) for requirement in security)
    return () if requirements == ((),) else requirements


def query_params(operation: dict) -> list[str]:
    return [
        parameter["name"]
        for parameter in operation.get("parameters", [])
        if parameter.get("in") == "query"
    ]


def header_params(operation: dict) -> list[str]:
    return [
        parameter["name"]
        for parameter in operation.get("parameters", [])
        if parameter.get("in") == "header"
    ]


def design_tags(design: dict) -> dict[str, dict]:
    """设计文档的 tag 数组 → {name: spec}。"""
    return {tag["name"]: tag for tag in design.get("tags", [])}


def design_operations(design: dict) -> dict[str, dict]:
    """设计文档的操作：operationId → {tag, method, path, operation}。"""
    operations = {}
    for path, item in design["paths"].items():
        for method, operation in item.items():
            if method not in HTTP_METHODS:
                continue
            operation_id = operation.get("operationId")
            if not operation_id:
                raise Failure(f"设计文件 {method.upper()} {path} 没有 operationId")
            tags = operation.get("tags") or []
            if len(tags) != 1:
                raise Failure(
                    f"设计文件 {operation_id} 必须恰好属于一个分组，实际 {tags}"
                )
            operations[operation_id] = {
                "tag": tags[0],
                "method": method.upper(),
                "path": path,
                "operation": operation,
            }
    return operations


def scope_invariants(design: dict, operations: dict[str, dict]) -> list[str]:
    """作用域不变量：模块名规则、分组门、/me 不在应用根。"""
    problems = []
    tags = design_tags(design)
    modules = {"platform"} | {
        tag["name"]
        for tag in design["tags"]
        if tag.get("x-module")
    }
    modules |= set(design.get("x-modules", []))
    for operation_id, found in operations.items():
        match = PATH_PATTERN.match(found["path"])
        if not match:
            problems.append(
                f"{operation_id}（{found['path']}）不在 /api/v1/apps/{{app}}/<module> 之下"
            )
            continue
        module = match.group(1)
        if module not in modules:
            problems.append(
                f"{operation_id}（{found['path']}）的第一段 {module!r} 不是已登记模块"
            )
        if module == "platform" and found["path"].startswith(
            "/api/v1/apps/{app}/platform/me"
        ):
            problems.append(f"{operation_id}：/me 不得直接出现在平台根")
    for name, spec in tags.items():
        if "x-gate" not in spec:
            problems.append(f"分组 {name} 缺少 x-gate 启停门标注")
    return problems


def gate_problems(design: dict, client: dict) -> list[str]:
    """分组门必须在生成物里逐项落实。

    设计文件只证明「设计里有门」，`cargo api-docs` 只证明「JSON 与源码同步」；两者都
    可以各自成立而生成物缺门（例如注入表漏了一个分组）。所以这里以设计文件的
    {分组: x-gate} 为期望值，逐项比对生成物的同名分组：缺分组、缺门、值不同都失败。
    不做「至少一个分组带门」这类宽松断言——那样漏一个也看不出来。
    """
    problems = []
    generated = {tag["name"]: tag.get("x-gate") for tag in client["tags"]}
    for spec in design["tags"]:
        name = spec["name"]
        if name not in generated:
            problems.append(f"生成物缺少设计登记的分组 {name}（连带其 x-gate）")
            continue
        if generated[name] != spec["x-gate"]:
            problems.append(
                f"分组 {name} 的 x-gate 与设计不一致："
                f"设计 {spec['x-gate']}，生成物 {generated[name]}"
            )
    return problems


def service_snapshot(service: dict) -> dict[str, list[str]]:
    """服务间册的路径 → 方法集合。

    设计文件只覆盖客户端册，服务间回调不进设计。这里留一份基线快照，
    保证服务间册不会被悄悄改动：路径或方法集合一变就失败，要求显式更新
    本函数的期望值。
    """
    return {
        path: sorted(
            method
            for method in item
            if method in HTTP_METHODS
        )
        for path, item in service["paths"].items()
    }


SERVICE_BASELINE = {
    "/webhooks/wechat/apps/{app}": ["get", "post"],
}


def compare(design: dict, client: dict, service: dict) -> list[str]:
    designed = design_operations(design)
    client_ops = doc_operations(client)
    problems = scope_invariants(design, designed)

    design_tag_names = set(design_tags(design))
    client_tags = {tag["name"]: tag.get("description", "") for tag in client["tags"]}
    for tag in client["tags"]:
        if tag["name"] not in design_tag_names:
            problems.append(f"生成物有设计未登记的分组 {tag['name']}")
    problems.extend(gate_problems(design, client))

    snapshot = service_snapshot(service)
    if snapshot != SERVICE_BASELINE:
        problems.append(
            "服务间册与基线不一致：\n"
            f"  基线：{SERVICE_BASELINE}\n"
            f"  实际：{snapshot}"
        )

    # 只与客户端册比对：设计文件明确不含服务间回调操作。
    actual = dict(client_ops)
    missing = sorted(set(designed) - set(actual))
    extra = sorted(set(actual) - set(designed))
    if missing:
        problems.append("设计声明但未导出：\n  " + "\n  ".join(missing))
    if extra:
        problems.append("已导出但设计未声明：\n  " + "\n  ".join(extra))

    report = []
    for operation_id, expected in sorted(designed.items()):
        found = actual.get(operation_id)
        if found is None:
            continue
        where = f"{operation_id}（{found['method']} {found['path']}）"
        if found["method"] != expected["method"]:
            problems.append(
                f"{where}：设计方法 {expected['method']}，实际 {found['method']}"
            )
            continue
        if found["path"] != expected["path"]:
            problems.append(
                f"{where}：设计路径 {expected['path']}，实际 {found['path']}"
            )
        tags = found["operation"].get("tags") or []
        if tags != [expected["tag"]]:
            problems.append(f"{where}：设计分组 [{expected['tag']}]，实际 {tags}")
        security = normalize_security(found["operation"].get("security"))
        wanted = normalize_security(expected["operation"].get("security"))
        if sorted(security) != sorted(wanted):
            problems.append(
                f"{where}：设计认证 {wanted or '匿名'}，实际 {security or '匿名'}"
            )
        expected_query = sorted(query_params(expected["operation"]))
        actual_query = sorted(query_params(found["operation"]))
        if expected_query != actual_query:
            problems.append(
                f"{where}：设计查询参数 {expected_query}，实际 {actual_query}"
            )
        expected_headers = sorted(header_params(expected["operation"]))
        actual_headers = sorted(header_params(found["operation"]))
        if expected_headers != actual_headers:
            problems.append(
                f"{where}：设计请求头 {expected_headers}，实际 {actual_headers}"
            )
        report.append(f"{where} [{expected['tag']}]")

    for tag in design["tags"]:
        if tag["name"] in client_tags and client_tags[tag["name"]] != tag.get(
            "description", ""
        ):
            problems.append(
                f"分组 {tag['name']} 的描述与设计不一致：\n"
                f"  设计：{tag.get('description', '')}\n"
                f"  生成物：{client_tags[tag['name']]}"
            )

    if problems:
        message = "\n".join(
            "\n".join(f"- {line}" for line in item.splitlines())
            for item in problems
        )
        raise Failure(message)
    return report


def check(repo_root: Path) -> list[str]:
    design = load_yaml(repo_root / DESIGN_DOC)
    client = load_json(repo_root / CLIENT_DOC)
    service = load_json(repo_root / SERVICE_DOC)
    return compare(design, client, service)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--repo-root",
        type=Path,
        default=Path(__file__).resolve().parent.parent,
        help="仓库根目录，默认取脚本所在目录的上一级",
    )
    parser.add_argument(
        "--allow-drift",
        action="store_true",
        help="设计目标态与实现不一致时只列差异、返回 0",
    )
    arguments = parser.parse_args(argv)
    try:
        report = check(arguments.repo_root)
    except Failure as failure:
        print(f"API 设计核对失败：{failure}", file=sys.stderr)
        return 0 if arguments.allow_drift else 1
    print("\n".join(f"  {item}" for item in report))
    print(f"\nAPI 设计与生成物一致（{len(report)} 个操作）。")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
