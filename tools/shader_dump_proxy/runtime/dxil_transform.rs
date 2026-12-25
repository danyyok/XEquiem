use core::ffi::c_void;
use core::{mem, ptr, slice};
use core::sync::atomic::{AtomicUsize, Ordering};
use core::hint::spin_loop;

use super::{FreeLibrary, GetProcAddress, load_dxc_runtime, VirtualAlloc, VirtualFree};

type HResult = i32;
type Handle = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

const CLSID_DXC_UTILS: Guid = Guid {
    data1: 0x6245d6af,
    data2: 0x66e0,
    data3: 0x48fd,
    data4: [0x80, 0xb4, 0x4d, 0x27, 0x17, 0x96, 0x74, 0x8c],
};
const IID_IDXC_UTILS: Guid = Guid {
    data1: 0x4605c4cb,
    data2: 0x2019,
    data3: 0x492a,
    data4: [0xad, 0xa4, 0x65, 0xf2, 0x0b, 0xb7, 0xd6, 0x7f],
};
const CLSID_DXC_ASSEMBLER: Guid = Guid {
    data1: 0xd728db68,
    data2: 0xf903,
    data3: 0x4f80,
    data4: [0x94, 0xcd, 0xdc, 0xcf, 0x76, 0xec, 0x71, 0x51],
};
const IID_IDXC_ASSEMBLER: Guid = Guid {
    data1: 0x091f7a26,
    data2: 0x1c1f,
    data3: 0x4948,
    data4: [0x90, 0x4b, 0xe6, 0xe3, 0xa8, 0xa7, 0x71, 0xd5],
};
const CLSID_DXC_COMPILER: Guid = Guid {
    data1: 0x73e22d93,
    data2: 0xe6ce,
    data3: 0x47f3,
    data4: [0xb5, 0xbf, 0xf0, 0x66, 0x4f, 0x39, 0xc1, 0xb0],
};
const IID_IDXC_COMPILER3: Guid = Guid {
    data1: 0x228b4687,
    data2: 0x5a6a,
    data3: 0x4730,
    data4: [0x90, 0x0c, 0x97, 0x02, 0xb2, 0x20, 0x3f, 0x54],
};
const CLSID_DXC_VALIDATOR: Guid = Guid {
    data1: 0x8ca3e215,
    data2: 0xf728,
    data3: 0x4cf3,
    data4: [0x8c, 0xdd, 0x88, 0xaf, 0x91, 0x75, 0x87, 0xa1],
};
const IID_IDXC_VALIDATOR: Guid = Guid {
    data1: 0xa6e82bd2,
    data2: 0x1fd7,
    data3: 0x4826,
    data4: [0x98, 0x11, 0x28, 0x57, 0xe7, 0x97, 0xf4, 0x9a],
};
const IID_IDXC_RESULT: Guid = Guid {
    data1: 0x58346cda,
    data2: 0xdde7,
    data3: 0x4497,
    data4: [0x94, 0x61, 0x6f, 0x87, 0xaf, 0x5e, 0x06, 0x59],
};
const ROV_PIXEL_SHADER_HASH: [u8; 32] = [
    0xc4, 0xcd, 0x1d, 0x4c, 0x23, 0x15, 0x15, 0xee,
    0x4d, 0x5c, 0x59, 0x7e, 0x84, 0xb2, 0xd7, 0x89,
    0x05, 0x67, 0x28, 0x61, 0xc0, 0xbd, 0x81, 0xce,
    0xec, 0x31, 0xbd, 0xc0, 0x05, 0x47, 0x9e, 0xcd,
];
const ROV_PIXEL_OUTPUT_HASH: [u8; 32] = [
    0x23, 0x8e, 0x30, 0xc6, 0xcc, 0x73, 0x28, 0xc7,
    0x00, 0x82, 0x6c, 0xa1, 0x4b, 0xba, 0xb8, 0x2a,
    0xfc, 0x8c, 0x94, 0x1f, 0x2c, 0x04, 0x2f, 0x37,
    0x35, 0x6c, 0x30, 0x5b, 0x9b, 0x82, 0x9e, 0x31,
];
const ROV_PIXEL_HLSL: &[u8] = include_bytes!("../candidates/rov_feedback_pixel.hlsl");
const ROV_ARG_T: [u16; 3] = [b'-' as u16, b'T' as u16, 0];
const ROV_ARG_PROFILE: [u16; 7] = [b'p' as u16, b's' as u16, b'_' as u16, b'6' as u16, b'_' as u16, b'6' as u16, 0];
const ROV_ARG_E: [u16; 3] = [b'-' as u16, b'E' as u16, 0];
const ROV_ARG_ENTRY: [u16; 7] = [b'm' as u16, b'a' as u16, b'i' as u16, b'n' as u16, b'P' as u16, b'S' as u16, 0];
const ROV_OPT_ARG: [u16; 4] = [b'-' as u16, b'O' as u16, b'3' as u16, b'\0' as u16];

static WAVE_FAIL_STAGE: AtomicUsize = AtomicUsize::new(0);
static LAST_FAIL_STAGE: AtomicUsize = AtomicUsize::new(0);
static PIXEL_CACHE_STATE: AtomicUsize = AtomicUsize::new(0);
static PIXEL_CACHE_POINTER: AtomicUsize = AtomicUsize::new(0);
static PIXEL_CACHE_LENGTH: AtomicUsize = AtomicUsize::new(0);
static PIXEL_FAIL_STAGE: AtomicUsize = AtomicUsize::new(0);

#[repr(C)]
struct DxcBuffer {
    ptr: *const c_void,
    size: usize,
    encoding: u32,
}

type DxcCreateInstance = unsafe extern "system" fn(*const Guid, *const Guid, *mut Handle) -> HResult;
type CreateBlobFromPinned =
    unsafe extern "system" fn(Handle, *const c_void, u32, u32, *mut Handle) -> HResult;
type Compile = unsafe extern "system" fn(
    Handle,
    *const DxcBuffer,
    *const *const u16,
    u32,
    Handle,
    *const Guid,
    *mut Handle,
) -> HResult;
type Disassemble =
    unsafe extern "system" fn(Handle, *const DxcBuffer, *const Guid, *mut Handle) -> HResult;
type Assemble = unsafe extern "system" fn(Handle, Handle, *mut Handle) -> HResult;
type Validate = unsafe extern "system" fn(Handle, Handle, u32, *mut Handle) -> HResult;
type GetStatus = unsafe extern "system" fn(Handle, *mut HResult) -> HResult;
type GetResult = unsafe extern "system" fn(Handle, *mut Handle) -> HResult;
type BlobGetPointer = unsafe extern "system" fn(Handle) -> *const u8;
type BlobGetSize = unsafe extern "system" fn(Handle) -> usize;
type Release = unsafe extern "system" fn(Handle) -> u32;

struct ComPtr(Handle);

impl ComPtr {
    fn null() -> Self {
        Self(ptr::null_mut())
    }

    fn out(&mut self) -> *mut Handle {
        &mut self.0
    }
}

impl Drop for ComPtr {
    fn drop(&mut self) {
        unsafe { release(self.0) };
    }
}

struct DxcContext {
    utils: ComPtr,
    compiler: ComPtr,
    assembler: ComPtr,
    validator: ComPtr,
    module: LibraryHandle,
}

struct LibraryHandle(Handle);

impl Drop for LibraryHandle {
    fn drop(&mut self) {
        unsafe {
            if !self.0.is_null() {
                let _ = FreeLibrary(self.0);
            }
        }
    }
}

unsafe fn create_interface(
    create_instance: DxcCreateInstance,
    clsid: &Guid,
    iid: &Guid,
    output: &mut ComPtr,
) -> bool {
    create_instance(clsid, iid, output.out()) >= 0 && !output.0.is_null()
}

impl DxcContext {
    unsafe fn new() -> Option<Self> {
        let module = load_dxc_runtime();
        if module.is_null() {
            return None;
        }
        let symbol = GetProcAddress(module, b"DxcCreateInstance\0".as_ptr());
        if symbol.is_null() {
            let _ = FreeLibrary(module);
            return None;
        }
        let create_instance: DxcCreateInstance = mem::transmute(symbol);
        let mut result = Self {
            utils: ComPtr::null(),
            compiler: ComPtr::null(),
            assembler: ComPtr::null(),
            validator: ComPtr::null(),
            module: LibraryHandle(module),
        };
        if !create_interface(create_instance, &CLSID_DXC_UTILS, &IID_IDXC_UTILS, &mut result.utils)
            || !create_interface(create_instance, &CLSID_DXC_COMPILER, &IID_IDXC_COMPILER3, &mut result.compiler)
            || !create_interface(create_instance, &CLSID_DXC_ASSEMBLER, &IID_IDXC_ASSEMBLER, &mut result.assembler)
            || !create_interface(create_instance, &CLSID_DXC_VALIDATOR, &IID_IDXC_VALIDATOR, &mut result.validator)
        {
            return None;
        }
        Some(result)
    }
}

// A completed container is copied out of DXC's COM object before the runtime
// objects are released. D3D12 consumes it synchronously during PSO creation.
pub struct PatchedShader {
    allocation: *mut c_void,
    length: usize,
    owned: bool,
}

impl PatchedShader {
    pub fn bytecode(&self) -> *const c_void {
        self.allocation as *const c_void
    }

    pub fn length(&self) -> usize {
        self.length
    }
}

impl Drop for PatchedShader {
    fn drop(&mut self) {
        unsafe {
            if self.owned && !self.allocation.is_null() {
                let _ = VirtualFree(self.allocation, 0, 0x8000);
            }
        }
    }
}

unsafe fn method<T: Copy>(object: Handle, slot: usize) -> Option<T> {
    if object.is_null() {
        return None;
    }
    let vtable = *(object as *const *const *const c_void);
    if vtable.is_null() {
        return None;
    }
    Some(mem::transmute_copy(&*vtable.add(slot)))
}

unsafe fn release(object: Handle) {
    if let Some(call) = method::<Release>(object, 2) {
        let _ = call(object);
    }
}

unsafe fn blob_data(blob: Handle) -> Option<(*const u8, usize)> {
    let get_pointer = method::<BlobGetPointer>(blob, 3)?;
    let get_size = method::<BlobGetSize>(blob, 4)?;
    let pointer = get_pointer(blob);
    let size = get_size(blob);
    if pointer.is_null() || size == 0 || size > 67_108_864 {
        None
    } else {
        Some((pointer, size))
    }
}

unsafe fn operation_succeeded(operation: Handle) -> bool {
    let call = match method::<GetStatus>(operation, 3) {
        Some(value) => value,
        None => return false,
    };
    let mut status = 0;
    call(operation, &mut status) >= 0 && status >= 0
}

unsafe fn result_blob(operation: Handle) -> Option<ComPtr> {
    let call = method::<GetResult>(operation, 4)?;
    let mut result = ComPtr::null();
    if call(operation, result.out()) < 0 || result.0.is_null() {
        None
    } else {
        Some(result)
    }
}

unsafe fn create_text_blob(context: &DxcContext, text: *const u8, length: usize) -> Option<ComPtr> {
    if text.is_null() || length == 0 || length > u32::MAX as usize {
        return None;
    }
    let create_blob = method::<CreateBlobFromPinned>(context.utils.0, 4)?;
    let mut result = ComPtr::null();
    if create_blob(
        context.utils.0,
        text as *const c_void,
        length as u32,
        65001,
        result.out(),
    ) < 0
        || result.0.is_null()
    {
        None
    } else {
        Some(result)
    }
}

unsafe fn assemble(context: &DxcContext, source: Handle) -> Option<ComPtr> {
    let call = method::<Assemble>(context.assembler.0, 3)?;
    let mut operation = ComPtr::null();
    if call(context.assembler.0, source, operation.out()) < 0
        || operation.0.is_null()
        || !operation_succeeded(operation.0)
    {
        return None;
    }
    result_blob(operation.0)
}

unsafe fn compile_rov_pixel_shader(require_expected_hash: bool) -> Option<PatchedShader> {
    PIXEL_FAIL_STAGE.store(1, Ordering::Release);
    let context = DxcContext::new()?;
    // IDxcCompiler3::Compile is vtable slot 3. These are the same DXC flags
    // used to produce the byte-for-byte authored ROV pixel shader offline.
    let compile = method::<Compile>(context.compiler.0, 3)?;
    let source = DxcBuffer {
        ptr: ROV_PIXEL_HLSL.as_ptr() as *const c_void,
        size: ROV_PIXEL_HLSL.len(),
        encoding: 65001,
    };
    let arguments: [*const u16; 5] = [
        ROV_ARG_T.as_ptr(),
        ROV_ARG_PROFILE.as_ptr(),
        ROV_ARG_E.as_ptr(),
        ROV_ARG_ENTRY.as_ptr(),
        ROV_OPT_ARG.as_ptr(),
    ];
    let mut operation = ComPtr::null();
    PIXEL_FAIL_STAGE.store(2, Ordering::Release);
    if compile(
        context.compiler.0,
        &source,
        arguments.as_ptr(),
        arguments.len() as u32,
        ptr::null_mut(),
        &IID_IDXC_RESULT,
        operation.out(),
    ) < 0
        || operation.0.is_null()
        || !operation_succeeded(operation.0)
    {
        PIXEL_FAIL_STAGE.store(3, Ordering::Release);
        return None;
    }
    PIXEL_FAIL_STAGE.store(4, Ordering::Release);
    let candidate = result_blob(operation.0)?;
    PIXEL_FAIL_STAGE.store(5, Ordering::Release);
    let (candidate_bytes, candidate_length) = blob_data(candidate.0)?;
    let candidate_slice = slice::from_raw_parts(candidate_bytes, candidate_length);
    if require_expected_hash && super::sha256(candidate_slice) != ROV_PIXEL_OUTPUT_HASH {
        PIXEL_FAIL_STAGE.store(6, Ordering::Release);
        return None;
    }

    PIXEL_FAIL_STAGE.store(7, Ordering::Release);
    let validate = method::<Validate>(context.validator.0, 3)?;
    let mut validation_operation = ComPtr::null();
    if validate(context.validator.0, candidate.0, 0, validation_operation.out()) < 0
        || validation_operation.0.is_null()
        || !operation_succeeded(validation_operation.0)
    {
        PIXEL_FAIL_STAGE.store(8, Ordering::Release);
        return None;
    }

    PIXEL_FAIL_STAGE.store(9, Ordering::Release);
    let allocation = VirtualAlloc(ptr::null_mut(), candidate_length, 0x3000, 0x04);
    if allocation.is_null() {
        PIXEL_FAIL_STAGE.store(10, Ordering::Release);
        return None;
    }
    ptr::copy_nonoverlapping(candidate_bytes, allocation as *mut u8, candidate_length);
    Some(PatchedShader {
        allocation,
        length: candidate_length,
        owned: true,
    })
}

pub fn is_rov_pixel_target(hash: &[u8; 32]) -> bool {
    hash == &ROV_PIXEL_SHADER_HASH
}

// ============================================================================
// Version-independent DXBC pre-filters and on-the-fly structural matcher
// (works across game updates such as 1.1.2.0 and 1.3.1 without fixed hashes).
// ============================================================================

pub fn dxbc_part<'a>(bytes: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
    if bytes.len() < 32 || bytes.get(0..4)? != b"DXBC" {
        return None;
    }
    let part_count = u32::from_le_bytes(bytes.get(28..32)?.try_into().ok()?) as usize;
    if part_count > 64 {
        return None;
    }
    let table_end = 32usize.checked_add(part_count.checked_mul(4)?)?;
    if table_end > bytes.len() {
        return None;
    }
    for i in 0..part_count {
        let off_pos = 32 + i * 4;
        let part_off = u32::from_le_bytes(bytes.get(off_pos..off_pos + 4)?.try_into().ok()?) as usize;
        let hdr_end = part_off.checked_add(8)?;
        if hdr_end > bytes.len() {
            continue;
        }
        if bytes.get(part_off..part_off + 4)? == tag {
            let size = u32::from_le_bytes(bytes.get(part_off + 4..hdr_end)?.try_into().ok()?) as usize;
            let data_end = hdr_end.checked_add(size)?;
            if data_end <= bytes.len() {
                return Some(&bytes[hdr_end..data_end]);
            }
            return None;
        }
    }
    None
}

pub fn sfi0_flags(bytes: &[u8]) -> Option<u64> {
    let sfi = dxbc_part(bytes, b"SFI0")?;
    if sfi.len() < 8 {
        return None;
    }
    Some(u64::from_le_bytes(sfi.get(0..8)?.try_into().ok()?))
}

pub fn compute_candidate_kind(raw: &[u8]) -> u8 {
    // 1 = umax32 (Int64Ops), 2 = wave16 (PersistentClusterCulling, non-Shadow)
    if sfi0_flags(raw).is_some_and(|flags| (flags & 0x8000) != 0) {
        return 1;
    }
    if let Some(psv0) = dxbc_part(raw, b"PSV0") {
        if contains(psv0, b"PersistentClusterCulling")
            && !contains(psv0, b"PersistentShadowClusterCulling")
        {
            return 2;
        }
    }
    0
}

pub fn is_dynamic_rov_pixel_candidate(raw: &[u8]) -> bool {
    if !sfi0_flags(raw).is_some_and(|flags| (flags & 0x8000) != 0) {
        return false;
    }
    let Some(isg1) = dxbc_part(raw, b"ISG1") else { return false; };
    if !contains(isg1, b"SV_Position") || !contains(isg1, b"MESHLET_ID") {
        return false;
    }
    let Some(psv0) = dxbc_part(raw, b"PSV0") else { return false; };
    contains(psv0, b"mainPS")
}

fn parse_u32_ascii(bytes: &[u8]) -> Option<u32> {
    let mut trimmed = trim_ascii(bytes);
    if let Some(rest) = trimmed.strip_prefix(b"i32 ") {
        trimmed = trim_ascii(rest);
    }
    if trimmed.is_empty() {
        return None;
    }
    let mut value = 0u32;
    for &b in trimmed {
        if !b.is_ascii_digit() {
            return None;
        }
        value = value.checked_mul(10)?.checked_add((b - b'0') as u32)?;
    }
    Some(value)
}

fn detect_rov_pixel_cb_reg(text: &[u8]) -> Option<u32> {
    // Verify atomicBinOp.i64 UMax (op 7) on u0 and extract cb0 screenSize regIndex.
    if !contains(text, b"SV_Position") || !contains(text, b"MESHLET_ID") {
        return None;
    }
    let mut has_u0_umax = false;
    let mut cb0_reg: Option<u32> = None;
    let mut offset = 0usize;
    while offset < text.len() {
        let (_, end, line) = next_line(text, offset);
        if let Some(call_at) = find_bytes(line, b"call i64 @dx.op.atomicBinOp.i64(") {
            let open = call_at + b"call i64 @dx.op.atomicBinOp.i64(".len();
            if let Some(close_rel) = line[open..].iter().position(|&ch| ch == b')') {
                let close = open + close_rel;
                let mut args: [&[u8]; 7] = [&[]; 7];
                let mut count = 0usize;
                let mut arg_start = open;
                for i in open..=close {
                    if i == close || line[i] == b',' {
                        if count >= args.len() { break; }
                        args[count] = trim_ascii(&line[arg_start..i]);
                        count += 1;
                        arg_start = i + 1;
                    }
                }
                if count == 7 && args[0] == b"i32 78" && args[2] == b"i32 7" {
                    if let Some(handle) = ssa_token(args[1]) {
                        if let Some((_, _, handle_rhs)) = find_definition(text, handle.as_bytes()) {
                            if let Some(ann) = find_bytes(handle_rhs, b"@dx.op.annotateHandle") {
                                if let Some(src_h) = ssa_token(&handle_rhs[ann + b"@dx.op.annotateHandle".len()..]) {
                                    if let Some((_, _, src_rhs)) = definition_rhs(text, &src_h) {
                                        if contains(src_rhs, b"@dx.op.createHandleFromBinding")
                                            && contains(src_rhs, b"%dx.types.ResBind { i32 0, i32 0, i32 0, i8 1 }")
                                        {
                                            has_u0_umax = true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        } else if let Some(call_at) = find_bytes(line, b"call %dx.types.CBufRet.f32 @dx.op.cbufferLoadLegacy.f32(") {
            let open = call_at + b"call %dx.types.CBufRet.f32 @dx.op.cbufferLoadLegacy.f32(".len();
            if let Some(close_rel) = line[open..].iter().position(|&ch| ch == b')') {
                let close = open + close_rel;
                let mut args: [&[u8]; 3] = [&[]; 3];
                let mut count = 0usize;
                let mut arg_start = open;
                for i in open..=close {
                    if i == close || line[i] == b',' {
                        if count >= args.len() { break; }
                        args[count] = trim_ascii(&line[arg_start..i]);
                        count += 1;
                        arg_start = i + 1;
                    }
                }
                if count == 3 && args[0] == b"i32 59" {
                    if let Some(reg) = parse_u32_ascii(args[2]) {
                        if reg <= 255 {
                            if let Some(handle) = ssa_token(args[1]) {
                                if let Some((_, _, handle_rhs)) = find_definition(text, handle.as_bytes()) {
                                    if let Some(ann) = find_bytes(handle_rhs, b"@dx.op.annotateHandle") {
                                        if let Some(src_h) = ssa_token(&handle_rhs[ann + b"@dx.op.annotateHandle".len()..]) {
                                            if let Some((_, _, src_rhs)) = definition_rhs(text, &src_h) {
                                                if contains(src_rhs, b"@dx.op.createHandleFromBinding")
                                                    && contains(src_rhs, b"%dx.types.ResBind { i32 0, i32 0, i32 0, i8 2 }")
                                                {
                                                    if cb0_reg.is_none() || reg == 23 {
                                                        cb0_reg = Some(reg);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        offset = end;
    }
    if has_u0_umax { cb0_reg } else { None }
}

unsafe fn compile_rov_pixel_shader_for_reg(reg: u32) -> Option<PatchedShader> {
    if reg == 23 {
        return compile_rov_pixel_shader(true);
    }
    let needle = b"packoffset(c23.x)";
    let pos = find_bytes(ROV_PIXEL_HLSL, needle)?;
    let mut hlsl_buf = [0u8; 2048];
    let mut at = 0usize;
    let prefix = &ROV_PIXEL_HLSL[..pos];
    let suffix = &ROV_PIXEL_HLSL[pos + needle.len()..];
    if prefix.len() + 32 + suffix.len() > hlsl_buf.len() {
        return None;
    }
    hlsl_buf[at..at + prefix.len()].copy_from_slice(prefix);
    at += prefix.len();
    hlsl_buf[at..at + 12].copy_from_slice(b"packoffset(c");
    at += 12;
    let mut digits = [0u8; 10];
    let mut dpos = digits.len();
    let mut v = reg;
    if v == 0 {
        dpos -= 1;
        digits[dpos] = b'0';
    } else {
        while v > 0 {
            dpos -= 1;
            digits[dpos] = b'0' + (v % 10) as u8;
            v /= 10;
        }
    }
    let dlen = digits.len() - dpos;
    hlsl_buf[at..at + dlen].copy_from_slice(&digits[dpos..]);
    at += dlen;
    hlsl_buf[at..at + 3].copy_from_slice(b".x)");
    at += 3;
    hlsl_buf[at..at + suffix.len()].copy_from_slice(suffix);
    at += suffix.len();

    let context = DxcContext::new()?;
    let compile = method::<Compile>(context.compiler.0, 3)?;
    let source = DxcBuffer {
        ptr: hlsl_buf.as_ptr() as *const c_void,
        size: at,
        encoding: 65001,
    };
    let arguments: [*const u16; 5] = [
        ROV_ARG_T.as_ptr(),
        ROV_ARG_PROFILE.as_ptr(),
        ROV_ARG_E.as_ptr(),
        ROV_ARG_ENTRY.as_ptr(),
        ROV_OPT_ARG.as_ptr(),
    ];
    let mut operation = ComPtr::null();
    if compile(
        context.compiler.0,
        &source,
        arguments.as_ptr(),
        arguments.len() as u32,
        ptr::null_mut(),
        &IID_IDXC_RESULT,
        operation.out(),
    ) < 0
        || operation.0.is_null()
        || !operation_succeeded(operation.0)
    {
        return None;
    }
    let candidate = result_blob(operation.0)?;
    let (candidate_bytes, candidate_length) = blob_data(candidate.0)?;
    let validate = method::<Validate>(context.validator.0, 3)?;
    let mut validation_operation = ComPtr::null();
    if validate(context.validator.0, candidate.0, 0, validation_operation.out()) < 0
        || validation_operation.0.is_null()
        || !operation_succeeded(validation_operation.0)
    {
        return None;
    }
    let allocation = VirtualAlloc(ptr::null_mut(), candidate_length, 0x3000, 0x04);
    if allocation.is_null() {
        return None;
    }
    ptr::copy_nonoverlapping(candidate_bytes, allocation as *mut u8, candidate_length);
    Some(PatchedShader {
        allocation,
        length: candidate_length,
        owned: true,
    })
}

unsafe fn transform_rov_pixel_dynamic(bytecode: *const u8, bytecode_length: usize) -> Option<PatchedShader> {
    if bytecode.is_null()
        || bytecode_length < 4
        || bytecode_length > 67_108_864
        || ptr::read_unaligned(bytecode as *const u32) != u32::from_le_bytes(*b"DXBC")
    {
        return None;
    }
    let context = DxcContext::new()?;
    let disassemble = method::<Disassemble>(context.compiler.0, 4)?;
    let input = DxcBuffer { ptr: bytecode as *const c_void, size: bytecode_length, encoding: 0 };
    let mut operation = ComPtr::null();
    if disassemble(context.compiler.0, &input, &IID_IDXC_RESULT, operation.out()) < 0
        || operation.0.is_null()
        || !operation_succeeded(operation.0)
    {
        return None;
    }
    let blob = result_blob(operation.0)?;
    let (text_ptr, mut text_len) = blob_data(blob.0)?;
    while text_len > 0 && *text_ptr.add(text_len - 1) == 0 {
        text_len -= 1;
    }
    if text_len == 0 || text_len > 4_194_304 {
        return None;
    }
    let text = slice::from_raw_parts(text_ptr, text_len);
    let cb_reg = detect_rov_pixel_cb_reg(text)?;
    compile_rov_pixel_shader_for_reg(cb_reg)
}

const DYN_CACHE_CAP: usize = 64;

struct DynCacheEntry {
    state: AtomicUsize, // 0 empty, 1 building, 2 patched, 3 skipped/failed
    ptr: AtomicUsize,
    len: AtomicUsize,
    kind: u8,
    hash: [u8; 32],
}

impl DynCacheEntry {
    const fn new() -> Self {
        Self {
            state: AtomicUsize::new(0),
            ptr: AtomicUsize::new(0),
            len: AtomicUsize::new(0),
            kind: 0,
            hash: [0u8; 32],
        }
    }
}

static DYN_CACHE_LOCK: AtomicUsize = AtomicUsize::new(0);
static mut DYN_CACHE: [DynCacheEntry; DYN_CACHE_CAP] = [const { DynCacheEntry::new() }; DYN_CACHE_CAP];

fn dyn_hash_slot(hash: &[u8; 32], kind: u8) -> usize {
    let mut v = 0xcbf29ce484222325u64 ^ kind as u64;
    for &b in hash {
        v ^= b as u64;
        v = v.wrapping_mul(0x100000001b3);
    }
    (v as usize) & (DYN_CACHE_CAP - 1)
}

unsafe fn dyn_claim_or_find(hash: &[u8; 32], kind: u8) -> Option<(usize, bool)> {
    while DYN_CACHE_LOCK.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire).is_err() {
        spin_loop();
    }
    let start = dyn_hash_slot(hash, kind);
    let mut result = None;
    for probe in 0..DYN_CACHE_CAP {
        let idx = (start + probe) & (DYN_CACHE_CAP - 1);
        let entry = &mut *ptr::addr_of_mut!(DYN_CACHE[idx]);
        let st = entry.state.load(Ordering::Acquire);
        if st == 0 {
            entry.hash = *hash;
            entry.kind = kind;
            entry.state.store(1, Ordering::Release);
            result = Some((idx, true));
            break;
        }
        if entry.kind == kind && entry.hash == *hash {
            result = Some((idx, false));
            break;
        }
    }
    DYN_CACHE_LOCK.store(0, Ordering::Release);
    result
}

pub unsafe fn dynamic_rov_pixel_replacement(hash: &[u8; 32], raw: &[u8]) -> Option<&'static [u8]> {
    if hash == &ROV_PIXEL_SHADER_HASH {
        return rov_pixel_replacement();
    }
    if !is_dynamic_rov_pixel_candidate(raw) {
        return None;
    }
    let (slot, owner) = dyn_claim_or_find(hash, 3)?;
    let entry = &*ptr::addr_of!(DYN_CACHE[slot]);
    if owner {
        let Some(mut generated) = transform_rov_pixel_dynamic(raw.as_ptr(), raw.len()) else {
            entry.state.store(3, Ordering::Release);
            return None;
        };
        let pointer = generated.allocation as usize;
        let length = generated.length;
        if pointer == 0 || length == 0 {
            entry.state.store(3, Ordering::Release);
            return None;
        }
        generated.owned = false;
        entry.len.store(length, Ordering::Release);
        entry.ptr.store(pointer, Ordering::Release);
        entry.state.store(2, Ordering::Release);
        return Some(slice::from_raw_parts(pointer as *const u8, length));
    }
    loop {
        match entry.state.load(Ordering::Acquire) {
            2 => {
                let pointer = entry.ptr.load(Ordering::Acquire) as *const u8;
                let length = entry.len.load(Ordering::Acquire);
                if pointer.is_null() || length == 0 { return None; }
                return Some(slice::from_raw_parts(pointer, length));
            }
            3 => return None,
            _ => spin_loop(),
        }
    }
}

pub unsafe fn transform_dynamic_compute(
    hash: &[u8; 32],
    kind: u8,
    bytecode: *const c_void,
    bytecode_length: usize,
) -> Option<PatchedShader> {
    if kind != 1 && kind != 2 {
        return None;
    }
    let (slot, owner) = dyn_claim_or_find(hash, kind)?;
    let entry = &*ptr::addr_of!(DYN_CACHE[slot]);
    if owner {
        let generated = if kind == 2 {
            transform_wave_shader(bytecode as *const u8, bytecode_length)
        } else {
            transform_shader(bytecode as *const u8, bytecode_length)
        };
        let Some(mut generated) = generated else {
            entry.state.store(3, Ordering::Release);
            return None;
        };
        let pointer = generated.allocation as usize;
        let length = generated.length;
        if pointer == 0 || length == 0 {
            entry.state.store(3, Ordering::Release);
            return None;
        }
        generated.owned = false;
        entry.len.store(length, Ordering::Release);
        entry.ptr.store(pointer, Ordering::Release);
        entry.state.store(2, Ordering::Release);
        return Some(PatchedShader {
            allocation: pointer as *mut c_void,
            length,
            owned: false,
        });
    }
    loop {
        match entry.state.load(Ordering::Acquire) {
            2 => {
                let pointer = entry.ptr.load(Ordering::Acquire);
                let length = entry.len.load(Ordering::Acquire);
                if pointer == 0 || length == 0 { return None; }
                return Some(PatchedShader {
                    allocation: pointer as *mut c_void,
                    length,
                    owned: false,
                });
            }
            3 => return None,
            _ => spin_loop(),
        }
    }
}

pub fn rov_pixel_replacement() -> Option<&'static [u8]> {
    loop {
        match PIXEL_CACHE_STATE.load(Ordering::Acquire) {
            2 => {
                let pointer = PIXEL_CACHE_POINTER.load(Ordering::Acquire) as *const u8;
                let length = PIXEL_CACHE_LENGTH.load(Ordering::Acquire);
                if pointer.is_null() || length == 0 {
                    return None;
                }
                return Some(unsafe { slice::from_raw_parts(pointer, length) });
            }
            3 => return None,
            1 => spin_loop(),
            0 => {
                if PIXEL_CACHE_STATE
                    .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
                    .is_err()
                {
                    continue;
                }
                let generated = unsafe { compile_rov_pixel_shader(true) };
                if let Some(mut shader) = generated {
                    let pointer = shader.allocation as usize;
                    let length = shader.length;
                    // This allocation intentionally lives for the process lifetime: PSOs may
                    // retain the bytecode pointer while the DXC COM objects are released.
                    shader.owned = false;
                    PIXEL_CACHE_LENGTH.store(length, Ordering::Relaxed);
                    PIXEL_CACHE_POINTER.store(pointer, Ordering::Relaxed);
                    PIXEL_CACHE_STATE.store(2, Ordering::Release);
                } else {
                    PIXEL_CACHE_STATE.store(3, Ordering::Release);
                }
            }
            _ => return None,
        }
    }
}

fn find_unique(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    let mut found = None;
    for at in 0..=haystack.len() - needle.len() {
        if &haystack[at..at + needle.len()] == needle {
            if found.is_some() {
                return None;
            }
            found = Some(at);
        }
    }
    found
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && needle.len() <= haystack.len()
        && haystack.windows(needle.len()).any(|window| window == needle)
}

unsafe fn replace_once(
    source: *const u8,
    source_length: usize,
    destination: *mut u8,
    destination_capacity: usize,
    needle: &[u8],
    replacement: &[u8],
) -> Option<usize> {
    let input = slice::from_raw_parts(source, source_length);
    let at = find_unique(input, needle)?;
    let output_length = source_length.checked_sub(needle.len())?.checked_add(replacement.len())?;
    if output_length > destination_capacity {
        return None;
    }
    ptr::copy_nonoverlapping(source, destination, at);
    ptr::copy_nonoverlapping(replacement.as_ptr(), destination.add(at), replacement.len());
    let tail_at = at + needle.len();
    let tail_len = source_length - tail_at;
    ptr::copy_nonoverlapping(
        source.add(tail_at),
        destination.add(at + replacement.len()),
        tail_len,
    );
    Some(output_length)
}

const HELPER: &[u8] = b"declare i32 @dx.op.atomicBinOp.i32(i32, %dx.types.Handle, i32, i32, i32, i32, i32)\ndefine void @__re9_atomic_umax32(i32 %index, i32 %newHi, i32 %newLo) {\nentry:\n  %rawHandle = call %dx.types.Handle @dx.op.createHandleFromBinding(i32 217, %dx.types.ResBind { i32 0, i32 0, i32 0, i8 1 }, i32 0, i1 false)\n  %h = call %dx.types.Handle @dx.op.annotateHandle(i32 216, %dx.types.Handle %rawHandle, %dx.types.ResourceProperties { i32 4108, i32 8 })\n  %prevHi = call i32 @dx.op.atomicBinOp.i32(i32 78, %dx.types.Handle %h, i32 7, i32 %index, i32 4, i32 undef, i32 %newHi)\n  %depthWins = icmp ugt i32 %newHi, %prevHi\n  br i1 %depthWins, label %replace_id, label %check_tie\nreplace_id:\n  %replacedId = call i32 @dx.op.atomicBinOp.i32(i32 78, %dx.types.Handle %h, i32 8, i32 %index, i32 0, i32 undef, i32 %newLo)\n  br label %done\ncheck_tie:\n  %sameDepth = icmp eq i32 %newHi, %prevHi\n  br i1 %sameDepth, label %maximize_id, label %done\nmaximize_id:\n  %maximizedId = call i32 @dx.op.atomicBinOp.i32(i32 78, %dx.types.Handle %h, i32 7, i32 %index, i32 0, i32 undef, i32 %newLo)\n  br label %done\ndone:\n  ret void\n}\nattributes #0 = { nounwind readnone }";

const OLD_RESOURCE_TYPE: &str = "%\"class.RWStructuredBuffer<unsigned long long>\"";
const NEW_RESOURCE_TYPE: &str = "%\"class.RWStructuredBuffer<vector<unsigned int, 2> >\"";
const I32_ATOMIC_DECL: &str = "declare i32 @dx.op.atomicBinOp.i32(i32, %dx.types.Handle, i32, i32, i32, i32, i32)";
const HELPER_BODY: &str = "define void @__re9_atomic_umax32(i32 %index, i32 %newHi, i32 %newLo) {\nentry:\n  %rawHandle = call %dx.types.Handle @dx.op.createHandleFromBinding(i32 217, %dx.types.ResBind { i32 0, i32 0, i32 0, i8 1 }, i32 0, i1 false)\n  %h = call %dx.types.Handle @dx.op.annotateHandle(i32 216, %dx.types.Handle %rawHandle, %dx.types.ResourceProperties { i32 4108, i32 8 })\n  %prevHi = call i32 @dx.op.atomicBinOp.i32(i32 78, %dx.types.Handle %h, i32 7, i32 %index, i32 4, i32 undef, i32 %newHi)\n  %depthWins = icmp ugt i32 %newHi, %prevHi\n  br i1 %depthWins, label %replace_id, label %check_tie\nreplace_id:\n  %replacedId = call i32 @dx.op.atomicBinOp.i32(i32 78, %dx.types.Handle %h, i32 8, i32 %index, i32 0, i32 undef, i32 %newLo)\n  br label %done\ncheck_tie:\n  %sameDepth = icmp eq i32 %newHi, %prevHi\n  br i1 %sameDepth, label %maximize_id, label %done\nmaximize_id:\n  %maximizedId = call i32 @dx.op.atomicBinOp.i32(i32 78, %dx.types.Handle %h, i32 7, i32 %index, i32 0, i32 undef, i32 %newLo)\n  br label %done\ndone:\n  ret void\n}\n";

#[derive(Clone, Copy)]
struct SsaName {
    bytes: [u8; 32],
    length: usize,
}

impl SsaName {
    fn as_bytes(&self) -> &[u8] { &self.bytes[..self.length] }
}

fn ssa_token(input: &[u8]) -> Option<SsaName> {
    let mut at = 0usize;
    while at < input.len() {
        if input[at] == b'%' && at + 1 < input.len() && input[at + 1].is_ascii_digit() {
            let mut end = at + 1;
            while end < input.len() && (input[end].is_ascii_alphanumeric() || input[end] == b'_' || input[end] == b'.') { end += 1; }
            let length = end - at;
            if length > 32 { return None; }
            let mut bytes = [0u8; 32];
            bytes[..length].copy_from_slice(&input[at..end]);
            return Some(SsaName { bytes, length });
        }
        at += 1;
    }
    None
}

fn is_ws(byte: u8) -> bool { byte == b' ' || byte == b'\t' || byte == b'\r' || byte == b'\n' }

fn trim_ascii(mut bytes: &[u8]) -> &[u8] {
    while !bytes.is_empty() && is_ws(bytes[0]) { bytes = &bytes[1..]; }
    while !bytes.is_empty() && is_ws(bytes[bytes.len() - 1]) { bytes = &bytes[..bytes.len() - 1]; }
    bytes
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() { return None; }
    haystack.windows(needle.len()).position(|part| part == needle)
}

fn split_comment(line: &[u8]) -> &[u8] {
    match line.iter().position(|byte| *byte == b';') { Some(at) => &line[..at], None => line }
}

fn next_line(text: &[u8], offset: usize) -> (usize, usize, &[u8]) {
    let start = offset;
    let end = match text[offset..].iter().position(|byte| *byte == b'\n') { Some(n) => offset + n + 1, None => text.len() };
    (start, end, &text[start..end])
}

fn token_at(mut bytes: &[u8], index: usize) -> Option<&[u8]> {
    let mut current = 0usize;
    loop {
        while !bytes.is_empty() && is_ws(bytes[0]) { bytes = &bytes[1..]; }
        if bytes.is_empty() { return None; }
        let end = bytes.iter().position(|byte| is_ws(*byte)).unwrap_or(bytes.len());
        let mut token = &bytes[..end];
        while !token.is_empty() && (token[token.len() - 1] == b',' || token[token.len() - 1] == b')') { token = &token[..token.len() - 1]; }
        if current == index { return Some(token); }
        current += 1;
        bytes = &bytes[end..];
    }
}

fn find_definition<'a>(text: &'a [u8], name: &[u8]) -> Option<(usize, usize, &'a [u8])> {
    let mut offset = 0usize;
    while offset < text.len() {
        let (start, end, line) = next_line(text, offset);
        let code = trim_ascii(split_comment(line));
        if let Some(eq) = find_bytes(code, b" = ") {
            if trim_ascii(&code[..eq]) == name { return Some((start, end, trim_ascii(&code[eq + 3..]))); }
        }
        offset = end;
    }
    None
}

fn count_ssa_uses(text: &[u8], name: &[u8]) -> usize {
    let mut count = 0usize;
    let mut offset = 0usize;
    while offset < text.len() {
        let (_, end, line) = next_line(text, offset);
        let code = split_comment(line);
        let mut at = 0usize;
        while at < code.len() {
            if let Some(rel) = find_bytes(&code[at..], name) {
                let found = at + rel;
                let before_ok = found == 0 || !code[found - 1].is_ascii_alphanumeric() && code[found - 1] != b'_' && code[found - 1] != b'.';
                let after = found + name.len();
                let after_ok = after == code.len() || !code[after].is_ascii_alphanumeric() && code[after] != b'_' && code[after] != b'.';
                if before_ok && after_ok { count += 1; }
                at = after;
            } else { break; }
        }
        offset = end;
    }
    count
}

fn definition_rhs<'a>(text: &'a [u8], name: &SsaName) -> Option<(usize, usize, &'a [u8])> {
    find_definition(text, name.as_bytes())
}

fn parse_zext_i32_i64(rhs: &[u8]) -> Option<SsaName> {
    if token_at(rhs, 0)? != b"zext" || token_at(rhs, 1)? != b"i32" || token_at(rhs, 3)? != b"to" || token_at(rhs, 4)? != b"i64" { return None; }
    ssa_token(token_at(rhs, 2)?)
}

fn parse_shl32(rhs: &[u8]) -> Option<SsaName> {
    if token_at(rhs, 0)? != b"shl" { return None; }
    let mut i64_index = None;
    for i in 1..8 { if token_at(rhs, i) == Some(&b"i64"[..]) { i64_index = Some(i); break; } }
    let i = i64_index?;
    if token_at(rhs, i + 2)? != b"32" { return None; }
    ssa_token(token_at(rhs, i + 1)?)
}

unsafe fn replace_span(source: *const u8, length: usize, destination: *mut u8, capacity: usize, start: usize, end: usize, replacement: &[u8]) -> Option<usize> {
    if start > end || end > length { return None; }
    let output_length = length.checked_sub(end - start)?.checked_add(replacement.len())?;
    if output_length > capacity { return None; }
    ptr::copy_nonoverlapping(source, destination, start);
    ptr::copy_nonoverlapping(replacement.as_ptr(), destination.add(start), replacement.len());
    ptr::copy_nonoverlapping(source.add(end), destination.add(start + replacement.len()), length - end);
    Some(output_length)
}

unsafe fn apply_span(current: *mut u8, current_length: usize, a: *mut u8, b: *mut u8, capacity: usize, start: usize, end: usize, replacement: &[u8]) -> Option<(*mut u8, usize)> {
    let next = if current == a { b } else { a };
    let length = replace_span(current, current_length, next, capacity, start, end, replacement)?;
    Some((next, length))
}

unsafe fn replace_first_text(current: *mut u8, current_length: usize, a: *mut u8, b: *mut u8, capacity: usize, needle: &[u8], replacement: &[u8]) -> Option<(*mut u8, usize)> {
    let text = slice::from_raw_parts(current, current_length);
    let at = text.windows(needle.len()).position(|part| part == needle)?;
    apply_span(current, current_length, a, b, capacity, at, at + needle.len(), replacement)
}

unsafe fn remove_definition(current: *mut u8, current_length: usize, a: *mut u8, b: *mut u8, capacity: usize, name: &SsaName) -> Option<(*mut u8, usize)> {
    let text = slice::from_raw_parts(current, current_length);
    let (start, end, _) = find_definition(text, name.as_bytes())?;
    apply_span(current, current_length, a, b, capacity, start, end, b"")
}

fn make_identity_add(output: &mut [u8], name: &SsaName, source: &SsaName) -> Option<usize> {
    let parts: [&[u8]; 5] = [b"  ", name.as_bytes(), b" = add i32 ", source.as_bytes(), b", 0\n"];
    let mut length = 0usize;
    for part in parts {
        if length.checked_add(part.len())? > output.len() { return None; }
        output[length..length + part.len()].copy_from_slice(part);
        length += part.len();
    }
    Some(length)
}

#[derive(Clone, Copy)]
struct AtomicPattern {
    start: usize,
    end: usize,
    index: SsaName,
    high: SsaName,
    low: SsaName,
    result: SsaName,
    packed: SsaName,
    shifted: SsaName,
    high_zext: SsaName,
    low_zext: SsaName,
}

fn find_umax_atomic(text: &[u8]) -> Option<AtomicPattern> {
    let mut found: Option<(usize, usize, SsaName, SsaName, SsaName, SsaName)> = None;
    let mut offset = 0usize;
    while offset < text.len() {
        let (start, end, line) = next_line(text, offset);
        if let Some(call_at) = find_bytes(line, b"call i64 @dx.op.atomicBinOp.i64(") {
            if found.is_some() { return None; }
            let open = call_at + b"call i64 @dx.op.atomicBinOp.i64(".len();
            let close = line[open..].iter().position(|byte| *byte == b')')? + open;
            let mut args: [&[u8]; 7] = [&[]; 7];
            let mut count = 0usize;
            let mut arg_start = open;
            for i in open..=close {
                if i == close || line[i] == b',' {
                    if count >= args.len() { return None; }
                    args[count] = trim_ascii(&line[arg_start..i]);
                    count += 1;
                    arg_start = i + 1;
                }
            }
            if count != 7 || args[0] != b"i32 78" || args[2] != b"i32 7" || args[4] != b"i32 0" || args[5] != b"i32 undef" { return None; }
            let index = ssa_token(args[3])?;
            let packed = ssa_token(args[6])?;
            let handle = ssa_token(args[1])?;
            let eq = find_bytes(line, b" = ")?;
            let result = ssa_token(trim_ascii(&line[..eq]))?;
            found = Some((start, end, index, packed, handle, result));
        }
        offset = end;
    }
    let (start, end, index, packed, handle, result) = found?;
    let (_, _, pack_rhs) = definition_rhs(text, &packed)?;
    if token_at(pack_rhs, 0)? != b"or" || token_at(pack_rhs, 1)? != b"i64" { return None; }
    let left = ssa_token(token_at(pack_rhs, 2)?)?;
    let right = ssa_token(token_at(pack_rhs, 3)?)?;
    let left_shift = definition_rhs(text, &left).and_then(|(_, _, rhs)| parse_shl32(rhs));
    let right_shift = definition_rhs(text, &right).and_then(|(_, _, rhs)| parse_shl32(rhs));
    let (shifted, low_zext) = match (left_shift, right_shift) {
        (Some(_), None) => (left, right),
        (None, Some(_)) => (right, left),
        _ => return None,
    };
    let (_, _, shift_rhs) = definition_rhs(text, &shifted)?;
    let high_zext = parse_shl32(shift_rhs)?;
    let (_, _, high_rhs) = definition_rhs(text, &high_zext)?;
    let high = parse_zext_i32_i64(high_rhs)?;
    let (_, _, low_rhs) = definition_rhs(text, &low_zext)?;
    let low = parse_zext_i32_i64(low_rhs)?;
    if count_ssa_uses(text, packed.as_bytes()) != 2 || count_ssa_uses(text, shifted.as_bytes()) != 2 || count_ssa_uses(text, high_zext.as_bytes()) != 2 || count_ssa_uses(text, low_zext.as_bytes()) != 2 || count_ssa_uses(text, result.as_bytes()) != 1 { return None; }
    let (_, _, handle_rhs) = find_definition(text, handle.as_bytes())?;
    let annotation = find_bytes(handle_rhs, b"@dx.op.annotateHandle")?;
    let source_handle = ssa_token(&handle_rhs[annotation + b"@dx.op.annotateHandle".len()..])?;
    let (_, _, source_rhs) = definition_rhs(text, &source_handle)?;
    if find_bytes(source_rhs, b"@dx.op.createHandleFromBinding").is_none() || find_bytes(source_rhs, b"%dx.types.ResBind { i32 0, i32 0, i32 0, i8 1 }").is_none() { return None; }
    Some(AtomicPattern { start, end, index, high, low, result, packed, shifted, high_zext, low_zext })
}

unsafe fn rewrite_umax_ir(source: *mut u8, length: usize, a: *mut u8, b: *mut u8, capacity: usize) -> Option<(*mut u8, usize)> {
    LAST_FAIL_STAGE.store(1, Ordering::Release);
    let original = slice::from_raw_parts(source, length);
    let pattern = find_umax_atomic(original)?;
    LAST_FAIL_STAGE.store(2, Ordering::Release);
    let index_text = pattern.index.as_bytes();
    let high_text = pattern.high.as_bytes();
    let low_text = pattern.low.as_bytes();
    let mut call_line = [0u8; 192];
    let mut call_len = 0usize;
    for bytes in [b"  call void @__re9_atomic_umax32(i32 " as &[u8], index_text, b", i32 ", high_text, b", i32 ", low_text, b")\n  "] {
        if call_len + bytes.len() > call_line.len() { return None; }
        call_line[call_len..call_len + bytes.len()].copy_from_slice(bytes);
        call_len += bytes.len();
    }
    let result_add = make_identity_add(&mut call_line[call_len..], &pattern.result, &pattern.high)?;
    call_len += result_add;

    let mut current = source;
    let mut current_length = length;
    let next = if current == a { b } else { a };
    current_length = replace_span(current, current_length, next, capacity, pattern.start, pattern.end, &call_line[..call_len])?;
    current = next;
    LAST_FAIL_STAGE.store(3, Ordering::Release);

    let identities = [
        (pattern.packed, pattern.low_zext),
        (pattern.shifted, pattern.high_zext),
        (pattern.high_zext, pattern.high),
        (pattern.low_zext, pattern.low),
    ];
    for (name, source_name) in identities {
        let text = slice::from_raw_parts(current, current_length);
        let (start, end, _) = find_definition(text, name.as_bytes())?;
        let mut identity_line = [0u8; 96];
        let identity_length = make_identity_add(&mut identity_line, &name, &source_name)?;
        let replacement = if current == a { b } else { a };
        current_length = replace_span(current, current_length, replacement, capacity, start, end, &identity_line[..identity_length])?;
        current = replacement;
    }
    LAST_FAIL_STAGE.store(4, Ordering::Release);

    let declaration = b"declare i64 @dx.op.atomicBinOp.i64(";
    let text = slice::from_raw_parts(current, current_length);
    let declaration_at = text.windows(declaration.len()).position(|part| part == declaration)?;
    let decl_start = text[..declaration_at].iter().rposition(|byte| *byte == b'\n').map(|v| v + 1).unwrap_or(0);
    let decl_end = text[declaration_at..].iter().position(|byte| *byte == b'\n').map(|n| declaration_at + n + 1).unwrap_or(text.len());
    let replacement = if current == a { b } else { a };
    current_length = replace_span(current, current_length, replacement, capacity, decl_start, decl_end, b"")?;
    current = replacement;
    LAST_FAIL_STAGE.store(5, Ordering::Release);

    let old_type = OLD_RESOURCE_TYPE.as_bytes();
    let new_type = NEW_RESOURCE_TYPE.as_bytes();
    let mut type_replacements = 0usize;
    loop {
        let text = slice::from_raw_parts(current, current_length);
        let at = match text.windows(old_type.len()).position(|part| part == old_type) { Some(v) => v, None => break };
        let replacement = if current == a { b } else { a };
        current_length = replace_span(current, current_length, replacement, capacity, at, at + old_type.len(), new_type)?;
        current = replacement;
        type_replacements += 1;
        if type_replacements > 8 { return None; }
    }
    if type_replacements < 2 { return None; }
    LAST_FAIL_STAGE.store(6, Ordering::Release);

    let text = slice::from_raw_parts(current, current_length);
    let mut resource_metadata = None;
    let mut offset = 0usize;
    while offset < text.len() {
        let (start, end, line) = next_line(text, offset);
        if find_bytes(line, new_type).is_some() && find_bytes(line, b"undef").is_some() {
            let marker = line.iter().rposition(|byte| *byte == b'!')? + 1;
            let digits = line[marker..].iter().take_while(|byte| byte.is_ascii_digit()).count();
            if digits == 0 { return None; }
            resource_metadata = Some((start, end, &line[marker..marker + digits]));
            break;
        }
        offset = end;
    }
    let (_resource_line_start, _, resource_id) = resource_metadata?;
    let mut metadata_name_buffer = [0u8; 24];
    let metadata_name_length = format_metadata_name(resource_id, &mut metadata_name_buffer)?;
    let text = slice::from_raw_parts(current, current_length);
    let (metadata_start, metadata_end, _) = find_definition(text, &metadata_name_buffer[..metadata_name_length])?;
    let metadata_line = &text[metadata_start..metadata_end];
    let old_properties = b"!{i32 1, i32 8, i32 3, i32 1}";
    let prop_at = find_bytes(metadata_line, old_properties)?;
    let prop_start = metadata_start + prop_at;
    let prop_end = prop_start + old_properties.len();
    let new_metadata_rhs = b"!{i32 1, i32 8}";
    let replacement = if current == a { b } else { a };
    current_length = replace_span(current, current_length, replacement, capacity, prop_start, prop_end, new_metadata_rhs)?;
    current = replacement;
    LAST_FAIL_STAGE.store(7, Ordering::Release);

    let old_mask = b"i64 1075314960";
    let text = slice::from_raw_parts(current, current_length);
    if count_occurrences(text, old_mask) != 1 { return None; }
    let (next, new_length) = replace_first_text(current, current_length, a, b, capacity, old_mask, b"i64 1074266128")?;
    current = next;
    current_length = new_length;
    LAST_FAIL_STAGE.store(8, Ordering::Release);

    let helper_name = b"define void @__re9_atomic_umax32";
    let text = slice::from_raw_parts(current, current_length);
    if contains(text, helper_name) { return None; }
    let mut insertion = None;
    let mut offset = 0usize;
    while offset < text.len() {
        let (_start, end, line) = next_line(text, offset);
        let trimmed = trim_ascii(line);
        if trimmed.first() == Some(&b'!') && trimmed.get(1).map(|b| b.is_ascii_digit()).unwrap_or(false) && find_bytes(trimmed, b" = !{").is_some() {
            insertion = Some(offset);
            break;
        }
        offset = end;
    }
    let insertion = insertion?;
    LAST_FAIL_STAGE.store(10, Ordering::Release);
    let needs_i32_decl = find_bytes(text, b"declare i32 @dx.op.atomicBinOp.i32(").is_none();
    let body = HELPER_BODY.as_bytes();
    LAST_FAIL_STAGE.store(11, Ordering::Release);
    let replacement = if current == a { b } else { a };
    current_length = replace_span(current, current_length, replacement, capacity, insertion, insertion, body)?;
    current = replacement;
    if needs_i32_decl {
        let text = slice::from_raw_parts(current, current_length);
        let helper_at = find_bytes(text, b"define void @__re9_atomic_umax32")?;
        let declaration = I32_ATOMIC_DECL.as_bytes();
        let mut decl_line = [0u8; 128];
        if declaration.len() + 1 > decl_line.len() { return None; }
        decl_line[..declaration.len()].copy_from_slice(declaration);
        decl_line[declaration.len()] = b'\n';
        let replacement = if current == a { b } else { a };
        current_length = replace_span(current, current_length, replacement, capacity, helper_at, helper_at, &decl_line[..declaration.len() + 1])?;
        current = replacement;
    }
    LAST_FAIL_STAGE.store(9, Ordering::Release);

    let final_text = slice::from_raw_parts(current, current_length);
    if contains(final_text, b"@dx.op.atomicBinOp.i64") { LAST_FAIL_STAGE.store(12, Ordering::Release); return None; }
    if contains(final_text, b"zext i32") && contains(final_text, b"to i64") { LAST_FAIL_STAGE.store(13, Ordering::Release); return None; }
    if contains(final_text, b"shl nuw i64") { LAST_FAIL_STAGE.store(14, Ordering::Release); return None; }
    if contains(final_text, b"or i64") { LAST_FAIL_STAGE.store(15, Ordering::Release); return None; }
    Some((current, current_length))
}

fn last_numeric_metadata_reference(bytes: &[u8]) -> Option<&[u8]> {
    let mut found = None;
    let mut at = 0usize;
    while at + 1 < bytes.len() {
        if bytes[at] == b'!' && bytes[at + 1].is_ascii_digit() {
            let start = at;
            at += 2;
            while at < bytes.len() && bytes[at].is_ascii_digit() { at += 1; }
            found = Some(&bytes[start..at]);
        } else {
            at += 1;
        }
    }
    found
}

unsafe fn rewrite_wave_size_ir(
    source: *mut u8,
    length: usize,
    destination: *mut u8,
    capacity: usize,
) -> Option<usize> {
    let text = slice::from_raw_parts(source, length);
    let (_, _, entries_rhs) = match find_definition(text, b"!dx.entryPoints") { Some(v) => v, None => { WAVE_FAIL_STAGE.store(201, Ordering::Release); return None; } };
    let entry_id = match last_numeric_metadata_reference(entries_rhs) { Some(v) => v, None => { WAVE_FAIL_STAGE.store(202, Ordering::Release); return None; } };
    let (_, _, entry_rhs) = match find_definition(text, entry_id) { Some(v) => v, None => { WAVE_FAIL_STAGE.store(203, Ordering::Release); return None; } };
    if !contains(entry_rhs, b"PersistentClusterCulling") { WAVE_FAIL_STAGE.store(204, Ordering::Release); return None; }
    // Patch only the lightweight PersistentClusterCulling variant (a1cf-class: 7 atomicBinOp.i32 calls in 1.1.2.0).
    // Skipping the heavy variant (bde8-class: 12 calls) avoids the V16-style DEVICE_HUNG crash before menu.
    if count_occurrences(text, b"call i32 @dx.op.atomicBinOp.i32(") > 9 {
        WAVE_FAIL_STAGE.store(216, Ordering::Release);
        return None;
    }
    let properties_id = match last_numeric_metadata_reference(entry_rhs) { Some(v) => v, None => { WAVE_FAIL_STAGE.store(205, Ordering::Release); return None; } };
    let (_, _, properties_rhs) = match find_definition(text, properties_id) { Some(v) => v, None => { WAVE_FAIL_STAGE.store(206, Ordering::Release); return None; } };
    let property_marker = b"i32 11, !";
    if count_occurrences(properties_rhs, property_marker) != 1 { WAVE_FAIL_STAGE.store(207, Ordering::Release); return None; }
    let reference_start = match find_bytes(properties_rhs, property_marker) { Some(v) => v + property_marker.len() - 1, None => { WAVE_FAIL_STAGE.store(208, Ordering::Release); return None; } };
    let mut reference_end = reference_start + 1;
    if reference_end >= properties_rhs.len() || !properties_rhs[reference_end].is_ascii_digit() { WAVE_FAIL_STAGE.store(209, Ordering::Release); return None; }
    while reference_end < properties_rhs.len() && properties_rhs[reference_end].is_ascii_digit() { reference_end += 1; }
    let wave_metadata_id = &properties_rhs[reference_start..reference_end];
    let (_, _, wave_rhs) = match find_definition(text, wave_metadata_id) { Some(v) => v, None => { WAVE_FAIL_STAGE.store(210, Ordering::Release); return None; } };
    if trim_ascii(wave_rhs) != b"!{i32 32}" { WAVE_FAIL_STAGE.store(211, Ordering::Release); return None; }
    let value_marker = b"i32 32";
    if count_occurrences(wave_rhs, value_marker) != 1 { WAVE_FAIL_STAGE.store(212, Ordering::Release); return None; }
    let value_start = match find_bytes(wave_rhs, value_marker) { Some(v) => v + b"i32 ".len(), None => { WAVE_FAIL_STAGE.store(213, Ordering::Release); return None; } };
    let definition = match find_definition(text, wave_metadata_id) { Some(v) => v, None => { WAVE_FAIL_STAGE.store(214, Ordering::Release); return None; } };
    let rhs_start = definition.2.as_ptr() as usize - text.as_ptr() as usize;
    let absolute_start = rhs_start + value_start;
    let absolute_end = absolute_start + 2;
    match replace_span(source, length, destination, capacity, absolute_start, absolute_end, b"16") { Some(v) => Some(v), None => { WAVE_FAIL_STAGE.store(215, Ordering::Release); None } }
}

fn count_occurrences(text: &[u8], needle: &[u8]) -> usize {
    if needle.is_empty() || needle.len() > text.len() { return 0; }
    text.windows(needle.len()).filter(|part| *part == needle).count()
}

fn format_metadata_name(id: &[u8], output: &mut [u8; 24]) -> Option<usize> {
    if id.is_empty() || id.len() > 12 || !id.iter().all(|b| b.is_ascii_digit()) { return None; }
    output[0] = b'!';
    output[1..1 + id.len()].copy_from_slice(id);
    Some(1 + id.len())
}

struct ScratchBuffers {
    a: *mut c_void,
    b: *mut c_void,
}

impl Drop for ScratchBuffers {
    fn drop(&mut self) {
        unsafe {
            if !self.a.is_null() {
                let _ = VirtualFree(self.a, 0, 0x8000);
            }
            if !self.b.is_null() {
                let _ = VirtualFree(self.b, 0, 0x8000);
            }
        }
    }
}

const DXBC_MD5_K: [u32; 64] = [
    0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
    0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
    0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
    0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
    0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
    0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
    0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
    0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
];

const DXBC_MD5_S: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
    5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
    4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
    6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];

fn dxbc_md5_compress(state: &mut [u32; 4], block: &[u8; 64]) {
    let mut words = [0u32; 16];
    for (i, word) in words.iter_mut().enumerate() {
        let offset = i * 4;
        *word = u32::from_le_bytes([block[offset], block[offset + 1], block[offset + 2], block[offset + 3]]);
    }

    let (mut a, mut b, mut c, mut d) = (state[0], state[1], state[2], state[3]);
    for i in 0..64 {
        let (f, g) = if i < 16 {
            ((b & c) | (!b & d), i)
        } else if i < 32 {
            ((d & b) | (!d & c), (5 * i + 1) & 15)
        } else if i < 48 {
            (b ^ c ^ d, (3 * i + 5) & 15)
        } else {
            (c ^ (b | !d), (7 * i) & 15)
        };
        let rotated = a.wrapping_add(f).wrapping_add(DXBC_MD5_K[i]).wrapping_add(words[g]).rotate_left(DXBC_MD5_S[i]);
        let old_d = d;
        d = c;
        c = b;
        b = b.wrapping_add(rotated);
        a = old_d;
    }

    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
}

fn dxbc_container_checksum(container: &[u8]) -> Option<[u8; 16]> {
    if container.len() < 32 || container.get(0..4)? != b"DXBC" || container.len() > u32::MAX as usize {
        return None;
    }
    let declared_size = u32::from_le_bytes(container.get(24..28)?.try_into().ok()?);
    if declared_size as usize != container.len() {
        return None;
    }

    // DXBC hashes bytes after the header hash and uses its format-specific MD5 finalization.
    let data = &container[20..];
    let bit_length = (data.len() as u32).wrapping_mul(8);
    let trailing_length = (bit_length >> 2) | 1;
    let full_length = data.len() & !63;
    let mut state = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476];

    for chunk in data[..full_length].chunks_exact(64) {
        let block: &[u8; 64] = chunk.try_into().ok()?;
        dxbc_md5_compress(&mut state, block);
    }

    let tail = &data[full_length..];
    if tail.len() >= 56 {
        let mut block = [0u8; 64];
        block[..tail.len()].copy_from_slice(tail);
        block[tail.len()] = 0x80;
        dxbc_md5_compress(&mut state, &block);

        block = [0u8; 64];
        block[..4].copy_from_slice(&bit_length.to_le_bytes());
        block[60..64].copy_from_slice(&trailing_length.to_le_bytes());
        dxbc_md5_compress(&mut state, &block);
    } else {
        let mut block = [0u8; 64];
        block[..4].copy_from_slice(&bit_length.to_le_bytes());
        block[4..4 + tail.len()].copy_from_slice(tail);
        block[4 + tail.len()] = 0x80;
        block[60..64].copy_from_slice(&trailing_length.to_le_bytes());
        dxbc_md5_compress(&mut state, &block);
    }

    let mut digest = [0u8; 16];
    for (i, word) in state.iter().enumerate() {
        digest[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    Some(digest)
}


// V65: exact-hash runtime mode=4 rewrite for drawMaterialID, cached after one
// DXC assemble+validator pass. The transformed allocation is process-lifetime.
static DRAW_MATERIAL_ID_GUARD_STAGE: AtomicUsize = AtomicUsize::new(0);
static DRAW_MATERIAL_ID_MODE4_CACHE_STATE: AtomicUsize = AtomicUsize::new(0); // 0 empty, 1 building, 2 ready, 3 failed
static DRAW_MATERIAL_ID_MODE4_CACHE_POINTER: AtomicUsize = AtomicUsize::new(0);
static DRAW_MATERIAL_ID_MODE4_CACHE_LENGTH: AtomicUsize = AtomicUsize::new(0);
static DRAW_MATERIAL_ID_MODE4_CACHE_MODE: AtomicUsize = AtomicUsize::new(0);
static DRAW_MATERIAL_ID_MODE4_TRANSFORM_STAGE: AtomicUsize = AtomicUsize::new(0);
static DRAW_MATERIAL_ID_MODE4_LAST_HR: AtomicUsize = AtomicUsize::new(0);
static DRAW_MATERIAL_ID_RUNTIME_MODE: AtomicUsize = AtomicUsize::new(0);

pub fn set_draw_material_mode(mode: usize) {
    DRAW_MATERIAL_ID_RUNTIME_MODE.store(if mode == 2 || mode == 4 { mode } else { 0 }, Ordering::Release);
}
unsafe fn rewrite_draw_material_id_wave_loop_ir(
    source: *mut u8,
    length: usize,
    a: *mut u8,
    b: *mut u8,
    capacity: usize,
) -> Option<(*mut u8, usize)> {
    DRAW_MATERIAL_ID_GUARD_STAGE.store(200, Ordering::Release);
    let text = slice::from_raw_parts(source, length);
    if !contains(text, b"EntryFunctionName: drawMaterialID")
        || !contains(text, b"@dx.op.waveReadLaneFirst.i32")
        || !contains(text, b"@dx.op.waveActiveBallot")
        || !contains(text, b"  %148 = icmp slt i32 %147, 256")
        || !contains(text, b"  br i1 %227, label %234, label %207")
        || !contains(text, b"  %52 = extractvalue %dx.types.ResRet.i32 %51, 0")
        || !contains(text, b"%117 = phi i32 [ 32766, %61 ], [ 32766, %41 ], [ %79, %98 ], [ %115, %100 ]")
        || !contains(text, b"%118 = phi i32 [ 32766, %61 ], [ 32766, %41 ], [ %99, %98 ], [ %99, %100 ]")
        || contains(text, b"%v48_heap_index_invalid")
        || contains(text, b"%v50_heap_index_invalid")
    {
        DRAW_MATERIAL_ID_GUARD_STAGE.store(201, Ordering::Release);
        return None;
    }

    let mode = DRAW_MATERIAL_ID_RUNTIME_MODE.load(Ordering::Acquire);
    if mode != 2 && mode != 4 {
        DRAW_MATERIAL_ID_GUARD_STAGE.store(202, Ordering::Release);
        return None;
    }

    let first_length = match replace_once(
        source,
        length,
        a,
        capacity,
        b"  %148 = icmp slt i32 %147, 256",
        b"  %148 = icmp slt i32 %147, 32",
    ) {
        Some(value) => value,
        None => {
            DRAW_MATERIAL_ID_GUARD_STAGE.store(202, Ordering::Release);
            return None;
        }
    };

    let second_length = match replace_once(
        a,
        first_length,
        b,
        capacity,
        b"  br i1 %227, label %234, label %207",
        b"  %v50_draw_material_loop_limit = icmp uge i32 %212, 32\n  %v50_draw_material_loop_exit = or i1 %227, %v50_draw_material_loop_limit\n  br i1 %v50_draw_material_loop_exit, label %234, label %207",
    ) {
        Some(value) => value,
        None => {
            DRAW_MATERIAL_ID_GUARD_STAGE.store(203, Ordering::Release);
            return None;
        }
    };

    let heap_gate: &[u8] = if mode == 1 {
        b"  %52 = extractvalue %dx.types.ResRet.i32 %51, 0\n  br i1 false, label %v50_heap_valid, label %116\nv50_heap_valid:"
    } else {
        b"  %52 = extractvalue %dx.types.ResRet.i32 %51, 0\n  %v50_heap_index_invalid = icmp eq i32 %50, -1\n  br i1 %v50_heap_index_invalid, label %116, label %v50_heap_valid\nv50_heap_valid:"
    };

    let guard_length = match replace_once(
        b,
        second_length,
        a,
        capacity,
        b"  %52 = extractvalue %dx.types.ResRet.i32 %51, 0",
        heap_gate,
    ) {
        Some(value) => value,
        None => {
            DRAW_MATERIAL_ID_GUARD_STAGE.store(204, Ordering::Release);
            return None;
        }
    };

    let phi117_length = match replace_once(
        a,
        guard_length,
        b,
        capacity,
        b"%117 = phi i32 [ 32766, %61 ], [ 32766, %41 ], [ %79, %98 ], [ %115, %100 ]",
        b"%117 = phi i32 [ 32766, %61 ], [ 32766, %41 ], [ 32766, %v50_heap_valid ], [ %79, %98 ], [ %115, %100 ]",
    ) {
        Some(value) => value,
        None => {
            DRAW_MATERIAL_ID_GUARD_STAGE.store(205, Ordering::Release);
            return None;
        }
    };

    let phi118_length = match replace_once(
        b,
        phi117_length,
        a,
        capacity,
        b"%118 = phi i32 [ 32766, %61 ], [ 32766, %41 ], [ %99, %98 ], [ %99, %100 ]",
        b"%118 = phi i32 [ 32766, %61 ], [ 32766, %41 ], [ 32766, %v50_heap_valid ], [ %99, %98 ], [ %99, %100 ]",
    ) {
        Some(value) => value,
        None => {
            DRAW_MATERIAL_ID_GUARD_STAGE.store(206, Ordering::Release);
            return None;
        }
    };

    let mut output_pointer = a;
    let mut output_length = phi118_length;
    if mode == 2 {
        output_length = match replace_once(
            a,
            phi118_length,
            b,
            capacity,
            b"  br i1 %195, label %196, label %254",
            b"  br i1 false, label %196, label %254",
        ) {
            Some(value) => value,
            None => {
                DRAW_MATERIAL_ID_GUARD_STAGE.store(207, Ordering::Release);
                return None;
            }
        };
        output_pointer = b;
    } else if mode == 3 {
        output_length = match replace_once(
            a,
            phi118_length,
            b,
            capacity,
            b"  call void @dx.op.rawBufferStore.i32(i32 140, %dx.types.Handle %251, i32 %250, i32 undef, i32 %30, i32 undef, i32 undef, i32 undef, i8 1, i32 4)  ; RawBufferStore(uav,index,elementOffset,value0,value1,value2,value3,mask,alignment)",
            b"  ; V51 mode3: omit u1 append-list store only",
        ) {
            Some(value) => value,
            None => {
                DRAW_MATERIAL_ID_GUARD_STAGE.store(213, Ordering::Release);
                return None;
            }
        };
        output_length = match replace_once(
            b,
            output_length,
            a,
            capacity,
            b"declare void @dx.op.rawBufferStore.i32(i32, %dx.types.Handle, i32, i32, i32, i32, i32, i32, i8, i32) #1",
            b"; V51 mode3: omit unused rawBufferStore declaration",
        ) {
            Some(value) => value,
            None => {
                DRAW_MATERIAL_ID_GUARD_STAGE.store(217, Ordering::Release);
                return None;
            }
        };
        output_pointer = a;
    } else if mode == 4 {
        output_length = match replace_once(
            a,
            phi118_length,
            b,
            capacity,
            b"  call void @dx.op.textureStore.i32(i32 67, %dx.types.Handle %253, i32 %23, i32 %24, i32 undef, i32 %247, i32 %247, i32 %247, i32 %247, i8 15)  ; TextureStore(srv,coord0,coord1,coord2,value0,value1,value2,value3,mask)",
            b"  ; V51 mode4: omit u3 texture store only",
        ) {
            Some(value) => value,
            None => {
                DRAW_MATERIAL_ID_GUARD_STAGE.store(214, Ordering::Release);
                return None;
            }
        };
        output_length = match replace_once(
            b,
            output_length,
            a,
            capacity,
            b"declare void @dx.op.textureStore.i32(i32, %dx.types.Handle, i32, i32, i32, i32, i32, i32, i32, i8) #1",
            b"; V51 mode4: omit unused textureStore declaration",
        ) {
            Some(value) => value,
            None => {
                DRAW_MATERIAL_ID_GUARD_STAGE.store(218, Ordering::Release);
                return None;
            }
        };
        output_pointer = a;
    } else if mode == 5 {
        output_length = match replace_once(
            a,
            phi118_length,
            b,
            capacity,
            b"  call void @dx.op.textureStore.i32(i32 67, %dx.types.Handle %253, i32 %23, i32 %24, i32 undef, i32 %247, i32 %247, i32 %247, i32 %247, i8 15)  ; TextureStore(srv,coord0,coord1,coord2,value0,value1,value2,value3,mask)\n",
            b"  ; V52 moves the u3 write past the feedback block\n",
        ) {
            Some(value) => value,
            None => {
                DRAW_MATERIAL_ID_GUARD_STAGE.store(219, Ordering::Release);
                return None;
            }
        };
        output_length = match replace_once(
            b,
            output_length,
            a,
            capacity,
            b"  %255 = uitofp i32 %192 to float",
            b"  %v52_u3_index = phi i32 [ %247, %252 ], [ 0, %191 ]\n  %v52_u3_handle = call %dx.types.Handle @dx.op.annotateHandle(i32 216, %dx.types.Handle %3, %dx.types.ResourceProperties { i32 4098, i32 261 })  ; AnnotateHandle(res,props)  resource: RWTexture2D<U32>\n  br i1 %195, label %v52_write_u3, label %v52_after_u3\n\nv52_write_u3:\n  call void @dx.op.textureStore.i32(i32 67, %dx.types.Handle %v52_u3_handle, i32 %23, i32 %24, i32 undef, i32 %v52_u3_index, i32 %v52_u3_index, i32 %v52_u3_index, i32 %v52_u3_index, i8 15)  ; TextureStore(srv,coord0,coord1,coord2,value0,value1,value2,value3,mask)\n  br label %v52_after_u3\n\nv52_after_u3:\n  %255 = uitofp i32 %192 to float",
        ) {
            Some(value) => value,
            None => {
                DRAW_MATERIAL_ID_GUARD_STAGE.store(222, Ordering::Release);
                return None;
            }
        };
        output_length = match replace_once(
            a,
            output_length,
            b,
            capacity,
            b"%258 = phi float [ %256, %254 ], [ 1.000000e+00, %0 ], [ 0x3FEFFFC000000000, %36 ], [ 1.000000e+00, %39 ]",
            b"%258 = phi float [ %256, %v52_after_u3 ], [ 1.000000e+00, %0 ], [ 0x3FEFFFC000000000, %36 ], [ 1.000000e+00, %39 ]",
        ) {
            Some(value) => value,
            None => {
                DRAW_MATERIAL_ID_GUARD_STAGE.store(220, Ordering::Release);
                return None;
            }
        };
        output_pointer = b;
    }

    let output = slice::from_raw_parts(output_pointer, output_length);
    if !contains(output, b"  %148 = icmp slt i32 %147, 32")
        || !contains(output, b"icmp uge i32 %212, 32")
        || !contains(output, b"br i1 %v50_draw_material_loop_exit, label %234, label %207")
        || !contains(output, b"v50_heap_valid:")
        || !contains(output, b"[ 32766, %v50_heap_valid ]")
        || contains(output, b"br i1 %227, label %234, label %207")
    {
        DRAW_MATERIAL_ID_GUARD_STAGE.store(208, Ordering::Release);
        return None;
    }
    if mode == 1 && !contains(output, b"br i1 false, label %v50_heap_valid, label %116") {
        DRAW_MATERIAL_ID_GUARD_STAGE.store(209, Ordering::Release);
        return None;
    }
    if mode != 1 && !contains(output, b"icmp eq i32 %50, -1") {
        DRAW_MATERIAL_ID_GUARD_STAGE.store(210, Ordering::Release);
        return None;
    }
    if mode == 2 && !contains(output, b"br i1 false, label %196, label %254") {
        DRAW_MATERIAL_ID_GUARD_STAGE.store(211, Ordering::Release);
        return None;
    }
    if mode != 2 && !contains(output, b"br i1 %195, label %196, label %254") {
        DRAW_MATERIAL_ID_GUARD_STAGE.store(212, Ordering::Release);
        return None;
    }
    if mode == 3
        && (!contains(output, b"V51 mode3: omit u1 append-list store only")
            || contains(output, b"call void @dx.op.rawBufferStore.i32(i32 140, %dx.types.Handle %251")
            || contains(output, b"declare void @dx.op.rawBufferStore.i32(")
            || !contains(output, b"call void @dx.op.textureStore.i32(i32 67, %dx.types.Handle %253"))
    {
        DRAW_MATERIAL_ID_GUARD_STAGE.store(215, Ordering::Release);
        return None;
    }
    if mode == 4
        && (!contains(output, b"V51 mode4: omit u3 texture store only")
            || contains(output, b"call void @dx.op.textureStore.i32(i32 67, %dx.types.Handle %253")
            || contains(output, b"declare void @dx.op.textureStore.i32(")
            || !contains(output, b"call void @dx.op.rawBufferStore.i32(i32 140, %dx.types.Handle %251"))
    {
        DRAW_MATERIAL_ID_GUARD_STAGE.store(216, Ordering::Release);
        return None;
    }
    if mode == 5
        && (!contains(output, b"%v52_u3_index = phi i32 [ %247, %252 ], [ 0, %191 ]")
            || !contains(output, b"br i1 %195, label %v52_write_u3, label %v52_after_u3")
            || !contains(output, b"call void @dx.op.textureStore.i32(i32 67, %dx.types.Handle %v52_u3_handle, i32 %23, i32 %24, i32 undef, i32 %v52_u3_index")
            || !contains(output, b"call void @dx.op.rawBufferStore.i32(i32 140, %dx.types.Handle %251"))
    {
        DRAW_MATERIAL_ID_GUARD_STAGE.store(221, Ordering::Release);
        return None;
    }
    DRAW_MATERIAL_ID_GUARD_STAGE.store(206, Ordering::Release);
    Some((output_pointer, output_length))
}


unsafe fn transform_shader_with_rewriter(
    bytecode: *const u8,
    bytecode_length: usize,
    rewriter: unsafe fn(*mut u8, usize, *mut u8, *mut u8, usize) -> Option<(*mut u8, usize)>,
) -> Option<PatchedShader> {
    DRAW_MATERIAL_ID_MODE4_TRANSFORM_STAGE.store(100, Ordering::Release);
    if bytecode.is_null()
        || bytecode_length < 4
        || bytecode_length > 67_108_864
        || ptr::read_unaligned(bytecode as *const u32) != u32::from_le_bytes(*b"DXBC")
    {
        return None;
    }
    let context = DxcContext::new()?;

    // IDxcCompiler3::Disassemble, vtable slot 4.
    let disassemble = method::<Disassemble>(context.compiler.0, 4)?;
    let input = DxcBuffer {
        ptr: bytecode as *const c_void,
        size: bytecode_length,
        encoding: 0,
    };
    let mut disassembly_operation = ComPtr::null();
    if disassemble(
        context.compiler.0,
        &input,
        &IID_IDXC_RESULT,
        disassembly_operation.out(),
    ) < 0
        || disassembly_operation.0.is_null()
        || !operation_succeeded(disassembly_operation.0)
    {
        return None;
    }
    let disassembly_blob = result_blob(disassembly_operation.0)?;
    let (disassembly, mut text_length) = blob_data(disassembly_blob.0)?;
    while text_length > 0 && *disassembly.add(text_length - 1) == 0 {
        text_length -= 1;
    }
    if text_length == 0 || text_length > 4_194_304 {
        return None;
    }

    let scratch_capacity = text_length.checked_add(8192)?;
    let scratch = ScratchBuffers {
        a: VirtualAlloc(ptr::null_mut(), scratch_capacity, 0x3000, 0x04),
        b: VirtualAlloc(ptr::null_mut(), scratch_capacity, 0x3000, 0x04),
    };
    if scratch.a.is_null() || scratch.b.is_null() {
        return None;
    }
    ptr::copy_nonoverlapping(disassembly, scratch.a as *mut u8, text_length);
    let transformed = rewriter(
        scratch.a as *mut u8,
        text_length,
        scratch.b as *mut u8,
        scratch.a as *mut u8,
        scratch_capacity,
    );
    let (transformed_text, transformed_length) = transformed?;
    DRAW_MATERIAL_ID_MODE4_TRANSFORM_STAGE.store(20, Ordering::Release);

    let source_blob = create_text_blob(&context, transformed_text, transformed_length)?;
    DRAW_MATERIAL_ID_MODE4_TRANSFORM_STAGE.store(23, Ordering::Release);
    let candidate_blob = assemble(&context, source_blob.0)?;
    DRAW_MATERIAL_ID_MODE4_TRANSFORM_STAGE.store(24, Ordering::Release);
    drop(source_blob);
    let validate = method::<Validate>(context.validator.0, 3)?;
    let mut validation_operation = ComPtr::null();
    let validation_hr = validate(context.validator.0, candidate_blob.0, 0, validation_operation.out());
    if validation_hr < 0 {
        DRAW_MATERIAL_ID_MODE4_LAST_HR.store(validation_hr as u32 as usize, Ordering::Release);
        return None;
    }
    if validation_operation.0.is_null() || !operation_succeeded(validation_operation.0) {
        DRAW_MATERIAL_ID_MODE4_TRANSFORM_STAGE.store(31, Ordering::Release);
        return None;
    }
    DRAW_MATERIAL_ID_MODE4_TRANSFORM_STAGE.store(22, Ordering::Release);

    let (candidate, candidate_length) = blob_data(candidate_blob.0)?;
    let allocation = VirtualAlloc(ptr::null_mut(), candidate_length, 0x3000, 0x04);
    if allocation.is_null() {
        return None;
    }
    ptr::copy_nonoverlapping(candidate, allocation as *mut u8, candidate_length);
    let output = core::slice::from_raw_parts_mut(allocation as *mut u8, candidate_length);
    let checksum = match dxbc_container_checksum(output) {
        Some(value) => value,
        None => {
            let _ = VirtualFree(allocation, 0, 0x8000);
            return None;
        }
    };
    output[4..20].copy_from_slice(&checksum);
    Some(PatchedShader {
        allocation,
        length: candidate_length,
        owned: true,
    })
}

unsafe fn transform_draw_material_id_shader(bytecode: *const u8, bytecode_length: usize, mode: usize) -> Option<PatchedShader> {
    set_draw_material_mode(mode);
    DRAW_MATERIAL_ID_GUARD_STAGE.store(100, Ordering::Release);
    DRAW_MATERIAL_ID_MODE4_TRANSFORM_STAGE.store(100, Ordering::Release);
    DRAW_MATERIAL_ID_MODE4_LAST_HR.store(0x80004005u32 as usize, Ordering::Release);
    let result = transform_shader_with_rewriter(bytecode, bytecode_length, rewrite_draw_material_id_wave_loop_ir);
    if result.is_some() {
        DRAW_MATERIAL_ID_GUARD_STAGE.store(0, Ordering::Release);
        DRAW_MATERIAL_ID_MODE4_TRANSFORM_STAGE.store(0, Ordering::Release);
    }
    result
}

pub fn draw_material_id_failure_info() -> (usize, usize, u32) {
    (
        DRAW_MATERIAL_ID_MODE4_TRANSFORM_STAGE.load(Ordering::Acquire),
        DRAW_MATERIAL_ID_GUARD_STAGE.load(Ordering::Acquire),
        DRAW_MATERIAL_ID_MODE4_LAST_HR.load(Ordering::Acquire) as u32,
    )
}
pub unsafe fn draw_material_id_replacement(bytecode: *const c_void, bytecode_length: usize, mode: usize) -> Option<&'static [u8]> {
    if mode != 2 && mode != 4 { return None; }
    loop {
        match DRAW_MATERIAL_ID_MODE4_CACHE_STATE.load(Ordering::Acquire) {
            2 => {
                if DRAW_MATERIAL_ID_MODE4_CACHE_MODE.load(Ordering::Acquire) != mode { return None; }
                let pointer = DRAW_MATERIAL_ID_MODE4_CACHE_POINTER.load(Ordering::Acquire) as *const u8;
                let length = DRAW_MATERIAL_ID_MODE4_CACHE_LENGTH.load(Ordering::Acquire);
                if pointer.is_null() || length == 0 || (pointer as usize & 3) != 0 { return None; }
                return Some(slice::from_raw_parts(pointer, length));
            }
            3 => return None,
            1 => core::hint::spin_loop(),
            _ => {
                if DRAW_MATERIAL_ID_MODE4_CACHE_STATE.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire).is_ok() {
                    let generated = transform_draw_material_id_shader(bytecode as *const u8, bytecode_length, mode);
                    let Some(mut generated) = generated else {
                        DRAW_MATERIAL_ID_MODE4_CACHE_STATE.store(3, Ordering::Release);
                        return None;
                    };
                    let pointer = generated.bytecode() as usize;
                    let length = generated.length();
                    if pointer == 0 || length == 0 || (pointer & 3) != 0 {
                        DRAW_MATERIAL_ID_GUARD_STAGE.store(401, Ordering::Release);
                        DRAW_MATERIAL_ID_MODE4_CACHE_STATE.store(3, Ordering::Release);
                        return None;
                    }
                    DRAW_MATERIAL_ID_MODE4_CACHE_LENGTH.store(length, Ordering::Release);
                    DRAW_MATERIAL_ID_MODE4_CACHE_POINTER.store(pointer, Ordering::Release);
                    DRAW_MATERIAL_ID_MODE4_CACHE_MODE.store(mode, Ordering::Release);
                    generated.owned = false;
                    DRAW_MATERIAL_ID_MODE4_CACHE_STATE.store(2, Ordering::Release);
                    return Some(slice::from_raw_parts(pointer as *const u8, length));
                }
            }
        }
    }
}
unsafe fn transform_shader(bytecode: *const u8, bytecode_length: usize) -> Option<PatchedShader> {
    LAST_FAIL_STAGE.store(100, Ordering::Release);
    if bytecode.is_null()
        || bytecode_length < 4
        || bytecode_length > 67_108_864
        || ptr::read_unaligned(bytecode as *const u32) != u32::from_le_bytes(*b"DXBC")
    {
        return None;
    }
    let context = DxcContext::new()?;

    // IDxcCompiler3::Disassemble, vtable slot 4.
    let disassemble = method::<Disassemble>(context.compiler.0, 4)?;
    let input = DxcBuffer {
        ptr: bytecode as *const c_void,
        size: bytecode_length,
        encoding: 0,
    };
    let mut disassembly_operation = ComPtr::null();
    if disassemble(
        context.compiler.0,
        &input,
        &IID_IDXC_RESULT,
        disassembly_operation.out(),
    ) < 0
        || disassembly_operation.0.is_null()
        || !operation_succeeded(disassembly_operation.0)
    {
        return None;
    }
    let disassembly_blob = result_blob(disassembly_operation.0)?;
    let (disassembly, mut text_length) = blob_data(disassembly_blob.0)?;
    while text_length > 0 && *disassembly.add(text_length - 1) == 0 {
        text_length -= 1;
    }
    if text_length == 0 || text_length > 4_194_304 {
        return None;
    }

    let scratch_capacity = text_length.checked_add(8192)?;
    let scratch = ScratchBuffers {
        a: VirtualAlloc(ptr::null_mut(), scratch_capacity, 0x3000, 0x04),
        b: VirtualAlloc(ptr::null_mut(), scratch_capacity, 0x3000, 0x04),
    };
    if scratch.a.is_null() || scratch.b.is_null() {
        return None;
    }
    ptr::copy_nonoverlapping(disassembly, scratch.a as *mut u8, text_length);
    let transformed = rewrite_umax_ir(
        scratch.a as *mut u8,
        text_length,
        scratch.b as *mut u8,
        scratch.a as *mut u8,
        scratch_capacity,
    );
    let (transformed_text, transformed_length) = transformed?;
    LAST_FAIL_STAGE.store(20, Ordering::Release);

    let source_blob = create_text_blob(&context, transformed_text, transformed_length)?;
    let candidate_blob = assemble(&context, source_blob.0)?;
    LAST_FAIL_STAGE.store(21, Ordering::Release);
    drop(source_blob);
    let validate = method::<Validate>(context.validator.0, 3)?;
    let mut validation_operation = ComPtr::null();
    if validate(context.validator.0, candidate_blob.0, 0, validation_operation.out()) < 0
        || validation_operation.0.is_null()
        || !operation_succeeded(validation_operation.0)
    {
        return None;
    }
    LAST_FAIL_STAGE.store(22, Ordering::Release);

    let (candidate, candidate_length) = blob_data(candidate_blob.0)?;
    let allocation = VirtualAlloc(ptr::null_mut(), candidate_length, 0x3000, 0x04);
    if allocation.is_null() {
        return None;
    }
    ptr::copy_nonoverlapping(candidate, allocation as *mut u8, candidate_length);
    let output = core::slice::from_raw_parts_mut(allocation as *mut u8, candidate_length);
    let checksum = match dxbc_container_checksum(output) {
        Some(value) => value,
        None => {
            let _ = VirtualFree(allocation, 0, 0x8000);
            return None;
        }
    };
    output[4..20].copy_from_slice(&checksum);
    Some(PatchedShader {
        allocation,
        length: candidate_length,
        owned: true,
    })
}

unsafe fn transform_wave_shader(bytecode: *const u8, bytecode_length: usize) -> Option<PatchedShader> {
    WAVE_FAIL_STAGE.store(100, Ordering::Release);
    if bytecode.is_null()
        || bytecode_length < 4
        || bytecode_length > 67_108_864
        || ptr::read_unaligned(bytecode as *const u32) != u32::from_le_bytes(*b"DXBC")
    {
        WAVE_FAIL_STAGE.store(101, Ordering::Release);
        return None;
    }
    let context = DxcContext::new()?;
    let disassemble = method::<Disassemble>(context.compiler.0, 4)?;
    let input = DxcBuffer { ptr: bytecode as *const c_void, size: bytecode_length, encoding: 0 };
    let mut operation = ComPtr::null();
    if disassemble(context.compiler.0, &input, &IID_IDXC_RESULT, operation.out()) < 0
        || operation.0.is_null()
        || !operation_succeeded(operation.0)
    {
        WAVE_FAIL_STAGE.store(102, Ordering::Release);
        return None;
    }
    let source_blob = result_blob(operation.0)?;
    let (source_text, mut source_length) = blob_data(source_blob.0)?;
    while source_length > 0 && *source_text.add(source_length - 1) == 0 { source_length -= 1; }
    if source_length == 0 || source_length > 4_194_304 {
        WAVE_FAIL_STAGE.store(103, Ordering::Release);
        return None;
    }
    let capacity = source_length.checked_add(64)?;
    let transformed = VirtualAlloc(ptr::null_mut(), capacity, 0x3000, 0x04);
    if transformed.is_null() { return None; }
    WAVE_FAIL_STAGE.store(200, Ordering::Release);
    let transformed_length = match rewrite_wave_size_ir(
        source_text as *mut u8,
        source_length,
        transformed as *mut u8,
        capacity,
    ) {
        Some(value) => value,
        None => {
            let _ = VirtualFree(transformed, 0, 0x8000);
            return None;
        }
    };
    WAVE_FAIL_STAGE.store(105, Ordering::Release);
    let ir_blob = match create_text_blob(&context, transformed as *const u8, transformed_length) {
        Some(value) => value,
        None => {
            let _ = VirtualFree(transformed, 0, 0x8000);
            return None;
        }
    };
    let candidate = match assemble(&context, ir_blob.0) {
        Some(value) => value,
        None => {
            WAVE_FAIL_STAGE.store(106, Ordering::Release);
            let _ = VirtualFree(transformed, 0, 0x8000);
            return None;
        }
    };
    let _ = VirtualFree(transformed, 0, 0x8000);
    drop(ir_blob);
    WAVE_FAIL_STAGE.store(107, Ordering::Release);
    let validate = method::<Validate>(context.validator.0, 3)?;
    let mut validation = ComPtr::null();
    if validate(context.validator.0, candidate.0, 0, validation.out()) < 0
        || validation.0.is_null()
        || !operation_succeeded(validation.0)
    {
        WAVE_FAIL_STAGE.store(108, Ordering::Release);
        return None;
    }

    // Confirm the assembled container advertises the requested wave width,
    // rather than trusting only the text edit or validator success.
    let (candidate_bytes, candidate_length) = blob_data(candidate.0)?;
    let candidate_buffer = DxcBuffer {
        ptr: candidate_bytes as *const c_void,
        size: candidate_length,
        encoding: 0,
    };
    let mut verify_operation = ComPtr::null();
    if disassemble(
        context.compiler.0,
        &candidate_buffer,
        &IID_IDXC_RESULT,
        verify_operation.out(),
    ) < 0
        || verify_operation.0.is_null()
        || !operation_succeeded(verify_operation.0)
    {
        WAVE_FAIL_STAGE.store(109, Ordering::Release);
        return None;
    }
    let verify_blob = result_blob(verify_operation.0)?;
    let (verify_text, verify_length) = blob_data(verify_blob.0)?;
    let verify_slice = slice::from_raw_parts(verify_text, verify_length);
    if !contains(verify_slice, b"WaveSize=16") {
        WAVE_FAIL_STAGE.store(110, Ordering::Release);
        return None;
    }

    let allocation = VirtualAlloc(ptr::null_mut(), candidate_length, 0x3000, 0x04);
    if allocation.is_null() { return None; }
    ptr::copy_nonoverlapping(candidate_bytes, allocation as *mut u8, candidate_length);
    let output = core::slice::from_raw_parts_mut(allocation as *mut u8, candidate_length);
    let checksum = match dxbc_container_checksum(output) {
        Some(value) => value,
        None => {
            let _ = VirtualFree(allocation, 0, 0x8000);
            return None;
        }
    };
    output[4..20].copy_from_slice(&checksum);
    Some(PatchedShader { allocation, length: candidate_length, owned: true })
}

// Development-only export. The test export definition exposes this so the in-DLL DXC
// path can be exercised against the reconstructed original container offline.
#[no_mangle]
pub unsafe extern "system" fn TransformUmaxTest(
    input: *const c_void,
    input_length: usize,
    output: *mut c_void,
    output_capacity: usize,
    output_length: *mut usize,
) -> HResult {
    if input.is_null() || output.is_null() || output_length.is_null() {
        return 0x80070057u32 as i32;
    }
    let patched = match transform_shader(input as *const u8, input_length) {
        Some(value) => value,
        None => return (0x80004000u32 | LAST_FAIL_STAGE.load(Ordering::Acquire) as u32) as i32,
    };
    if output_capacity < patched.length {
        *output_length = patched.length;
        return 0x8007007au32 as i32;
    }
    ptr::copy_nonoverlapping(patched.allocation as *const u8, output as *mut u8, patched.length);
    *output_length = patched.length;
    0
}

#[no_mangle]
pub unsafe extern "system" fn RewriteUmaxTextTest(
    input: *const c_void,
    input_length: usize,
    output: *mut c_void,
    output_capacity: usize,
    output_length: *mut usize,
) -> HResult {
    if input.is_null() || output.is_null() || output_length.is_null() || input_length == 0 || input_length > 4_194_304 {
        return 0x80070057u32 as i32;
    }
    let capacity = input_length.checked_add(8192).unwrap_or(0);
    if capacity == 0 { return 0x80070057u32 as i32; }
    let a = VirtualAlloc(ptr::null_mut(), capacity, 0x3000, 0x04);
    let b = VirtualAlloc(ptr::null_mut(), capacity, 0x3000, 0x04);
    if a.is_null() || b.is_null() {
        if !a.is_null() { let _ = VirtualFree(a, 0, 0x8000); }
        if !b.is_null() { let _ = VirtualFree(b, 0, 0x8000); }
        return 0x8007000eu32 as i32;
    }
    ptr::copy_nonoverlapping(input as *const u8, a as *mut u8, input_length);
    let result = rewrite_umax_ir(a as *mut u8, input_length, a as *mut u8, b as *mut u8, capacity);
    let status = match result {
        Some((bytes, length)) if output_capacity >= length => {
            ptr::copy_nonoverlapping(bytes, output as *mut u8, length);
            *output_length = length;
            0
        }
        Some((_, length)) => { *output_length = length; 0x8007007au32 as i32 }
        None => (0x80004000u32 | LAST_FAIL_STAGE.load(Ordering::Acquire) as u32) as i32,
    };
    let _ = VirtualFree(a, 0, 0x8000);
    let _ = VirtualFree(b, 0, 0x8000);
    status
}

#[no_mangle]
pub unsafe extern "system" fn CompilePixelTest(
    output: *mut c_void,
    output_capacity: usize,
    output_length: *mut usize,
) -> HResult {
    if output.is_null() || output_length.is_null() {
        return 0x80070057u32 as i32;
    }
    let replacement = match rov_pixel_replacement() {
        Some(value) => value,
        None => return (0x80004000u32 | PIXEL_FAIL_STAGE.load(Ordering::Acquire) as u32) as i32,
    };
    if output_capacity < replacement.len() {
        *output_length = replacement.len();
        return 0x8007007au32 as i32;
    }
    ptr::copy_nonoverlapping(
        replacement.as_ptr(),
        output as *mut u8,
        replacement.len(),
    );
    *output_length = replacement.len();
    0
}

#[no_mangle]
pub unsafe extern "system" fn RewriteWaveSizeTest(
    input: *const c_void,
    input_length: usize,
    output: *mut c_void,
    output_capacity: usize,
    output_length: *mut usize,
) -> HResult {
    if input.is_null() || output.is_null() || output_length.is_null() {
        return 0x80070057u32 as i32;
    }
    let patched = match transform_wave_shader(input as *const u8, input_length) {
        Some(value) => value,
        None => return (0x80004000u32 | WAVE_FAIL_STAGE.load(Ordering::Acquire) as u32) as i32,
    };
    if output_capacity < patched.length {
        *output_length = patched.length;
        return 0x8007007au32 as i32;
    }
    ptr::copy_nonoverlapping(patched.allocation as *const u8, output as *mut u8, patched.length);
    *output_length = patched.length;
    0
}
