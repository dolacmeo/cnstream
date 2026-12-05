#!/usr/bin/env python3
"""兼容壳：文档引用 scripts/match.py，实现体在 scripts/_cnmatch.py。"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from _cnmatch import *  # noqa: F401,F403,E402


if __name__ == '__main__':
    print('scripts/match.py 是 _cnmatch.py 的兼容入口；请直接 import _cnmatch。')