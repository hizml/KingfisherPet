#!/usr/bin/env bash
# 使用已签名的应用包和独立偏好域，避免写入日常存档或关闭正在运行的翠鸟。
set -eu
cd "$(dirname "$0")/.."
if [[ -x .venv/bin/python3 ]]; then PY=.venv/bin/python3; else PY=python3; fi
exec "$PY" tools/check_v2.py "$@"
