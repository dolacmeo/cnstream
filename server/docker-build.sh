#!/usr/bin/env bash
# 用临时 BuildKit builder 构建服务端镜像（本机 BuildKit 解析不到 docker.io 元数据时的做法，与 cnepg 一致）。
# 用法：bash server/docker-build.sh [镜像标签]    默认 cnstream/server:dev
# apt / crates.io / 基础镜像都走国内镜像站，默认不需要代理；如仍需代理，设 CNSTREAM_BUILD_PROXY。
# 加 --cleanup 可在构建后删除临时 builder（保留它可复用层缓存，重复构建更快）。
set -euo pipefail
cd "$(dirname "$0")/.."
TAG="${1:-cnstream/server:dev}"
if [ "$TAG" = "--cleanup" ]; then TAG="cnstream/server:dev"; fi
PROXY="${CNSTREAM_BUILD_PROXY:-}"
BUILDER="cnstream-build"
docker buildx create --name "$BUILDER" --driver docker-container --driver-opt network=host --config server/buildkitd.toml >/dev/null 2>&1 || true
ARGS=()
if [ -n "$PROXY" ]; then ARGS+=(--build-arg "HTTPS_PROXY=$PROXY" --build-arg "HTTP_PROXY=$PROXY"); fi
docker buildx build --builder "$BUILDER" --load "${ARGS[@]}" -f server/Dockerfile -t "$TAG" .
if [ "${1:-}" = "--cleanup" ]; then docker buildx rm "$BUILDER" >/dev/null 2>&1 || true; fi
echo "built $TAG"
