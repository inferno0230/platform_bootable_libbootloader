// Copyright 2025, The Android Open Source Project
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

// Subset of boringssl crypto/fipsmodule/bcm.cc to allow compiling the required
// fips modules only.

#include "crypto/fipsmodule/bn/add.cc.inc"
#include "crypto/fipsmodule/bn/bn.cc.inc"
#include "crypto/fipsmodule/bn/bytes.cc.inc"
#include "crypto/fipsmodule/bn/cmp.cc.inc"
#include "crypto/fipsmodule/bn/ctx.cc.inc"
#include "crypto/fipsmodule/bn/div.cc.inc"
#include "crypto/fipsmodule/bn/exponentiation.cc.inc"
#include "crypto/fipsmodule/bn/generic.cc.inc"
#include "crypto/fipsmodule/bn/jacobi.cc.inc"
#include "crypto/fipsmodule/bn/montgomery.cc.inc"
#include "crypto/fipsmodule/bn/montgomery_inv.cc.inc"
#include "crypto/fipsmodule/bn/mul.cc.inc"
#include "crypto/fipsmodule/bn/random.cc.inc"
#include "crypto/fipsmodule/bn/shift.cc.inc"
#include "crypto/fipsmodule/bn/sqrt.cc.inc"
#include "crypto/fipsmodule/digest/digest.cc.inc"
#include "crypto/fipsmodule/digest/digests.cc.inc"
#include "crypto/fipsmodule/ec/ec.cc.inc"
#include "crypto/fipsmodule/ec/ec_key.cc.inc"
#include "crypto/fipsmodule/ec/ec_montgomery.cc.inc"
#include "crypto/fipsmodule/ec/felem.cc.inc"
#include "crypto/fipsmodule/ec/oct.cc.inc"
#include "crypto/fipsmodule/ec/p256.cc.inc"
#include "crypto/fipsmodule/ec/scalar.cc.inc"
#include "crypto/fipsmodule/ec/simple.cc.inc"
#include "crypto/fipsmodule/ec/simple_mul.cc.inc"
#include "crypto/fipsmodule/ec/util.cc.inc"
#include "crypto/fipsmodule/ec/wnaf.cc.inc"
#include "crypto/fipsmodule/ecdsa/ecdsa.cc.inc"
#include "crypto/fipsmodule/hkdf/hkdf.cc.inc"
#include "crypto/fipsmodule/hmac/hmac.cc.inc"
#include "crypto/fipsmodule/sha/sha1.cc.inc"
#include "crypto/fipsmodule/sha/sha256.cc.inc"
#include "crypto/fipsmodule/sha/sha512.cc.inc"