#!/usr/bin/env python3
"""核对 API 文档里声明的路径与操作计数是否仍与 OpenAPI 生成物一致。

两册生成物是唯一事实来源：`cargo api-docs --check` 只能证明 JSON 与源码同步，
不会发现 README 或接入报告里写死的旧数字。本脚本解析这些文档中的
「N 条路径、M 个操作」类声明和逐行路径表，与生成物逐项比对。

用法：

    python3 -B scripts/check-api-docs-counts.py [--repo-root DIR]

不一致时以非零状态退出，并打印差异；文档新增无法归类的计数声明也算失败，
避免下次漂移被静默跳过。
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

CLIENT_DOC = Path("docs/api/openapi.json")
SERVICE_DOC = Path("docs/api/openapi-service.json")
DOCUMENTS = [
    Path("docs/api/README.md"),
    Path("docs/miniapps/precision-speed/api-integration-audit.md"),
    # wiki 是操作者照抄命令的地方，计数漂移会直接变成错的排查步骤。
    # 只收现行文档；docs/archive 是冻结快照，docs/miniapps 下其余页多为带基线的验证记录，
    # 它们描述的是当时事实，纳入扫描会逼着把历史改成当前值。
    Path("docs/wiki/applications.md"),
    Path("docs/wiki/configuration.md"),
    Path("docs/wiki/local.md"),
    Path("docs/wiki/miniprogram-demo.md"),
    Path("docs/wiki/precision-speed.md"),
    Path("docs/wiki/status.md"),
]

HTTP_METHODS = ("get", "put", "post", "delete", "options", "head", "patch", "trace")

# 声明形态。前三个同时给出路径数与操作数，后两个只给操作数。
DECLARATIONS = (
    re.compile(r"(\d+)\s*条路径[、,]\s*(\d+)\s*个操作"),
    # wiki 的行文用空格分隔、全程带「条」「个」量词，与上面 README 的顿号写法不同。
    re.compile(r"(\d+)\s*条路径\s*(\d+)\s*个操作"),
    re.compile(r"(\d+)\s*路径\s*/\s*(\d+)\s*操作"),
    re.compile(r"(\d+)\s*路径\s*[、,]\s*(\d+)\s*操作"),
    re.compile(r"(\d+)\s*个社区操作"),
    re.compile(r"client\.len\(\)\s*==\s*(\d+)"),
)

# 声明所在句子的上下文到分组的映射，按顺序取第一个命中项。
# 「合计」放在最前，因为该句常同时提到两册的文件名。
GROUP_KEYWORDS = (
    ("total", ("合计",)),
    ("service", ("服务间", "openapi-service.json")),
    ("community", ("community", "社区")),
    ("precision_speed_results", ("成绩榜单", "precision-speed-results")),
    ("precision_speed", ("精准测速", "precision-speed")),
    ("demo_b", ("miniprogram-demo", "demo-b")),
    ("platform", ("平台能力", "platform")),
    ("client", ("客户端", "openapi.json")),
)

# 分组由展示标签决定。平台能力按域拆成多个标签，计数时合并成一组。
GROUP_TAGS = {
    "platform": (
        "platform-auth",
        "platform-profile",
        "platform-phone",
        "platform-avatar",
        "platform-files",
        "platform-capabilities",
    ),
    "precision_speed": ("precision-speed-candidates",),
    "precision_speed_results": ("precision-speed-results",),
    "community": ("precision-speed-community",),
    "demo_b": ("miniprogram-demo",),
}


class Failure(Exception):
    pass


def as_int(value: str) -> int:
    try:
        return int(value)
    except ValueError as error:
        raise Failure(f"无法解析计数 {value!r}") from error


def load_doc(root: Path, relative: Path) -> dict:
    path = root / relative
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except FileNotFoundError as error:
        raise Failure(f"缺少生成物 {relative}；先运行 cargo api-docs") from error


def doc_paths(doc: dict) -> dict[str, list[str]]:
    paths = {}
    for path, item in doc["paths"].items():
        methods = [method for method in item if method in HTTP_METHODS]
        if not methods:
            raise Failure(f"{path} 没有任何 HTTP 方法")
        paths[path] = sorted(methods)
    return paths


def tag_paths(doc: dict, tag: str) -> dict[str, list[str]]:
    selected = {}
    for path, item in doc["paths"].items():
        methods = [
            method
            for method in item
            if method in HTTP_METHODS and tag in item[method].get("tags", [])
        ]
        if methods:
            selected[path] = sorted(methods)
    return selected


def tag_group_paths(doc: dict, tags: tuple[str, ...]) -> dict[str, list[str]]:
    """一个分组由多个标签组成时合并计数；同一条路径挂多个标签只算一次。"""
    merged: dict[str, set[str]] = {}
    for tag in tags:
        for path, methods in tag_paths(doc, tag).items():
            merged.setdefault(path, set()).update(methods)
    return {path: sorted(methods) for path, methods in merged.items()}


def summarize(paths: dict[str, list[str]]) -> tuple[int, int]:
    return len(paths), sum(len(methods) for methods in paths.values())


def groups(client: dict, service: dict) -> dict[str, tuple[int, int]]:
    client_paths = doc_paths(client)
    service_paths = doc_paths(service)
    shared = set(client_paths) & set(service_paths)
    if shared:
        raise Failure(f"两册路径重复：{sorted(shared)}")
    known_tags = {tag["name"] for tag in client["tags"]}
    untagged = [
        path
        for path, item in client["paths"].items()
        if not any(
            tag in item[method].get("tags", [])
            for method in item
            if method in HTTP_METHODS
            for tag in known_tags
        )
    ]
    if untagged:
        raise Failure(f"客户端册存在未挂声明标签的操作：{untagged}")

    client_total = summarize(client_paths)
    service_total = summarize(service_paths)
    return {
        "client": client_total,
        "service": service_total,
        "total": (
            client_total[0] + service_total[0],
            client_total[1] + service_total[1],
        ),
        "platform": summarize(tag_group_paths(client, GROUP_TAGS["platform"])),
        "precision_speed": summarize(tag_group_paths(client, GROUP_TAGS["precision_speed"])),
        "precision_speed_results": summarize(
            tag_group_paths(client, GROUP_TAGS["precision_speed_results"])
        ),
        "community": summarize(tag_group_paths(client, GROUP_TAGS["community"])),
        "demo_b": summarize(tag_group_paths(client, GROUP_TAGS["demo_b"])),
    }


def classify(context: str, where: str) -> str:
    for group, keywords in GROUP_KEYWORDS:
        if any(keyword in context for keyword in keywords):
            return group
    raise Failure(f"{where}：无法判断这条计数声明属于哪一组，请调整措辞或补充脚本规则")


def check_declarations(root: Path, truth: dict[str, tuple[int, int]]) -> list[str]:
    report = []
    for relative in DOCUMENTS:
        path = root / relative
        try:
            lines = path.read_text(encoding="utf-8").splitlines()
        except FileNotFoundError as error:
            raise Failure(f"缺少文档 {relative}") from error
        for number, line in enumerate(lines, start=1):
            matches = []
            for pattern in DECLARATIONS:
                matches.extend(pattern.finditer(line))
            for match in sorted(matches, key=lambda item: item.start()):
                where = f"{relative}:{number}"
                group = classify(line[: match.start()], where)
                expected_paths, expected_ops = truth[group]
                reported = [as_int(value) for value in match.groups()]
                if len(reported) == 2:
                    declared = (reported[0], reported[1])
                else:
                    declared = (expected_paths, reported[0])
                if declared != (expected_paths, expected_ops):
                    raise Failure(
                        f"{where}：声明 {declared[0]} 条路径、{declared[1]} 个操作，"
                        f"生成物为 {expected_paths} 条路径、{expected_ops} 个操作（分组 {group}）"
                    )
                report.append(
                    f"{where} [{group}] {declared[0]} 路径 / {declared[1]} 操作"
                )
    return report


def iter_tables(lines: list[str]):
    """产出 (起始行号, 表头单元, 数据行列表)。"""
    index = 0
    while index < len(lines):
        if not lines[index].lstrip().startswith("|"):
            index += 1
            continue
        start = index
        block = []
        while index < len(lines) and lines[index].lstrip().startswith("|"):
            block.append(lines[index])
            index += 1
        cells = [cell.strip() for cell in block[0].strip().strip("|").split("|")]
        yield start, cells, block[2:]


def split_row(line: str) -> list[str]:
    return [cell.strip() for cell in line.strip().strip("|").split("|")]


def preceding_declaration(
    lines: list[str], table_start: int, relative: Path
) -> tuple[tuple[int, int], str]:
    for index in range(table_start - 1, -1, -1):
        line = lines[index]
        if line.startswith("#"):
            break
        matches = []
        for pattern in DECLARATIONS:
            matches.extend(pattern.finditer(line))
        two = [m for m in matches if len(m.groups()) == 2]
        if two:
            match = max(two, key=lambda item: item.start())
            return (
                as_int(match.group(1)),
                as_int(match.group(2)),
            ), f"{relative}:{index + 1}"
    raise Failure(f"{relative}:{table_start + 1} 的路径表前面没有路径与操作声明")


PATH_PREFIX = re.compile(r"路径(?:同样)?相对\s*`([^`]+)`")


def table_prefix(lines: list[str], table_start: int) -> str:
    """向上找路径表所属段落的相对前缀（如 `/api/v1/apps/{app}`）。"""
    for index in range(table_start - 1, -1, -1):
        match = PATH_PREFIX.search(lines[index])
        if match:
            return match.group(1).rstrip("/")
    return ""


def absolute_path(where: str, path: str, prefix: str) -> str:
    if path.startswith(("/api/v1/", "/webhooks/")):
        return path
    if not prefix:
        raise Failure(f"{where}：相对路径 {path} 所在段落没有「路径相对 `<前缀>`」声明")
    return f"{prefix}/{path.lstrip('/')}"


def check_tables(
    root: Path, truth: dict[str, tuple[int, int]], client: dict, service: dict
) -> tuple[list[str], set[str]]:
    report = []
    covered: set[str] = set()
    client_paths = doc_paths(client)
    service_paths = doc_paths(service)
    for relative in DOCUMENTS:
        lines = (root / relative).read_text(encoding="utf-8").splitlines()
        for start, header, rows in iter_tables(lines):
            path_index = next(
                (i for i, cell in enumerate(header) if "路径" in cell), None
            )
            method_index = next(
                (i for i, cell in enumerate(header) if "方法" in cell), None
            )
            if path_index is None or method_index is None:
                continue
            if path_index == method_index:
                # 「方法 + 路径」写在同一列的能力表没有逐行清单，由计数声明覆盖。
                continue
            count_index = next(
                (i for i, cell in enumerate(header) if "操作数" in cell), None
            )
            prefix = table_prefix(lines, start)
            declared_rows = 0
            declared_ops = 0
            for offset, row in enumerate(rows):
                where = f"{relative}:{start + 3 + offset}"
                cells = split_row(row)
                if len(cells) <= max(path_index, method_index):
                    raise Failure(f"{where}：表格列数与表头不一致")
                path = absolute_path(
                    where, cells[path_index].strip("`"), prefix
                )
                if path.startswith("/api/v1/"):
                    known = client_paths
                    if relative == DOCUMENTS[0]:
                        covered.add(path)
                elif path.startswith("/webhooks/"):
                    known = service_paths
                else:
                    known = {**client_paths, **service_paths}
                if path not in known:
                    raise Failure(f"{where}：生成物里没有 {path}")
                declared = {
                    method.strip().upper()
                    for method in cells[method_index].split(",")
                    if method.strip()
                }
                actual = {method.upper() for method in known[path]}
                if declared != actual:
                    raise Failure(
                        f"{where}：{path} 声明方法 {sorted(declared)}，"
                        f"生成物为 {sorted(actual)}"
                    )
                declared_rows += 1
                declared_ops += len(actual)
                if count_index is not None:
                    try:
                        counted = int(cells[count_index])
                    except (IndexError, ValueError) as error:
                        raise Failure(f"{where}：操作数单元格不是整数") from error
                    if counted != len(actual):
                        raise Failure(
                            f"{where}：{path} 声明 {counted} 个操作，生成物为 {len(actual)}"
                        )
            if not rows:
                continue
            (expected_paths, expected_ops), origin = preceding_declaration(
                lines, start, relative
            )
            if (declared_rows, declared_ops) != (expected_paths, expected_ops):
                raise Failure(
                    f"{relative}:{start + 1} 的路径表共 {declared_rows} 条路径、"
                    f"{declared_ops} 个操作，{origin} 的声明是 "
                    f"{expected_paths} 条路径、{expected_ops} 个操作"
                )
            report.append(
                f"{relative}:{start + 1} 路径表与 {origin} 一致"
                f"（{declared_rows} 路径 / {declared_ops} 操作）"
            )
    return report, covered


def check_coverage(root: Path, client: dict, covered: set[str]) -> list[str]:
    missing = sorted(set(doc_paths(client)) - covered)
    if missing:
        raise Failure(
            "README 的路径表未覆盖客户端册的以下路径：\n  " + "\n  ".join(missing)
        )
    return [f"README 路径表覆盖客户端册全部 {len(covered)} 条路径"]


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--repo-root",
        type=Path,
        default=Path(__file__).resolve().parent.parent,
        help="仓库根目录，默认取脚本所在目录的上一级",
    )
    arguments = parser.parse_args(argv)
    root = arguments.repo_root

    try:
        client = load_doc(root, CLIENT_DOC)
        service = load_doc(root, SERVICE_DOC)
        truth = groups(client, service)
        lines = [
            "生成物计数（唯一事实来源）：",
            f"  客户端册 {truth['client'][0]} 路径 / {truth['client'][1]} 操作"
            f"（平台能力 {truth['platform'][0]}/{truth['platform'][1]}、"
            f"精准测速 {truth['precision_speed'][0]}/{truth['precision_speed'][1]}、"
            f"成绩榜单 {truth['precision_speed_results'][0]}/{truth['precision_speed_results'][1]}、"
            f"文字社区 {truth['community'][0]}/{truth['community'][1]}）",
            f"  服务间册 {truth['service'][0]} 路径 / {truth['service'][1]} 操作",
            f"  两册合计 {truth['total'][0]} 路径 / {truth['total'][1]} 操作",
            "",
            "文档声明：",
        ]
        lines.extend(f"  {item}" for item in check_declarations(root, truth))
        report, covered = check_tables(root, truth, client, service)
        lines.append("")
        lines.append("路径表：")
        lines.extend(f"  {item}" for item in report)
        lines.extend(f"  {item}" for item in check_coverage(root, client, covered))
    except Failure as failure:
        print(f"API 文档计数不一致：{failure}", file=sys.stderr)
        return 1

    print("\n".join(lines))
    print("\nAPI 文档的路径与操作计数与生成物一致。")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
