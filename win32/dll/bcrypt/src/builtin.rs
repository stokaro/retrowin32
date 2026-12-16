#![doc = r" Generated code, do not edit.  See winapi/builtin.rs for an overview."]
#![allow(unused_imports)]
#![allow(unused_variables)]
use win32_system::dll::*;
mod wrappers {
    use crate as bcrypt;
    use crate::*;
    use ::memory::Extensions;
    use win32_system::{System, trace};
    use win32_winapi::{calling_convention::*, *};
    pub unsafe fn BCryptCloseAlgorithmProvider(sys: &mut dyn System, stack_args: u32) -> ABIReturn {
        use bcrypt::*;
        unsafe {
            let mem = sys.mem().detach();
            let hAlgorithm = <u32>::from_stack(mem, stack_args + 0u32);
            let dwFlags = <u32>::from_stack(mem, stack_args + 4u32);
            let __trace_record = if trace::enabled("bcrypt") {
                trace::Record::new(
                    bcrypt::BCryptCloseAlgorithmProvider_pos,
                    "bcrypt",
                    "BCryptCloseAlgorithmProvider",
                    &[("hAlgorithm", &hAlgorithm), ("dwFlags", &dwFlags)],
                )
                .enter()
            } else {
                None
            };
            let result = bcrypt::BCryptCloseAlgorithmProvider(sys, hAlgorithm, dwFlags);
            if let Some(mut __trace_record) = __trace_record {
                __trace_record.exit(&result);
            }
            result.into()
        }
    }
    pub unsafe fn BCryptCreateHash(sys: &mut dyn System, stack_args: u32) -> ABIReturn {
        use bcrypt::*;
        unsafe {
            let mem = sys.mem().detach();
            let hAlgorithm = <u32>::from_stack(mem, stack_args + 0u32);
            let phHash = <Option<&mut u32>>::from_stack(mem, stack_args + 4u32);
            let pbHashObject = <u32>::from_stack(mem, stack_args + 8u32);
            let cbHashObject = <u32>::from_stack(mem, stack_args + 12u32);
            let pbSecret = <u32>::from_stack(mem, stack_args + 16u32);
            let cbSecret = <u32>::from_stack(mem, stack_args + 20u32);
            let dwFlags = <u32>::from_stack(mem, stack_args + 24u32);
            let __trace_record = if trace::enabled("bcrypt") {
                trace::Record::new(
                    bcrypt::BCryptCreateHash_pos,
                    "bcrypt",
                    "BCryptCreateHash",
                    &[
                        ("hAlgorithm", &hAlgorithm),
                        ("phHash", &phHash),
                        ("pbHashObject", &pbHashObject),
                        ("cbHashObject", &cbHashObject),
                        ("pbSecret", &pbSecret),
                        ("cbSecret", &cbSecret),
                        ("dwFlags", &dwFlags),
                    ],
                )
                .enter()
            } else {
                None
            };
            let result = bcrypt::BCryptCreateHash(
                sys,
                hAlgorithm,
                phHash,
                pbHashObject,
                cbHashObject,
                pbSecret,
                cbSecret,
                dwFlags,
            );
            if let Some(mut __trace_record) = __trace_record {
                __trace_record.exit(&result);
            }
            result.into()
        }
    }
    pub unsafe fn BCryptDestroyHash(sys: &mut dyn System, stack_args: u32) -> ABIReturn {
        use bcrypt::*;
        unsafe {
            let mem = sys.mem().detach();
            let hHash = <u32>::from_stack(mem, stack_args + 0u32);
            let __trace_record = if trace::enabled("bcrypt") {
                trace::Record::new(
                    bcrypt::BCryptDestroyHash_pos,
                    "bcrypt",
                    "BCryptDestroyHash",
                    &[("hHash", &hHash)],
                )
                .enter()
            } else {
                None
            };
            let result = bcrypt::BCryptDestroyHash(sys, hHash);
            if let Some(mut __trace_record) = __trace_record {
                __trace_record.exit(&result);
            }
            result.into()
        }
    }
    pub unsafe fn BCryptFinishHash(sys: &mut dyn System, stack_args: u32) -> ABIReturn {
        use bcrypt::*;
        unsafe {
            let mem = sys.mem().detach();
            let hHash = <u32>::from_stack(mem, stack_args + 0u32);
            let pbOutput = <u32>::from_stack(mem, stack_args + 4u32);
            let cbOutput = <u32>::from_stack(mem, stack_args + 8u32);
            let dwFlags = <u32>::from_stack(mem, stack_args + 12u32);
            let __trace_record = if trace::enabled("bcrypt") {
                trace::Record::new(
                    bcrypt::BCryptFinishHash_pos,
                    "bcrypt",
                    "BCryptFinishHash",
                    &[
                        ("hHash", &hHash),
                        ("pbOutput", &pbOutput),
                        ("cbOutput", &cbOutput),
                        ("dwFlags", &dwFlags),
                    ],
                )
                .enter()
            } else {
                None
            };
            let result = bcrypt::BCryptFinishHash(sys, hHash, pbOutput, cbOutput, dwFlags);
            if let Some(mut __trace_record) = __trace_record {
                __trace_record.exit(&result);
            }
            result.into()
        }
    }
    pub unsafe fn BCryptHashData(sys: &mut dyn System, stack_args: u32) -> ABIReturn {
        use bcrypt::*;
        unsafe {
            let mem = sys.mem().detach();
            let hHash = <u32>::from_stack(mem, stack_args + 0u32);
            let pbInput = <u32>::from_stack(mem, stack_args + 4u32);
            let cbInput = <u32>::from_stack(mem, stack_args + 8u32);
            let dwFlags = <u32>::from_stack(mem, stack_args + 12u32);
            let __trace_record = if trace::enabled("bcrypt") {
                trace::Record::new(
                    bcrypt::BCryptHashData_pos,
                    "bcrypt",
                    "BCryptHashData",
                    &[
                        ("hHash", &hHash),
                        ("pbInput", &pbInput),
                        ("cbInput", &cbInput),
                        ("dwFlags", &dwFlags),
                    ],
                )
                .enter()
            } else {
                None
            };
            let result = bcrypt::BCryptHashData(sys, hHash, pbInput, cbInput, dwFlags);
            if let Some(mut __trace_record) = __trace_record {
                __trace_record.exit(&result);
            }
            result.into()
        }
    }
    pub unsafe fn BCryptOpenAlgorithmProvider(sys: &mut dyn System, stack_args: u32) -> ABIReturn {
        use bcrypt::*;
        unsafe {
            let mem = sys.mem().detach();
            let phAlgorithm = <Option<&mut u32>>::from_stack(mem, stack_args + 0u32);
            let pszAlgId = <Option<&Str16>>::from_stack(mem, stack_args + 4u32);
            let pszImplementation = <Option<&Str16>>::from_stack(mem, stack_args + 8u32);
            let dwFlags = <u32>::from_stack(mem, stack_args + 12u32);
            let __trace_record = if trace::enabled("bcrypt") {
                trace::Record::new(
                    bcrypt::BCryptOpenAlgorithmProvider_pos,
                    "bcrypt",
                    "BCryptOpenAlgorithmProvider",
                    &[
                        ("phAlgorithm", &phAlgorithm),
                        ("pszAlgId", &pszAlgId),
                        ("pszImplementation", &pszImplementation),
                        ("dwFlags", &dwFlags),
                    ],
                )
                .enter()
            } else {
                None
            };
            let result = bcrypt::BCryptOpenAlgorithmProvider(
                sys,
                phAlgorithm,
                pszAlgId,
                pszImplementation,
                dwFlags,
            );
            if let Some(mut __trace_record) = __trace_record {
                __trace_record.exit(&result);
            }
            result.into()
        }
    }
}
const SHIMS: [Shim; 6usize] = [
    Shim {
        name: "BCryptCloseAlgorithmProvider",
        func: Handler::Sync(wrappers::BCryptCloseAlgorithmProvider),
    },
    Shim {
        name: "BCryptCreateHash",
        func: Handler::Sync(wrappers::BCryptCreateHash),
    },
    Shim {
        name: "BCryptDestroyHash",
        func: Handler::Sync(wrappers::BCryptDestroyHash),
    },
    Shim {
        name: "BCryptFinishHash",
        func: Handler::Sync(wrappers::BCryptFinishHash),
    },
    Shim {
        name: "BCryptHashData",
        func: Handler::Sync(wrappers::BCryptHashData),
    },
    Shim {
        name: "BCryptOpenAlgorithmProvider",
        func: Handler::Sync(wrappers::BCryptOpenAlgorithmProvider),
    },
];
pub const DLL: BuiltinDLL = BuiltinDLL {
    file_name: "bcrypt.dll",
    shims: &SHIMS,
    raw: std::include_bytes!("../bcrypt.dll"),
};
