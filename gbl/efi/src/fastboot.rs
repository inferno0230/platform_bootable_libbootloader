// Copyright 2024, The Android Open Source Project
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

use fastboot::{CommandError, FastbootImplementation};

pub struct GblEfiFastboot {}

impl GblEfiFastboot {
    fn get_var<'a>(
        &mut self,
        var: &str,
        _: &[&str],
        out: &'a mut [u8],
    ) -> Result<&'a str, CommandError> {
        let test_vars: &[(&str, &str)] =
            &[("test-var1", "test-var1-value"), ("test-var2", "test-var2-value")];

        let (_, val) = test_vars.iter().find(|(v, _)| *v == var).ok_or("Not Found")?;
        let to_copy = core::cmp::min(val.len(), out.len());
        out[..to_copy].clone_from_slice(&val.as_bytes()[..to_copy]);
        Ok(core::str::from_utf8(&out[..to_copy]).map_err(|_| "Variable not string")?)
    }
}

impl FastbootImplementation for GblEfiFastboot {
    fn get_var(&mut self, var: &str, args: &[&str], out: &mut [u8]) -> Result<usize, CommandError> {
        Ok(GblEfiFastboot::get_var(self, var, args, out)?.len())
    }

    fn get_var_all<F>(&mut self, mut f: F) -> Result<(), CommandError>
    where
        F: FnMut(&str, &[&str], &str),
    {
        let mut val_out = [0u8; 64];
        for val in ["test-var1", "test-var2"] {
            f(val, &[], self.get_var(val, &[], &mut val_out[..])?);
        }
        Ok(())
    }
}
