/**
 * Copyright (C) 2025 The Android Open Source Project
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *      http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

#include "gtest/gtest.h"
#include <android-base/file.h>
#include <android-base/properties.h>

class VtsGblTest : public testing::Test {};

TEST_F(VtsGblTest, TestRunningProp) {
  // TODO: Check assumptions. feature flag or version level?
  ASSERT_TRUE(android::base::GetBoolProperty("ro.boot.test_using_gbl", false));
}
