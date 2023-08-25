#!/bin/bash -e
# Copyright (C) 2023 The Android Open Source Project
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#       http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.

ROOT_DIR=$(pwd)

BAZEL_BIN="${ROOT_DIR}/prebuilts/bazel/linux-x86_64/bazel"
CLANG_VERSION="r498229"
CLANG_BIN="${ROOT_DIR}/prebuilts/clang/host/linux-x86/clang-${CLANG_VERSION}/bin/clang"

exec "$ROOT_DIR"/prebuilts/build-tools/path/linux-x86/python3 \
    "${ROOT_DIR}"/bootable/libbootloader/gbl/tools/build/integration/build_gbl.py \
    "${CLANG_BIN}" \
    "${BAZEL_BIN}" \
    "${ROOT_DIR}/out/gbl" $@
