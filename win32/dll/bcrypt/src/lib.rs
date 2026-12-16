#![allow(non_snake_case)]

mod builtin;

pub use builtin::DLL;

use std::collections::HashMap;

use memory::{Extensions, ExtensionsMut};
use sha2::Digest;
use win32_system::{System, generic_get_state};
use win32_winapi::Str16;

const STATUS_SUCCESS: u32 = 0;
const STATUS_INVALID_HANDLE: u32 = 0xc000_0008;
const STATUS_INVALID_PARAMETER: u32 = 0xc000_000d;
const STATUS_NO_MEMORY: u32 = 0xc000_0017;
const STATUS_NOT_SUPPORTED: u32 = 0xc000_00bb;

#[derive(Clone, Copy)]
enum Algorithm {
    Md5,
    Sha1,
    Sha256,
}

impl Algorithm {
    fn from_id(id: &Str16) -> Option<Self> {
        let matches = |name: &str| {
            id.as_bytes().len() == name.len() * 2
                && id
                    .as_bytes()
                    .chunks_exact(2)
                    .zip(name.bytes())
                    .all(|(unit, byte)| unit == [byte, 0])
        };
        if matches("MD5") {
            Some(Self::Md5)
        } else if matches("SHA1") {
            Some(Self::Sha1)
        } else if matches("SHA256") {
            Some(Self::Sha256)
        } else {
            None
        }
    }

    fn hash(self) -> Hash {
        match self {
            Self::Md5 => Hash::Md5(md5::Md5::new()),
            Self::Sha1 => Hash::Sha1(sha1::Sha1::new()),
            Self::Sha256 => Hash::Sha256(sha2::Sha256::new()),
        }
    }
}

enum Hash {
    Md5(md5::Md5),
    Sha1(sha1::Sha1),
    Sha256(sha2::Sha256),
}

impl Hash {
    fn len(&self) -> u32 {
        match self {
            Self::Md5(_) => 16,
            Self::Sha1(_) => 20,
            Self::Sha256(_) => 32,
        }
    }

    fn update(&mut self, data: &[u8]) {
        match self {
            Self::Md5(hash) => hash.update(data),
            Self::Sha1(hash) => hash.update(data),
            Self::Sha256(hash) => hash.update(data),
        }
    }

    fn finish(self) -> Vec<u8> {
        match self {
            Self::Md5(hash) => hash.finalize().to_vec(),
            Self::Sha1(hash) => hash.finalize().to_vec(),
            Self::Sha256(hash) => hash.finalize().to_vec(),
        }
    }
}

enum Object {
    Algorithm(Algorithm),
    Hash(Option<Hash>),
}

#[derive(Default)]
struct State {
    next: u32,
    objects: HashMap<u32, Object>,
}

impl State {
    fn add(&mut self, object: Object) -> Option<u32> {
        // Guest process handles are never reused, so a stale handle cannot refer to a new object.
        self.next = self.next.checked_add(1)?;
        self.objects.insert(self.next, object);
        Some(self.next)
    }
}

fn checked_range(sys: &dyn System, address: u32, length: u32) -> bool {
    address != 0
        && address
            .checked_add(length)
            .is_some_and(|end| end <= sys.mem().len())
}

#[win32_derive::dllexport]
pub fn BCryptOpenAlgorithmProvider(
    sys: &dyn System,
    phAlgorithm: Option<&mut u32>,
    pszAlgId: Option<&Str16>,
    pszImplementation: Option<&Str16>,
    dwFlags: u32,
) -> u32 {
    let (Some(out), Some(id)) = (phAlgorithm, pszAlgId) else {
        return STATUS_INVALID_PARAMETER;
    };
    if dwFlags != 0 || pszImplementation.is_some() {
        return STATUS_NOT_SUPPORTED;
    }
    let Some(algorithm) = Algorithm::from_id(id) else {
        return STATUS_NOT_SUPPORTED;
    };
    let Some(handle) = generic_get_state::<State>(sys).add(Object::Algorithm(algorithm)) else {
        return STATUS_NO_MEMORY;
    };
    *out = handle;
    STATUS_SUCCESS
}

#[win32_derive::dllexport]
pub fn BCryptCloseAlgorithmProvider(sys: &dyn System, hAlgorithm: u32, dwFlags: u32) -> u32 {
    if dwFlags != 0 {
        return STATUS_INVALID_PARAMETER;
    }
    let mut state = generic_get_state::<State>(sys);
    if !matches!(state.objects.get(&hAlgorithm), Some(Object::Algorithm(_))) {
        return STATUS_INVALID_HANDLE;
    }
    state.objects.remove(&hAlgorithm);
    STATUS_SUCCESS
}

#[win32_derive::dllexport]
pub fn BCryptCreateHash(
    sys: &dyn System,
    hAlgorithm: u32,
    phHash: Option<&mut u32>,
    pbHashObject: u32,
    cbHashObject: u32,
    pbSecret: u32,
    cbSecret: u32,
    dwFlags: u32,
) -> u32 {
    let Some(out) = phHash else {
        return STATUS_INVALID_PARAMETER;
    };
    let mut state = generic_get_state::<State>(sys);
    let Some(Object::Algorithm(algorithm)) = state.objects.get(&hAlgorithm) else {
        return STATUS_INVALID_HANDLE;
    };
    let algorithm = *algorithm;
    // Hash object allocation by CNG is supported. Caller-owned buffers, HMAC, and reusable
    // hashes are deliberately reported as unsupported until they have independent coverage.
    if pbHashObject != 0 || cbHashObject != 0 || pbSecret != 0 || cbSecret != 0 || dwFlags != 0 {
        return STATUS_NOT_SUPPORTED;
    }
    let Some(handle) = state.add(Object::Hash(Some(algorithm.hash()))) else {
        return STATUS_NO_MEMORY;
    };
    *out = handle;
    STATUS_SUCCESS
}

#[win32_derive::dllexport]
pub fn BCryptHashData(
    sys: &dyn System,
    hHash: u32,
    pbInput: u32,
    cbInput: u32,
    dwFlags: u32,
) -> u32 {
    if dwFlags != 0 || (cbInput != 0 && !checked_range(sys, pbInput, cbInput)) {
        return STATUS_INVALID_PARAMETER;
    }
    let mut state = generic_get_state::<State>(sys);
    let Some(Object::Hash(Some(hash))) = state.objects.get_mut(&hHash) else {
        return STATUS_INVALID_HANDLE;
    };
    if cbInput != 0 {
        hash.update(sys.mem().sub32(pbInput, cbInput));
    }
    STATUS_SUCCESS
}

#[win32_derive::dllexport]
pub fn BCryptFinishHash(
    sys: &dyn System,
    hHash: u32,
    pbOutput: u32,
    cbOutput: u32,
    dwFlags: u32,
) -> u32 {
    if dwFlags != 0 || !checked_range(sys, pbOutput, cbOutput) {
        return STATUS_INVALID_PARAMETER;
    }
    let mut state = generic_get_state::<State>(sys);
    let Some(Object::Hash(Some(hash))) = state.objects.get(&hHash) else {
        return STATUS_INVALID_HANDLE;
    };
    if cbOutput != hash.len() {
        return STATUS_INVALID_PARAMETER;
    }
    let Some(Object::Hash(hash)) = state.objects.get_mut(&hHash) else {
        return STATUS_INVALID_HANDLE;
    };
    let Some(hash) = hash.take() else {
        return STATUS_INVALID_HANDLE;
    };
    sys.mem()
        .sub32_mut(pbOutput, cbOutput)
        .copy_from_slice(&hash.finish());
    STATUS_SUCCESS
}

#[win32_derive::dllexport]
pub fn BCryptDestroyHash(sys: &dyn System, hHash: u32) -> u32 {
    let mut state = generic_get_state::<State>(sys);
    if !matches!(state.objects.get(&hHash), Some(Object::Hash(_))) {
        return STATUS_INVALID_HANDLE;
    }
    state.objects.remove(&hHash);
    STATUS_SUCCESS
}
