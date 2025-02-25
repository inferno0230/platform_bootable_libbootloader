#!/bin/bash -e
# Copyright (C) 2024 The Android Open Source Project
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

# Use host readlink. b/348003050
MYPATH=$(readlink -f "$0")
MYDIR=${MYPATH%/*}
WORKSPACE_DIR=${MYDIR%bootable/libbootloader/gbl}
WORKSPACE_DIR=${WORKSPACE_DIR%/}

if [ -z "$BUILD_NUMBER" ]; then
  # Changing the commandline causes rebuild. Thus when appending a timestamp,
  # use a very coarse precision so that it won't cause superfluous rebuild.
  BUILD_NUMBER="eng.${USER}.$(date -I)"
fi
set -- "$@" "--action_env" "BUILD_NUMBER=${BUILD_NUMBER}"

exec "$WORKSPACE_DIR"/prebuilts/build-tools/path/linux-x86/python3 "$MYDIR"/bazel.py "$@"
