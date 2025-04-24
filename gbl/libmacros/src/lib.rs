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

//! GBL procedural macros.

use proc_macro::TokenStream;
use quote::{format_ident, quote_spanned};
use syn::{parse_macro_input, ItemFn};

/// Creates both prod and dev variants of the given test.
///
/// This is a replacement for `#[test]`, which automatically splits the given
/// test into two, one for a dev build and one for prod.
///
/// The test name will be used as a module namespace to more closely match the
/// source code, for example a test with the full name `foo::bar::my_test` will
/// be split into `foo::bar::my_test::dev` and `foo::bar::my_test::prod`.
#[proc_macro_attribute]
pub fn gbl_test(_attr: TokenStream, input: TokenStream) -> TokenStream {
    let item = parse_macro_input!(input as ItemFn);
    let test_name = item.sig.ident.clone();
    let span = item.sig.ident.span();

    let mut dev_test = item.clone();
    dev_test.sig.ident = format_ident!("dev");
    let mut prod_test = item.clone();
    prod_test.sig.ident = format_ident!("prod");

    // TODO: do some parsing to extract the dev-only and prod-only pieces and
    // only include them in the corresponding test variant.

    quote_spanned! {span=>
        // Use the exact provided test name as a namespace to make it easier
        // to locate the source code based on the error message.
        mod #test_name {
            use super::*;

            #[cfg(feature = "gbl_dev")]
            #[test]
            #dev_test

            #[cfg(not(feature = "gbl_dev"))]
            #[test]
            #prod_test
        }
    }
    .into()
}
