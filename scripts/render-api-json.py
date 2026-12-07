#!/usr/bin/env python3
"""把唯一设计文件 `docs/api/api-design.yaml` 转成等价的 OpenAPI JSON。

设计文件本身是标准 OpenAPI 3.1，ApiFox、Scalar 等工具通常直接支持 YAML，
不需要这一步。仅在目标工具只接受 JSON、或需要单文件分发时使用：

    python3 -B scripts/render-api-json.py [输出路径]

默认写到标准输出。这是无状态转换，不产生第二份设计：任何修改都必须回到
`api-design.yaml`，不要改转换结果。
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

import yaml

DESIGN = Path(__file__).resolve().parent.parent / "docs/api/api-design.yaml"


def main(argv: list[str]) -> int:
    if len(argv) > 1:
        print(__doc__, file=sys.stderr)
        return 2
    document = yaml.safe_load(DESIGN.read_text(encoding="utf-8"))
    rendered = json.dumps(document, ensure_ascii=False, indent=2) + "\n"
    if argv:
        destination = Path(argv[0])
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_text(rendered, encoding="utf-8")
        print(f"已生成 {destination}")
    else:
        sys.stdout.write(rendered)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
