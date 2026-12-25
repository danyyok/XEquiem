#![no_std]
#![allow(non_snake_case)]
#![allow(dead_code)]

use core::ffi::c_void;
use core::arch::global_asm;
use core::panic::PanicInfo;
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

global_asm!(r#"
    .text
    .macro FORWARD_STUB name, index
    .globl \name
\name:
    sub rsp, 0x98
    mov [rsp + 0x20], rcx
    mov [rsp + 0x28], rdx
    mov [rsp + 0x30], r8
    mov [rsp + 0x38], r9
    movdqu xmmword ptr [rsp + 0x40], xmm0
    movdqu xmmword ptr [rsp + 0x50], xmm1
    movdqu xmmword ptr [rsp + 0x60], xmm2
    movdqu xmmword ptr [rsp + 0x70], xmm3
    mov [rsp + 0x80], rax
    mov ecx, \index
    call ResolveRealD3D12Export
    mov r11, rax
    movdqu xmm0, xmmword ptr [rsp + 0x40]
    movdqu xmm1, xmmword ptr [rsp + 0x50]
    movdqu xmm2, xmmword ptr [rsp + 0x60]
    movdqu xmm3, xmmword ptr [rsp + 0x70]
    mov rcx, [rsp + 0x20]
    mov rdx, [rsp + 0x28]
    mov r8, [rsp + 0x30]
    mov r9, [rsp + 0x38]
    mov rax, [rsp + 0x80]
    add rsp, 0x98
    jmp r11
    .endm
    FORWARD_STUB Forward_GetBehaviorValue, 0
    FORWARD_STUB Forward_D3D12GetDebugInterface, 1
    FORWARD_STUB Forward_SetAppCompatStringPointer, 2
    FORWARD_STUB Forward_D3D12CoreCreateLayeredDevice, 3
    FORWARD_STUB Forward_D3D12CoreGetLayeredDeviceSize, 4
    FORWARD_STUB Forward_D3D12CoreRegisterLayers, 5
    FORWARD_STUB Forward_D3D12CreateRootSignatureDeserializer, 6
    FORWARD_STUB Forward_D3D12CreateVersionedRootSignatureDeserializer, 7
    FORWARD_STUB Forward_D3D12DeviceRemovedExtendedData, 8
    FORWARD_STUB Forward_D3D12EnableExperimentalFeatures, 9
    FORWARD_STUB Forward_D3D12PIXEventsReplaceBlock, 10
    FORWARD_STUB Forward_D3D12PIXGetThreadInfo, 11
    FORWARD_STUB Forward_D3D12PIXNotifyWakeFromFenceSignal, 12
    FORWARD_STUB Forward_D3D12PIXReportCounter, 13
"#);

#[path = "runtime/dxil_transform.rs"]
mod runtime_transform;
#[path = "runtime/nop_matcher.rs"]
mod nop_matcher;
#[path = "runtime/release_config.rs"]
mod release_config;
#[path = "runtime/release_nop.rs"]
mod release_nop;

// Apply the runtime transformations on the fly by shader structure/metadata.
// Other shaders pass through unchanged.

const NOP_COMPUTE_DXIL: &[u8] = include_bytes!("candidates/nop_compute.dxil");
const NOP_PIXEL_DXIL: &[u8] = include_bytes!("candidates/nop_pixel.dxil");

fn compute_nop_bytecode() -> ShaderBytecode {
    ShaderBytecode { pShaderBytecode: NOP_COMPUTE_DXIL.as_ptr() as *const c_void, BytecodeLength: NOP_COMPUTE_DXIL.len() }
}

// Keep the original V25 transform module call surface while sharing the exact
// SHA-256 implementation with the offline matcher verification harness.
fn sha256(input: &[u8]) -> [u8; 32] {
    nop_matcher::sha256(input)
}

fn dynamic_compute_route_kind(kind: u8, caller: u8) -> &'static [u8] {
    match (caller, kind == 2) {
        (0, false) => b"CPS-dynamic-umax32",
        (0, true) => b"CPS-dynamic-wave16",
        (1, false) => b"LoadCPS-dynamic-umax32",
        (1, true) => b"LoadCPS-dynamic-wave16",
        (2, false) => b"StreamCPS-dynamic-umax32",
        (2, true) => b"StreamCPS-dynamic-wave16",
        (3, false) => b"LoadStreamCPS-dynamic-umax32",
        (3, true) => b"LoadStreamCPS-dynamic-wave16",
        _ => b"CPS-dynamic",
    }
}

type HResult = i32;
type Handle = *mut c_void;

#[repr(C)]
pub struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[derive(Copy, Clone)]
#[repr(C)]
struct ShaderBytecode {
    pShaderBytecode: *const c_void,
    BytecodeLength: usize,
}

#[repr(C)]
struct ComputePipelineStateDesc {
    pRootSignature: *mut c_void,
    CS: ShaderBytecode,
    NodeMask: u32,
    pCachedBlob: *const c_void,
    CachedBlobSize: usize,
    Flags: u32,
}

// The graphics PSO puts its shader bytecodes first, after the root signature.
// Only this prefix is needed to read the pixel shader field safely.
#[repr(C)]
struct GraphicsPipelineStateDescHead {
    pRootSignature: *mut c_void,
    VS: ShaderBytecode,
    PS: ShaderBytecode,
}

#[repr(C)]
struct PipelineStateStreamDesc {
    SizeInBytes: usize,
    pPipelineStateSubobjectStream: *const c_void,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct CachedPipelineState {
    pCachedBlob: *const c_void,
    CachedBlobSizeInBytes: usize,
}

type RealD3D12CreateDevice = unsafe extern "system" fn(
    *mut c_void,
    u32,
    *const Guid,
    *mut *mut c_void,
) -> HResult;
type RealD3D12GetInterface = unsafe extern "system" fn(
    *const Guid,
    *const Guid,
    *mut *mut c_void,
) -> HResult;
type RealD3D12SerializeRootSignature = unsafe extern "system" fn(
    *const c_void,
    u32,
    *mut *mut c_void,
    *mut *mut c_void,
) -> HResult;
type RealD3D12SerializeVersionedRootSignature = unsafe extern "system" fn(
    *const c_void,
    *mut *mut c_void,
    *mut *mut c_void,
) -> HResult;
type RealFactoryCreateDevice = unsafe extern "system" fn(
    *mut c_void,
    *mut c_void,
    u32,
    *const Guid,
    *mut *mut c_void,
) -> HResult;
type RealCreateComputePipelineState = unsafe extern "system" fn(
    *mut c_void,
    *const ComputePipelineStateDesc,
    *const Guid,
    *mut *mut c_void,
) -> HResult;
type RealCreateGraphicsPipelineState = unsafe extern "system" fn(
    *mut c_void,
    *const GraphicsPipelineStateDescHead,
    *const Guid,
    *mut *mut c_void,
) -> HResult;
type RealCreatePipelineState = unsafe extern "system" fn(
    *mut c_void,
    *const PipelineStateStreamDesc,
    *const Guid,
    *mut *mut c_void,
) -> HResult;
type RealQueryInterface = unsafe extern "system" fn(
    *mut c_void,
    *const Guid,
    *mut *mut c_void,
) -> HResult;
type RealCheckFeatureSupport = unsafe extern "system" fn(
    *mut c_void,
    u32,
    *mut c_void,
    u32,
) -> HResult;
type RealRelease = unsafe extern "system" fn(*mut c_void) -> u32;
type RealCreatePipelineLibrary = unsafe extern "system" fn(
    *mut c_void,
    *const c_void,
    usize,
    *const Guid,
    *mut *mut c_void,
) -> HResult;
type RealLoadGraphicsPipeline = unsafe extern "system" fn(
    *mut c_void,
    *const u16,
    *const GraphicsPipelineStateDescHead,
    *const Guid,
    *mut *mut c_void,
) -> HResult;
type RealLoadComputePipeline = unsafe extern "system" fn(
    *mut c_void,
    *const u16,
    *const ComputePipelineStateDesc,
    *const Guid,
    *mut *mut c_void,
) -> HResult;
type RealLoadPipeline = unsafe extern "system" fn(
    *mut c_void,
    *const u16,
    *const PipelineStateStreamDesc,
    *const Guid,
    *mut *mut c_void,
) -> HResult;

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryA(name: *const u8) -> Handle;
    fn GetSystemDirectoryA(buffer: *mut u8, size: u32) -> u32;
    fn GetProcAddress(module: Handle, name: *const u8) -> *const c_void;
    fn GetModuleHandleExA(flags: u32, address: *const u8, module: *mut Handle) -> i32;
    fn GetModuleFileNameA(module: Handle, path: *mut u8, size: u32) -> u32;
    fn VirtualAlloc(address: *mut c_void, size: usize, allocation_type: u32, protect: u32) -> *mut c_void;
    fn VirtualFree(address: *mut c_void, size: usize, free_type: u32) -> i32;
    fn VirtualProtect(address: *mut c_void, size: usize, protect: u32, old: *mut u32) -> i32;
    fn CreateFileA(
        path: *const u8,
        access: u32,
        share: u32,
        security: *mut c_void,
        creation: u32,
        flags: u32,
        template: Handle,
    ) -> Handle;
    fn WriteFile(
        file: Handle,
        buffer: *const c_void,
        bytes: u32,
        written: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
    fn ReadFile(
        file: Handle,
        buffer: *mut c_void,
        bytes: u32,
        read: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
    fn CloseHandle(file: Handle) -> i32;
    fn FreeLibrary(module: Handle) -> i32;
}

static SYSTEM_MODULE: AtomicUsize = AtomicUsize::new(0);
static SYSTEM_INIT_STATE: AtomicUsize = AtomicUsize::new(0);
#[no_mangle]
static mut REAL_EXPORTS: [usize; 14] = [0; 14];
static ORIGINAL_FACTORY_CREATE_DEVICE: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_CHECK_FEATURE_SUPPORT: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_CPS: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_GPS: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_CREATE_PIPELINE_LIBRARY: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_LOAD_GRAPHICS_PIPELINE: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_LOAD_COMPUTE_PIPELINE: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_CREATE_PIPELINE_STATE: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_LOAD_PIPELINE: AtomicUsize = AtomicUsize::new(0);
static V64_CONFIG_STATE: AtomicUsize = AtomicUsize::new(0);
static V64_NOP_CS_STATE: AtomicUsize = AtomicUsize::new(0);
static V64_NOP_PS_STATE: AtomicUsize = AtomicUsize::new(0);
static V64_NOP_CS_COUNT: AtomicUsize = AtomicUsize::new(0);
static V64_NOP_PS_COUNT: AtomicUsize = AtomicUsize::new(0);
static RELEASE_NOP_CS_BUILTIN_COUNT: AtomicUsize = AtomicUsize::new(0);
static RELEASE_NOP_PS_BUILTIN_COUNT: AtomicUsize = AtomicUsize::new(0);
static RELEASE_DRAW_MAT_MODE: AtomicUsize = AtomicUsize::new(2);
static RELEASE_USE_BUILTIN_NOP: AtomicBool = AtomicBool::new(true);
static RELEASE_LOG_ENABLED: AtomicBool = AtomicBool::new(false);
const RELEASE_NOP_HIT_WORDS: usize = (release_nop::MAX_COMBINED_NOP_HASHES + 63) / 64;
static RELEASE_NOP_CS_HIT_MASKS: [AtomicU64; RELEASE_NOP_HIT_WORDS] = [const { AtomicU64::new(0) }; RELEASE_NOP_HIT_WORDS];
static RELEASE_NOP_PS_HIT_MASKS: [AtomicU64; RELEASE_NOP_HIT_WORDS] = [const { AtomicU64::new(0) }; RELEASE_NOP_HIT_WORDS];
static SEEN_LOCK: AtomicBool = AtomicBool::new(false);
static PIPELINE_STREAM_CALL_REPORTED: AtomicBool = AtomicBool::new(false);
static PIPELINE_LIBRARY_STREAM_CALL_REPORTED: AtomicBool = AtomicBool::new(false);
static PIXEL_GPS_PATCH_LOGGED: AtomicBool = AtomicBool::new(false);
static PIXEL_LOAD_GPS_PATCH_LOGGED: AtomicBool = AtomicBool::new(false);
static PIXEL_STREAM_PATCH_LOGGED: AtomicBool = AtomicBool::new(false);
static PIXEL_LOAD_STREAM_PATCH_LOGGED: AtomicBool = AtomicBool::new(false);
static DRAW_MATERIAL_ID_LOAD_PIPELINE_LOGGED: AtomicBool = AtomicBool::new(false);
static DRAW_MATERIAL_ID_CREATE_PIPELINE_LOGGED: AtomicBool = AtomicBool::new(false);
static DRAW_MATERIAL_ID_RUNTIME_RESULT_LOGGED: AtomicBool = AtomicBool::new(false);
// Keep separate budgets so a flood of unique compute shaders cannot suppress
// the pixel shader bytecode needed to diagnose the missing surfaces.
static mut SEEN_HASHES: [[[u8; 32]; 2048]; 2] = [[[0; 32]; 2048]; 2];
static SEEN_COUNTS: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
const INVALID_HANDLE: usize = usize::MAX;
const GENERIC_READ: u32 = 0x80000000;
const GENERIC_WRITE: u32 = 0x40000000;
const FILE_APPEND_DATA: u32 = 0x00000004;
const FILE_SHARE_READ_WRITE: u32 = 0x00000003;
const CREATE_NEW: u32 = 1;
const CREATE_ALWAYS: u32 = 2;
const OPEN_ALWAYS: u32 = 4;
const OPEN_EXISTING: u32 = 3;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
const PAGE_EXECUTE_READWRITE: u32 = 0x40;
const MEM_COMMIT_RESERVE: u32 = 0x3000;
const MEM_RELEASE: u32 = 0x8000;
const PAGE_READWRITE: u32 = 0x04;
const V64_CONFIG_BUFFER_SIZE: usize = 4096;
const V64_LIST_FILE_CAPACITY: usize = 65_536;
const DRAW_MATERIAL_ID_SHA256: [u8; 32] = [
    0x35,0xf2,0xeb,0x3a,0x09,0x72,0xb2,0x6e,0x42,0xc1,0x06,0xb9,0x15,0x26,0x2a,0x34,
    0x4e,0x1c,0x68,0xca,0x06,0xcf,0xb2,0x60,0x68,0xe1,0x91,0x3d,0xe9,0x71,0x3c,0x33,
];
static mut V64_CONFIG_BUFFER: [u8; V64_CONFIG_BUFFER_SIZE] = [0; V64_CONFIG_BUFFER_SIZE];
static mut V64_NOP_CS_FILE: [u8; 260] = [0; 260];
static mut V64_NOP_PS_FILE: [u8; 260] = [0; 260];
static mut V64_NOP_CS_HASHES: [[u8; 32]; release_nop::MAX_COMBINED_NOP_HASHES] =
    [[0; 32]; release_nop::MAX_COMBINED_NOP_HASHES];
static mut V64_NOP_PS_HASHES: [[u8; 32]; release_nop::MAX_COMBINED_NOP_HASHES] =
    [[0; 32]; release_nop::MAX_COMBINED_NOP_HASHES];
static mut RELEASE_NOP_EXTERNAL_SCRATCH: [[u8; 32]; nop_matcher::MAX_EXTERNAL_NOP_HASHES] =
    [[0; 32]; nop_matcher::MAX_EXTERNAL_NOP_HASHES];
static mut V64_NOP_CS_PATH_LEN: usize = 0;
static mut V64_NOP_PS_PATH_LEN: usize = 0;
const IID_ID3D12_DEVICE2: Guid = Guid {
    data1: 0x30baa41e,
    data2: 0xb15b,
    data3: 0x475c,
    data4: [0xa0, 0xbb, 0x1a, 0xf5, 0xc5, 0xb6, 0x43, 0x28],
};
const IID_ID3D12_DEVICE1: Guid = Guid {
    data1: 0x77acce80,
    data2: 0x638e,
    data3: 0x4e65,
    data4: [0x88, 0x95, 0xc1, 0xf2, 0x33, 0x86, 0x86, 0x3e],
};
const IID_ID3D12_PIPELINE_LIBRARY1: Guid = Guid {
    data1: 0x80eabf42,
    data2: 0x2568,
    data3: 0x4e5e,
    data4: [0xbd, 0x82, 0xc3, 0x7f, 0x86, 0x96, 0x1d, 0xc3],
};

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

// The freestanding MSVC build has no CRT. These small C-runtime primitives
// satisfy the compiler-generated calls without pulling in the full CRT.
#[no_mangle]
pub unsafe extern "C" fn memset(dst: *mut c_void, value: i32, count: usize) -> *mut c_void {
    let bytes = dst as *mut u8;
    for i in 0..count {
        ptr::write_volatile(bytes.add(i), value as u8);
    }
    dst
}

#[no_mangle]
pub unsafe extern "C" fn memcpy(dst: *mut c_void, src: *const c_void, count: usize) -> *mut c_void {
    let destination = dst as *mut u8;
    let source = src as *const u8;
    for i in 0..count {
        ptr::write_volatile(destination.add(i), ptr::read_volatile(source.add(i)));
    }
    dst
}

#[no_mangle]
#[inline(never)]
pub unsafe extern "C" fn memcmp(left: *const c_void, right: *const c_void, count: usize) -> i32 {
    let left = left as *const u8;
    let right = right as *const u8;
    for index in 0..count {
        let a = ptr::read_volatile(left.add(index));
        let b = ptr::read_volatile(right.add(index));
        if a != b {
            return a as i32 - b as i32;
        }
    }
    0
}

#[export_name = "_RNvNtCs5tl1yFn7Ubu_4core9panicking18panic_bounds_check"]
unsafe extern "C" fn bounds_check_failed(_index: usize, _length: usize, _location: *const c_void) -> ! {
    loop { core::hint::spin_loop(); }
}

#[export_name = "_RNvNvNtCs5tl1yFn7Ubu_4core5slice20copy_from_slice_impl17len_mismatch_fail"]
unsafe extern "C" fn slice_length_mismatch() -> ! {
    loop { core::hint::spin_loop(); }
}

#[export_name = "_RNvNtNtCs5tl1yFn7Ubu_4core5slice5index16slice_index_fail"]
unsafe extern "C" fn slice_index_failed() -> ! {
    loop { core::hint::spin_loop(); }
}

fn path_for(filename: &[u8], out: &mut [u8; 520]) -> bool {
    unsafe {
        let mut module = ptr::null_mut();
        if GetModuleHandleExA(0x00000006, path_for as *const () as *const u8, &mut module) == 0 {
            return false;
        }
        let n = GetModuleFileNameA(module, out.as_mut_ptr(), 500);
        if n == 0 || n >= 500 {
            return false;
        }
        let mut end = n as usize;
        while end > 0 && out[end - 1] != b'\\' && out[end - 1] != b'/' {
            end -= 1;
        }
        if end == 0 || end + filename.len() + 1 > out.len() {
            return false;
        }
        for (i, byte) in filename.iter().enumerate() {
            out[end + i] = *byte;
        }
        out[end + filename.len()] = 0;
        true
    }
}

pub(crate) unsafe fn load_dxc_runtime() -> Handle {
    let mut path = [0u8; 520];
    if !path_for(b"dxcompiler.dll", &mut path) {
        return ptr::null_mut();
    }
    LoadLibraryA(path.as_ptr())
}

unsafe fn write_all(file: Handle, bytes: *const u8, length: usize) -> bool {
    let mut offset = 0usize;
    while offset < length {
        let remaining = length - offset;
        let chunk = if remaining > 1_048_576 { 1_048_576 } else { remaining } as u32;
        let mut written = 0u32;
        if WriteFile(
            file,
            bytes.add(offset) as *const c_void,
            chunk,
            &mut written,
            ptr::null_mut(),
        ) == 0
            || written == 0
        {
            return false;
        }
        offset += written as usize;
    }
    true
}

unsafe fn open_relative_file(name: &[u8], access: u32, creation: u32) -> Handle {
    let mut path = [0u8; 520];
    if !path_for(name, &mut path) {
        return INVALID_HANDLE as Handle;
    }
    CreateFileA(
        path.as_ptr(),
        access,
        FILE_SHARE_READ_WRITE,
        ptr::null_mut(),
        creation,
        FILE_ATTRIBUTE_NORMAL,
        ptr::null_mut(),
    )
}

unsafe fn reset_log_file() {
    let file = open_relative_file(b"d3d12_proxy.log", GENERIC_WRITE, CREATE_ALWAYS);
    if !file.is_null() && file as usize != INVALID_HANDLE {
        let _ = CloseHandle(file);
    }
}

unsafe fn read_nop_file(path: *const u8, path_len: usize) -> (*mut u8, usize) {
    if path_len == 0 || path_len >= 260 {
        return (ptr::null_mut(), 0);
    }
    let file = open_relative_file(core::slice::from_raw_parts(path, path_len), GENERIC_READ, OPEN_EXISTING);
    if file.is_null() || file as usize == INVALID_HANDLE {
        return (ptr::null_mut(), 0);
    }
    let buffer = VirtualAlloc(ptr::null_mut(), V64_LIST_FILE_CAPACITY, MEM_COMMIT_RESERVE, PAGE_READWRITE) as *mut u8;
    if buffer.is_null() {
        let _ = CloseHandle(file);
        return (ptr::null_mut(), 0);
    }
    let mut read = 0u32;
    let ok = ReadFile(file, buffer as *mut c_void, V64_LIST_FILE_CAPACITY as u32, &mut read, ptr::null_mut()) != 0;
    let _ = CloseHandle(file);
    if !ok {
        let _ = VirtualFree(buffer as *mut c_void, 0, MEM_RELEASE);
        return (ptr::null_mut(), 0);
    }
    (buffer, (read as usize).min(V64_LIST_FILE_CAPACITY))
}

unsafe fn load_release_nop_list(
    path: *const u8,
    path_len: usize,
    use_builtin: bool,
    builtins: &[[u8; 32]],
    output: *mut [[u8; 32]; release_nop::MAX_COMBINED_NOP_HASHES],
) -> (usize, usize, usize) {
    let (allocation, length) = read_nop_file(path, path_len);
    let bytes = if allocation.is_null() {
        &[][..]
    } else {
        core::slice::from_raw_parts(allocation, length)
    };
    let result = release_nop::merge_list(
        bytes,
        use_builtin,
        builtins,
        &mut *ptr::addr_of_mut!(RELEASE_NOP_EXTERNAL_SCRATCH),
        &mut *output,
    );
    if !allocation.is_null() {
        let _ = VirtualFree(allocation as *mut c_void, 0, MEM_RELEASE);
    }
    result
}

unsafe fn load_release_config_once() -> (usize, bool, usize, usize, usize, usize, bool) {
    let mut config = nop_matcher::ConfigValues::defaults();
    let mut options = release_config::Options::defaults();
    let file = open_relative_file(b"xequiem.ini", GENERIC_READ, OPEN_EXISTING);
    if !file.is_null() && file as usize != INVALID_HANDLE {
        let buffer = ptr::addr_of_mut!(V64_CONFIG_BUFFER).cast::<u8>();
        let mut read = 0u32;
        let ok = ReadFile(
            file,
            buffer as *mut c_void,
            V64_CONFIG_BUFFER_SIZE as u32,
            &mut read,
            ptr::null_mut(),
        ) != 0;
        let _ = CloseHandle(file);
        if ok && read != 0 {
            let bytes = core::slice::from_raw_parts(buffer, (read as usize).min(V64_CONFIG_BUFFER_SIZE));
            nop_matcher::parse_config_bytes(bytes, &mut config);
            options = release_config::parse(bytes);
        }
    }
    ptr::copy_nonoverlapping(config.cs_path.as_ptr(), ptr::addr_of_mut!(V64_NOP_CS_FILE).cast::<u8>(), 260);
    ptr::copy_nonoverlapping(config.ps_path.as_ptr(), ptr::addr_of_mut!(V64_NOP_PS_FILE).cast::<u8>(), 260);
    V64_NOP_CS_PATH_LEN = config.cs_len;
    V64_NOP_PS_PATH_LEN = config.ps_len;
    RELEASE_DRAW_MAT_MODE.store(options.draw_mat_mode, Ordering::Release);
    RELEASE_USE_BUILTIN_NOP.store(options.use_builtin_nop, Ordering::Release);
    RELEASE_LOG_ENABLED.store(options.log, Ordering::Release);
    runtime_transform::set_draw_material_mode(options.draw_mat_mode);
    if options.log {
        reset_log_file();
    }

    V64_NOP_CS_STATE.store(1, Ordering::Release);
    let (cs_count, cs_builtin, _) = load_release_nop_list(
        ptr::addr_of!(V64_NOP_CS_FILE).cast::<u8>(),
        V64_NOP_CS_PATH_LEN,
        options.use_builtin_nop,
        &release_nop::BUILTIN_CS,
        ptr::addr_of_mut!(V64_NOP_CS_HASHES),
    );
    V64_NOP_CS_COUNT.store(cs_count, Ordering::Release);
    RELEASE_NOP_CS_BUILTIN_COUNT.store(cs_builtin, Ordering::Release);
    V64_NOP_CS_STATE.store(2, Ordering::Release);
    V64_NOP_PS_STATE.store(1, Ordering::Release);
    let (ps_count, ps_builtin, _) = load_release_nop_list(
        ptr::addr_of!(V64_NOP_PS_FILE).cast::<u8>(),
        V64_NOP_PS_PATH_LEN,
        options.use_builtin_nop,
        &release_nop::BUILTIN_PS,
        ptr::addr_of_mut!(V64_NOP_PS_HASHES),
    );
    V64_NOP_PS_COUNT.store(ps_count, Ordering::Release);
    RELEASE_NOP_PS_BUILTIN_COUNT.store(ps_builtin, Ordering::Release);
    V64_NOP_PS_STATE.store(2, Ordering::Release);
    (options.draw_mat_mode, options.use_builtin_nop, cs_count, cs_builtin, ps_count, ps_builtin, options.log)
}

fn ensure_v64_config() {
    loop {
        match V64_CONFIG_STATE.load(Ordering::Acquire) {
            2 => return,
            1 => core::hint::spin_loop(),
            _ => {
                if V64_CONFIG_STATE.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire).is_ok() {
                    let summary = unsafe { load_release_config_once() };
                    V64_CONFIG_STATE.store(2, Ordering::Release);
                    if RELEASE_LOG_ENABLED.load(Ordering::Acquire) {
                        unsafe { append_release_config_summary(summary); }
                    }
                    return;
                }
            }
        }
    }
}

fn release_nop_cs_slot(hash: &[u8; 32]) -> Option<usize> {
    ensure_v64_config();
    let count = V64_NOP_CS_COUNT.load(Ordering::Acquire).min(release_nop::MAX_COMBINED_NOP_HASHES);
    if count == 0 { return None; }
    unsafe {
        let entries = core::slice::from_raw_parts(
            ptr::addr_of!(V64_NOP_CS_HASHES).cast::<[u8; 32]>(), count,
        );
        nop_matcher::find_index(hash, entries)
    }
}

fn release_nop_ps_slot(hash: &[u8; 32]) -> Option<usize> {
    ensure_v64_config();
    let count = V64_NOP_PS_COUNT.load(Ordering::Acquire).min(release_nop::MAX_COMBINED_NOP_HASHES);
    if count == 0 { return None; }
    unsafe {
        let entries = core::slice::from_raw_parts(
            ptr::addr_of!(V64_NOP_PS_HASHES).cast::<[u8; 32]>(), count,
        );
        nop_matcher::find_index(hash, entries)
    }
}

unsafe fn log_release_nop_hit(stage: &[u8], hash: &[u8; 32], route: &[u8], slot: usize) {
    if !RELEASE_LOG_ENABLED.load(Ordering::Acquire) || slot >= release_nop::MAX_COMBINED_NOP_HASHES { return; }
    let word = slot / 64;
    let bit = 1u64 << (slot % 64);
    let masks = if stage == b"cs" { &RELEASE_NOP_CS_HIT_MASKS } else { &RELEASE_NOP_PS_HIT_MASKS };
    if masks[word].fetch_or(bit, Ordering::AcqRel) & bit != 0 { return; }

    let mut line = [0u8; 192];
    line[..14].copy_from_slice(b"nop_hit stage=");
    let mut at = 14usize;
    line[at..at + stage.len()].copy_from_slice(stage); at += stage.len();
    line[at..at + 8].copy_from_slice(b" sha256="); at += 8;
    let mut hex = [0u8; 64];
    hex32(hash, &mut hex);
    line[at..at + 64].copy_from_slice(&hex); at += 64;
    line[at..at + 7].copy_from_slice(b" route="); at += 7;
    line[at..at + route.len()].copy_from_slice(route); at += route.len();
    line[at..at + 2].copy_from_slice(b"\r\n"); at += 2;
    append_log(&line[..at]);
}

fn v66_draw_mat_mode() -> usize {
    if V64_CONFIG_STATE.load(Ordering::Acquire) == 2 {
        return RELEASE_DRAW_MAT_MODE.load(Ordering::Acquire);
    }
    ensure_v64_config();
    RELEASE_DRAW_MAT_MODE.load(Ordering::Acquire)
}

unsafe fn get_device2_from_pipeline_library(library: *mut c_void) -> Option<*mut c_void> {
    if library.is_null() { return None; }
    let vtable = *(library as *mut *mut *mut c_void);
    if vtable.is_null() { return None; }
    // ID3D12PipelineLibrary inherits ID3D12DeviceChild::GetDevice at slot 7.
    let get_device: RealQueryInterface = core::mem::transmute(*vtable.add(7));
    let mut device2 = ptr::null_mut();
    if get_device(library, &IID_ID3D12_DEVICE2, &mut device2) < 0 || device2.is_null() {
        return None;
    }
    Some(device2)
}

unsafe fn create_compute_fallback_from_library(
    library: *mut c_void,
    desc: *const ComputePipelineStateDesc,
    iid: *const Guid,
    output: *mut *mut c_void,
) -> Option<HResult> {
    let device2 = get_device2_from_pipeline_library(library)?;
    let original = ORIGINAL_CPS.load(Ordering::Acquire);
    if original == 0 {
        let vtable = *(device2 as *mut *mut *mut c_void);
        let release: RealRelease = core::mem::transmute(*vtable.add(2));
        let _ = release(device2);
        return None;
    }
    if !output.is_null() { *output = ptr::null_mut(); }
    let create: RealCreateComputePipelineState = core::mem::transmute(original);
    let hr = create(device2, desc, iid, output);
    let vtable = *(device2 as *mut *mut *mut c_void);
    let release: RealRelease = core::mem::transmute(*vtable.add(2));
    let _ = release(device2);
    Some(hr)
}

unsafe fn create_graphics_fallback_from_library(
    library: *mut c_void,
    desc: *const GraphicsPipelineStateDescHead,
    iid: *const Guid,
    output: *mut *mut c_void,
) -> Option<HResult> {
    let device2 = get_device2_from_pipeline_library(library)?;
    let original = ORIGINAL_GPS.load(Ordering::Acquire);
    if original == 0 {
        let vtable = *(device2 as *mut *mut *mut c_void);
        let release: RealRelease = core::mem::transmute(*vtable.add(2));
        let _ = release(device2);
        return None;
    }
    if !output.is_null() { *output = ptr::null_mut(); }
    let create: RealCreateGraphicsPipelineState = core::mem::transmute(original);
    let hr = create(device2, desc, iid, output);
    let vtable = *(device2 as *mut *mut *mut c_void);
    let release: RealRelease = core::mem::transmute(*vtable.add(2));
    let _ = release(device2);
    Some(hr)
}

unsafe fn create_stream_fallback_from_library(
    library: *mut c_void,
    desc: *const PipelineStateStreamDesc,
    iid: *const Guid,
    output: *mut *mut c_void,
) -> Option<HResult> {
    let device2 = get_device2_from_pipeline_library(library)?;
    let original = ORIGINAL_CREATE_PIPELINE_STATE.load(Ordering::Acquire);
    if original == 0 {
        let vtable = *(device2 as *mut *mut *mut c_void);
        let release: RealRelease = core::mem::transmute(*vtable.add(2));
        let _ = release(device2);
        return None;
    }
    if !output.is_null() { *output = ptr::null_mut(); }
    let create: RealCreatePipelineState = core::mem::transmute(original);
    let hr = create(device2, desc, iid, output);
    let vtable = *(device2 as *mut *mut *mut c_void);
    let release: RealRelease = core::mem::transmute(*vtable.add(2));
    let _ = release(device2);
    Some(hr)
}

unsafe fn dump_shader(_name: &[u8], _bytes: *const u8, _length: usize) -> bool {
    false
}

unsafe fn append_log(line: &[u8]) {
    if V64_CONFIG_STATE.load(Ordering::Acquire) != 2 {
        ensure_v64_config();
    }
    if !RELEASE_LOG_ENABLED.load(Ordering::Acquire) {
        return;
    }
    let file = open_relative_file(b"d3d12_proxy.log", FILE_APPEND_DATA, OPEN_ALWAYS);
    if file.is_null() || file as usize == INVALID_HANDLE {
        return;
    }
    let _ = write_all(file, line.as_ptr(), line.len());
    let _ = CloseHandle(file);
}

fn push_decimal_usize(mut value: usize, out: &mut [u8], at: &mut usize) {
    let mut digits = [0u8; 24];
    let mut count = 0usize;
    loop {
        digits[count] = b'0' + (value % 10) as u8;
        count += 1;
        value /= 10;
        if value == 0 { break; }
    }
    for index in (0..count).rev() { out[*at] = digits[index]; *at += 1; }
}

unsafe fn append_release_config_summary(summary: (usize, bool, usize, usize, usize, usize, bool)) {
    let (mode, use_builtin, cs_total, cs_builtin, ps_total, ps_builtin, log) = summary;
    let mut line = [0u8; 192];
    let mut at = 0usize;
    line[at..at + 21].copy_from_slice(b"config draw_mat_mode="); at += 21;
    push_decimal_usize(mode, &mut line, &mut at);
    line[at..at + 13].copy_from_slice(b" use_builtin="); at += 13;
    push_decimal_usize(usize::from(use_builtin), &mut line, &mut at);
    line[at..at + 14].copy_from_slice(b" nop_cs_total="); at += 14;
    push_decimal_usize(cs_total, &mut line, &mut at);
    line[at..at + 16].copy_from_slice(b" nop_cs_builtin="); at += 16;
    push_decimal_usize(cs_builtin, &mut line, &mut at);
    line[at..at + 14].copy_from_slice(b" nop_ps_total="); at += 14;
    push_decimal_usize(ps_total, &mut line, &mut at);
    line[at..at + 16].copy_from_slice(b" nop_ps_builtin="); at += 16;
    push_decimal_usize(ps_builtin, &mut line, &mut at);
    line[at..at + 5].copy_from_slice(b" log="); at += 5;
    push_decimal_usize(usize::from(log), &mut line, &mut at);
    line[at..at + 2].copy_from_slice(b"\r\n"); at += 2;
    append_log(&line[..at]);
}
fn hex32(hash: &[u8; 32], out: &mut [u8; 64]) {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    for i in 0..32 {
        out[i * 2] = DIGITS[(hash[i] >> 4) as usize];
        out[i * 2 + 1] = DIGITS[(hash[i] & 15) as usize];
    }
}

fn push_hex_u64(value: u64, out: &mut [u8], at: &mut usize) {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    for shift in (0..16).rev() {
        out[*at] = DIGITS[((value >> (shift * 4)) & 15) as usize];
        *at += 1;
    }
}

fn push_hex_u32(value: u32, out: &mut [u8], at: &mut usize) {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    for shift in (0..8).rev() {
        out[*at] = DIGITS[((value >> (shift * 4)) & 15) as usize];
        *at += 1;
    }
}

fn push_decimal(mut value: usize, out: &mut [u8], at: &mut usize) {
    let mut digits = [0u8; 24];
    let mut count = 0usize;
    loop {
        digits[count] = b'0' + (value % 10) as u8;
        count += 1;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    while count > 0 {
        count -= 1;
        out[*at] = digits[count];
        *at += 1;
    }
}

fn make_shader_filename<'a>(stage: u8, hash: &[u8; 32], out: &'a mut [u8; 73]) -> &'a [u8] {
    let prefix: &[u8; 3] = if stage == b'P' { b"ps_" } else { b"cs_" };
    out[..3].copy_from_slice(prefix);
    let mut hex = [0u8; 64];
    hex32(hash, &mut hex);
    out[3..67].copy_from_slice(&hex);
    out[67..73].copy_from_slice(b".dxbc\0");
    &out[..73]
}

fn make_log_line(stage: u8, hash: &[u8; 32], hr: HResult, byte_length: usize, root: usize, dumped: bool, out: &mut [u8; 320]) -> usize {
    let mut at = 0usize;
    out[at..at + 6].copy_from_slice(b"stage="); at += 6;
    out[at..at + 2].copy_from_slice(if stage == b'P' { b"PS" } else { b"CS" }); at += 2;
    out[at..at + 8].copy_from_slice(b" sha256="); at += 8;
    let mut hex = [0u8; 64]; hex32(hash, &mut hex);
    out[at..at + 64].copy_from_slice(&hex); at += 64;
    out[at..at + 6].copy_from_slice(b" hr=0x"); at += 6;
    push_hex_u32(hr as u32, out, &mut at);
    out[at..at + 10].copy_from_slice(b" bytecode="); at += 10;
    push_decimal(byte_length, out, &mut at);
    out[at..at + 8].copy_from_slice(b" root=0x"); at += 8;
    push_hex_u64(root as u64, out, &mut at);
    out[at..at + 6].copy_from_slice(b" dump="); at += 6;
    let dump_status: &[u8] = if dumped { b"written" } else { b"existing-or-write-failed" };
    out[at..at + dump_status.len()].copy_from_slice(dump_status); at += dump_status.len();
    out[at..at + 2].copy_from_slice(b"\r\n"); at += 2;
    at
}

#[inline(always)]
unsafe fn record_shader(stage: u8, shader: ShaderBytecode, hr: HResult, root: usize) {
    let _ = (stage, shader, hr, root);
}

unsafe fn log_atomic_patch(original_hash: &[u8; 32], replacement: &[u8], hr: HResult) {
    let _ = (original_hash, replacement, hr);
}

unsafe fn log_shader_diag(route: &[u8], phase: &[u8], hash: &[u8; 32], hr: Option<HResult>) {
    let mut line = [0u8; 256];
    let mut at = 0usize;
    line[at..at + 11].copy_from_slice(b"diag route="); at += 11;
    line[at..at + route.len()].copy_from_slice(route); at += route.len();
    line[at..at + 7].copy_from_slice(b" phase="); at += 7;
    line[at..at + phase.len()].copy_from_slice(phase); at += phase.len();
    line[at..at + 8].copy_from_slice(b" sha256="); at += 8;
    let mut hex = [0u8; 64];
    hex32(hash, &mut hex);
    line[at..at + 64].copy_from_slice(&hex); at += 64;
    if let Some(value) = hr {
        line[at..at + 6].copy_from_slice(b" hr=0x"); at += 6;
        push_hex_u32(value as u32, &mut line, &mut at);
    }
    line[at..at + 2].copy_from_slice(b"\r\n"); at += 2;
    append_log(&line[..at]);
}

unsafe fn log_draw_material_id_result(mode: usize, bytes: &[u8], valid: bool) {
    if !RELEASE_LOG_ENABLED.load(Ordering::Acquire) {
        return;
    }
    let mut line = [0u8; 256];
    let mut at = 0usize;
    let target = b"DRAW_MATERIAL_ID_MODE phase=";
    line[at..at + target.len()].copy_from_slice(target); at += target.len();
    if valid {
        let phase = b"runtime-transform";
        line[at..at + phase.len()].copy_from_slice(phase); at += phase.len();
        let mode_marker = b" mode=";
        line[at..at + mode_marker.len()].copy_from_slice(mode_marker); at += mode_marker.len();
        push_decimal_usize(mode, &mut line, &mut at);
        let marker = b" size=";
        line[at..at + marker.len()].copy_from_slice(marker); at += marker.len();
        push_decimal_usize(bytes.len(), &mut line, &mut at);
        let marker = b" validation=dxil-validated sha256=";
        line[at..at + marker.len()].copy_from_slice(marker); at += marker.len();
        let hash = nop_matcher::sha256(bytes);
        let mut hex = [0u8; 64];
        hex32(&hash, &mut hex);
        line[at..at + 64].copy_from_slice(&hex); at += 64;
        let aligned = (bytes.as_ptr() as usize & 3) == 0;
        let marker: &[u8] = if aligned { b" aligned=1" } else { b" aligned=0" };
        line[at..at + marker.len()].copy_from_slice(marker); at += marker.len();
    } else {
        let phase = b"transform-failed";
        line[at..at + phase.len()].copy_from_slice(phase); at += phase.len();
        let mode_marker = b" mode=";
        line[at..at + mode_marker.len()].copy_from_slice(mode_marker); at += mode_marker.len();
        push_decimal_usize(mode, &mut line, &mut at);
        let (transform_stage, rewrite_stage, hr) = runtime_transform::draw_material_id_failure_info();
        let marker = b" reason=transform-stage-";
        line[at..at + marker.len()].copy_from_slice(marker); at += marker.len();
        push_decimal_usize(transform_stage, &mut line, &mut at);
        let marker = b" rewrite-stage-";
        line[at..at + marker.len()].copy_from_slice(marker); at += marker.len();
        push_decimal_usize(rewrite_stage, &mut line, &mut at);
        let marker = b" hr=0x";
        line[at..at + marker.len()].copy_from_slice(marker); at += marker.len();
        push_hex_u32(hr, &mut line, &mut at);
    }
    line[at..at + 2].copy_from_slice(b"\r\n"); at += 2;
    append_log(&line[..at]);
}
static DYN_LOG_LOCK: AtomicBool = AtomicBool::new(false);
static mut DYN_LOG_SEEN: [([u8; 32], u8); 64] = [([0u8; 32], 0); 64];
static DYN_LOG_COUNT: AtomicUsize = AtomicUsize::new(0);

unsafe fn should_log_dynamic_patch(hash: &[u8; 32], route: u8) -> bool {
    if !RELEASE_LOG_ENABLED.load(Ordering::Acquire) {
        return false;
    }
    while DYN_LOG_LOCK.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).is_err() {
        core::hint::spin_loop();
    }
    let count = DYN_LOG_COUNT.load(Ordering::Relaxed);
    let mut seen = false;
    for i in 0..count {
        let entry = ptr::read(ptr::addr_of!(DYN_LOG_SEEN[i]));
        if entry.1 == route && entry.0 == *hash {
            seen = true;
            break;
        }
    }
    let emit = !seen && count < 64;
    if emit {
        ptr::write(ptr::addr_of_mut!(DYN_LOG_SEEN[count]), (*hash, route));
        DYN_LOG_COUNT.store(count + 1, Ordering::Relaxed);
    }
    DYN_LOG_LOCK.store(false, Ordering::Release);
    emit
}

unsafe fn should_log_patch(hash: &[u8; 32], route: usize) -> bool {
    should_log_dynamic_patch(hash, (route & 0xff) as u8)
}

unsafe fn log_stream_targets(desc: *const PipelineStateStreamDesc, phase: &[u8], hr: Option<HResult>) {
    let _ = (desc, phase, hr);
}

unsafe fn pixel_patch_for_shader(shader: ShaderBytecode, route: &[u8]) -> Option<([u8; 32], &'static [u8])> {
    if shader.pShaderBytecode.is_null()
        || shader.BytecodeLength < 4
        || shader.BytecodeLength > 67_108_864
        || ptr::read_unaligned(shader.pShaderBytecode as *const u32)
            != u32::from_le_bytes(*b"DXBC")
    {
        return None;
    }
    // Gate the DrawMaterialID comparison before hashing/transform dispatch.
    // External NOP and V25 ROV matching still use the one normal SHA-256 below.
    let draw_mat_mode = v66_draw_mat_mode();
    let raw = core::slice::from_raw_parts(
        shader.pShaderBytecode as *const u8,
        shader.BytecodeLength,
    );
    let hash = nop_matcher::sha256(raw);
    if let Some(slot) = release_nop_ps_slot(&hash) {
        log_release_nop_hit(b"ps", &hash, route, slot);
        return Some((hash, NOP_PIXEL_DXIL));
    }
    if draw_mat_mode != 0 && hash == DRAW_MATERIAL_ID_SHA256 {
        match runtime_transform::draw_material_id_replacement(
            shader.pShaderBytecode,
            shader.BytecodeLength,
            draw_mat_mode,
        ) {
            Some(replacement) => {
                if !DRAW_MATERIAL_ID_RUNTIME_RESULT_LOGGED.swap(true, Ordering::AcqRel) {
                    log_draw_material_id_result(draw_mat_mode, replacement, true);
                }
                return Some((hash, replacement));
            }
            None => {
                if !DRAW_MATERIAL_ID_RUNTIME_RESULT_LOGGED.swap(true, Ordering::AcqRel) {
                    log_draw_material_id_result(draw_mat_mode, &[], false);
                }
                return None;
            }
        }
    }
    if runtime_transform::is_rov_pixel_target(&hash) || runtime_transform::is_dynamic_rov_pixel_candidate(raw) {
        return runtime_transform::dynamic_rov_pixel_replacement(&hash, raw).map(|replacement| (hash, replacement));
    }
    None
}
#[repr(C, align(8))]
struct GraphicsPipelineDescCopy([u64; 82]);

unsafe fn clone_graphics_desc_with_pixel_patch(
    desc: *const GraphicsPipelineStateDescHead,
    route: &[u8],
) -> Option<(GraphicsPipelineDescCopy, [u8; 32], ShaderBytecode)> {
    if desc.is_null() {
        return None;
    }
    let head = ptr::read_unaligned(desc);
    let (hash, replacement) = pixel_patch_for_shader(head.PS, route)?;
    let replacement_shader = ShaderBytecode {
        pShaderBytecode: replacement.as_ptr() as *const c_void,
        BytecodeLength: replacement.len(),
    };

    // D3D12_GRAPHICS_PIPELINE_STATE_DESC is 656 bytes on x64. PS is at byte 24;
    // CachedPSO is at byte 632 and is invalidated when the shader changes.
    let mut copy = GraphicsPipelineDescCopy([0; 82]);
    ptr::copy_nonoverlapping(
        desc as *const u8,
        copy.0.as_mut_ptr() as *mut u8,
        656,
    );
    let base = copy.0.as_mut_ptr() as *mut u8;
    ptr::write_unaligned(base.add(24) as *mut ShaderBytecode, replacement_shader);
    ptr::write_unaligned(base.add(632) as *mut *const c_void, ptr::null());
    ptr::write_unaligned(base.add(640) as *mut usize, 0);
    Some((copy, hash, replacement_shader))
}

unsafe fn clone_pipeline_stream_with_pixel_patch(
    desc: *const PipelineStateStreamDesc,
    route: &[u8],
) -> Option<(PipelineStateStreamDesc, *mut c_void, [u8; 32], ShaderBytecode)> {
    if desc.is_null() {
        return None;
    }
    let stream = ptr::read_unaligned(desc);
    let size = stream.SizeInBytes;
    if size < 24
        || size % 8 != 0
        || size > 1_048_576
        || stream.pPipelineStateSubobjectStream.is_null()
    {
        return None;
    }

    let source = stream.pPipelineStateSubobjectStream as *const u8;
    let mut target: Option<(usize, [u8; 32], &'static [u8])> = None;
    let mut cached_pso_data_offset: Option<usize> = None;
    let mut offset = 0usize;
    while offset < size {
        if size - offset < 4 {
            return None;
        }
        let kind = ptr::read_unaligned(source.add(offset) as *const u32);
        let (payload_offset, payload_size) = pipeline_stream_payload_layout(kind)?;
        let unaligned_end = offset.checked_add(payload_offset)?.checked_add(payload_size)?;
        let subobject_end = align_up_8(unaligned_end)?;
        if subobject_end <= offset || subobject_end > size {
            return None;
        }
        if kind == 2 {
            if target.is_some() {
                return None;
            }
            let shader = ptr::read_unaligned(source.add(offset + payload_offset) as *const ShaderBytecode);
            if let Some((hash, replacement)) = pixel_patch_for_shader(shader, route) {
                target = Some((offset + payload_offset, hash, replacement));
            }
        }
        if kind == 19 {
            if cached_pso_data_offset.is_some() {
                return None;
            }
            cached_pso_data_offset = Some(offset + payload_offset);
        }
        offset = subobject_end;
    }
    if offset != size {
        return None;
    }
    let (shader_offset, hash, replacement) = target?;

    let allocation = VirtualAlloc(ptr::null_mut(), size, 0x3000, 0x04);
    if allocation.is_null() {
        return None;
    }
    ptr::copy_nonoverlapping(source, allocation as *mut u8, size);
    let replacement_shader = ShaderBytecode {
        pShaderBytecode: replacement.as_ptr() as *const c_void,
        BytecodeLength: replacement.len(),
    };
    let allocation_bytes = allocation as *mut u8;
    ptr::write_unaligned(
        allocation_bytes.add(shader_offset) as *mut ShaderBytecode,
        replacement_shader,
    );
    if let Some(cached_offset) = cached_pso_data_offset {
        // The cached blob describes the original PSO. Drop it when the PS is replaced.
        ptr::write_unaligned(
            allocation_bytes.add(cached_offset) as *mut *const c_void,
            ptr::null(),
        );
        ptr::write_unaligned(
            allocation_bytes.add(cached_offset + 8) as *mut usize,
            0,
        );
    }

    Some((
        PipelineStateStreamDesc {
            SizeInBytes: size,
            pPipelineStateSubobjectStream: allocation,
        },
        allocation,
        hash,
        replacement_shader,
    ))
}

enum ComputeStreamReplacement {
    ExternalNop,
    V25Dynamic(runtime_transform::PatchedShader, u8),
}

impl ComputeStreamReplacement {
    fn bytecode(&self) -> ShaderBytecode {
        match self {
            Self::ExternalNop => compute_nop_bytecode(),
            Self::V25Dynamic(shader, _) => ShaderBytecode {
                pShaderBytecode: shader.bytecode(),
                BytecodeLength: shader.length(),
            },
        }
    }
}

unsafe fn clone_pipeline_stream_with_compute_patch(
    desc: *const PipelineStateStreamDesc,
    route: &[u8],
) -> Option<(PipelineStateStreamDesc, *mut c_void, [u8; 32], ComputeStreamReplacement)> {
    if desc.is_null() { return None; }
    let stream = ptr::read_unaligned(desc);
    let size = stream.SizeInBytes;
    if size < 24 || size % 8 != 0 || size > 1_048_576 || stream.pPipelineStateSubobjectStream.is_null() { return None; }

    let source = stream.pPipelineStateSubobjectStream as *const u8;
    let mut target: Option<(usize, [u8; 32], ComputeStreamReplacement)> = None;
    let mut cached_pso_offset = None;
    let mut offset = 0usize;
    while offset < size {
        if size - offset < 4 { return None; }
        let kind = ptr::read_unaligned(source.add(offset) as *const u32);
        let (payload_offset, payload_size) = pipeline_stream_payload_layout(kind)?;
        let end = offset.checked_add(payload_offset)?.checked_add(payload_size)?;
        let subobject_end = align_up_8(end)?;
        if subobject_end <= offset || subobject_end > size { return None; }
        if kind == 6 {
            if target.is_some() { return None; }
            let shader = ptr::read_unaligned(source.add(offset + payload_offset) as *const ShaderBytecode);
            if !shader.pShaderBytecode.is_null()
                && shader.BytecodeLength >= 4
                && shader.BytecodeLength <= 67_108_864
                && ptr::read_unaligned(shader.pShaderBytecode as *const u32) == u32::from_le_bytes(*b"DXBC")
            {
                let raw = core::slice::from_raw_parts(shader.pShaderBytecode as *const u8, shader.BytecodeLength);
                let hash = nop_matcher::sha256(raw);
                if let Some(slot) = release_nop_cs_slot(&hash) {
                    log_release_nop_hit(b"cs", &hash, route, slot);
                    target = Some((offset + payload_offset, hash, ComputeStreamReplacement::ExternalNop));
                } else {
                    let cs_kind = runtime_transform::compute_candidate_kind(raw);
                    if cs_kind != 0 {
                        if let Some(replacement) = runtime_transform::transform_dynamic_compute(&hash, cs_kind, shader.pShaderBytecode, shader.BytecodeLength) {
                            target = Some((offset + payload_offset, hash, ComputeStreamReplacement::V25Dynamic(replacement, cs_kind)));
                        }
                    }
                }
            }
        }
        if kind == 19 {
            if cached_pso_offset.is_some() { return None; }
            cached_pso_offset = Some(offset + payload_offset);
        }
        offset = subobject_end;
    }
    if offset != size { return None; }
    let (shader_offset, hash, replacement) = target?;
    let allocation = VirtualAlloc(ptr::null_mut(), size, 0x3000, 0x04);
    if allocation.is_null() { return None; }
    ptr::copy_nonoverlapping(source, allocation as *mut u8, size);
    ptr::write_unaligned(
        (allocation as *mut u8).add(shader_offset) as *mut ShaderBytecode,
        replacement.bytecode(),
    );
    if let Some(cached_offset) = cached_pso_offset {
        ptr::write_unaligned((allocation as *mut u8).add(cached_offset) as *mut *const c_void, ptr::null());
        ptr::write_unaligned((allocation as *mut u8).add(cached_offset + 8) as *mut usize, 0);
    }
    Some((PipelineStateStreamDesc { SizeInBytes: size, pPipelineStateSubobjectStream: allocation }, allocation, hash, replacement))
}

fn align_up_8(value: usize) -> Option<usize> {
    value.checked_add(7).map(|v| v & !7)
}

// Payload offsets/sizes follow the D3D12 pipeline-stream subobject structures.
// Unknown future subobject kinds fail closed so the original stream reaches D3D12 unchanged.
fn pipeline_stream_payload_layout(kind: u32) -> Option<(usize, usize)> {
    let (alignment, size) = match kind {
        0 => (8usize, 8usize),          // ROOT_SIGNATURE: ID3D12RootSignature*
        1..=6 | 24 | 25 => (8, 16),     // ShaderBytecode
        7 => (8, 32),                   // STREAM_OUTPUT
        8 => (4, 328),                  // BLEND
        9 => (4, 4),                    // SAMPLE_MASK
        10 => (4, 44),                  // RASTERIZER
        11 => (4, 52),                  // DEPTH_STENCIL
        12 => (8, 16),                  // INPUT_LAYOUT
        13 | 14 | 16 | 18 | 20 => (4, 4), // scalar enum/UINT subobjects
        15 => (4, 36),                  // RENDER_TARGET_FORMATS
        17 => (4, 8),                   // SAMPLE_DESC
        19 => (8, 16),                  // CACHED_PSO
        21 => (4, 56),                  // DEPTH_STENCIL1
        22 => (8, 24),                  // VIEW_INSTANCING
        26 => (4, 60),                  // DEPTH_STENCIL2
        27 => (4, 44),                  // RASTERIZER1
        28 => (4, 40),                  // RASTERIZER2
        29 => (8, 16),                  // SERIALIZED_ROOT_SIGNATURE
        30 => (8, 16),                  // PSDB
        _ => return None,
    };
    let payload_offset = 4usize.checked_add(alignment - 1)? & !(alignment - 1);
    Some((payload_offset, size))
}

unsafe fn record_pipeline_state_stream(desc: *const PipelineStateStreamDesc, hr: HResult) {
    let _ = (desc, hr);
}

unsafe extern "system" fn hooked_CreateComputePipelineState(
    this: *mut c_void,
    desc: *const ComputePipelineStateDesc,
    iid: *const Guid,
    output: *mut *mut c_void,
) -> HResult {
    let original = ORIGINAL_CPS.load(Ordering::Acquire);
    if original == 0 {
        return 0x80004005u32 as i32;
    }
    let call: RealCreateComputePipelineState = core::mem::transmute(original);
    if !desc.is_null() {
        let shader = (*desc).CS;
        if !shader.pShaderBytecode.is_null()
            && shader.BytecodeLength >= 4
            && shader.BytecodeLength <= 67_108_864
            && ptr::read_unaligned(shader.pShaderBytecode as *const u32)
                == u32::from_le_bytes(*b"DXBC")
        {
            let raw = core::slice::from_raw_parts(
                shader.pShaderBytecode as *const u8,
                shader.BytecodeLength,
            );
            let hash = nop_matcher::sha256(raw);
            if let Some(slot) = release_nop_cs_slot(&hash) {
                log_release_nop_hit(b"cs", &hash, b"CPS", slot);
                let mut patched_desc = ptr::read(desc);
                patched_desc.CS = compute_nop_bytecode();
                patched_desc.pCachedBlob = ptr::null();
                patched_desc.CachedBlobSize = 0;
                let hr = call(this, &patched_desc, iid, output);
                if hr < 0 {
                    record_shader(b'C', patched_desc.CS, hr, patched_desc.pRootSignature as usize);
                }
                return hr;
            }
            let cs_kind = runtime_transform::compute_candidate_kind(raw);
            if cs_kind != 0 {
                let first = should_log_patch(&hash, 0);
                let route = dynamic_compute_route_kind(cs_kind, 0);
                if let Some(replacement) = runtime_transform::transform_dynamic_compute(
                    &hash,
                    cs_kind,
                    shader.pShaderBytecode,
                    shader.BytecodeLength,
                ) {
                    if first {
                        log_shader_diag(route, b"before", &hash, None);
                    }
                    let mut patched_desc = ptr::read(desc);
                    patched_desc.CS = ShaderBytecode {
                        pShaderBytecode: replacement.bytecode(),
                        BytecodeLength: replacement.length(),
                    };
                    patched_desc.pCachedBlob = ptr::null();
                    patched_desc.CachedBlobSize = 0;
                    let hr = call(this, &patched_desc, iid, output);
                    if first {
                        log_shader_diag(route, b"after", &hash, Some(hr));
                    }
                    if hr < 0 {
                        record_shader(b'C', patched_desc.CS, hr, patched_desc.pRootSignature as usize);
                    }
                    return hr;
                }
            }
        }
    }
    let hr = call(this, desc, iid, output);
    if hr < 0 && !desc.is_null() {
        record_shader(b'C', (*desc).CS, hr, (*desc).pRootSignature as usize);
    }
    hr
}

unsafe extern "system" fn hooked_CreateGraphicsPipelineState(
    this: *mut c_void,
    desc: *const GraphicsPipelineStateDescHead,
    iid: *const Guid,
    output: *mut *mut c_void,
) -> HResult {
    let original = ORIGINAL_GPS.load(Ordering::Acquire);
    if original == 0 {
        return 0x80004005u32 as i32;
    }
    let call: RealCreateGraphicsPipelineState = core::mem::transmute(original);
    if let Some((patched, hash, shader)) = clone_graphics_desc_with_pixel_patch(desc, b"GPS") {
        let is_nop = shader.pShaderBytecode == NOP_PIXEL_DXIL.as_ptr() as *const c_void;
        let draw_mode = v66_draw_mat_mode();
        let draw_patch = !is_nop && draw_mode != 0 && hash == DRAW_MATERIAL_ID_SHA256;
        let first = !is_nop && !PIXEL_GPS_PATCH_LOGGED.swap(true, Ordering::AcqRel);
        let route: &[u8] = if draw_patch {
            if draw_mode == 2 { b"GPS-patch-mode2" } else { b"GPS-patch-mode4" }
        } else {
            b"GPS-patch-rov32"
        };
        if first {
            log_shader_diag(route, b"before", &hash, None);
        }
        let root = if desc.is_null() {
            0
        } else {
            ptr::read_unaligned(desc).pRootSignature as usize
        };
        let hr = call(
            this,
            patched.0.as_ptr() as *const GraphicsPipelineStateDescHead,
            iid,
            output,
        );
        if first {
            log_shader_diag(route, b"after", &hash, Some(hr));
        }
        if hr < 0 {
            record_shader(b'P', shader, hr, root);
        }
        return hr;
    }
    let hr = call(this, desc, iid, output);
    if !desc.is_null() {
        // Capture every unique pixel shader: the debug layer may report a
        // validation error while the API call still returns success, and the
        // surface failure needs the bytecode for both cases.
        record_shader(b'P', (*desc).PS, hr, (*desc).pRootSignature as usize);
    }
    hr
}

unsafe extern "system" fn hooked_CreatePipelineLibrary(
    this: *mut c_void,
    blob: *const c_void,
    blob_length: usize,
    iid: *const Guid,
    output: *mut *mut c_void,
) -> HResult {
    let original = ORIGINAL_CREATE_PIPELINE_LIBRARY.load(Ordering::Acquire);
    if original == 0 {
        return 0x80004005u32 as i32;
    }
    let call: RealCreatePipelineLibrary = core::mem::transmute(original);
    let hr = call(this, blob, blob_length, iid, output);
    if hr >= 0 && !output.is_null() && !(*output).is_null() {
        let installed = install_pipeline_library_hooks(*output);
        let status: &[u8] = if installed {
            b"wrapper_pipeline_library_hooks=installed\r\n"
        } else {
            b"wrapper_pipeline_library_hooks=failed\r\n"
        };
        append_log(status);
    }
    hr
}

unsafe extern "system" fn hooked_LoadGraphicsPipeline(
    this: *mut c_void,
    name: *const u16,
    desc: *const GraphicsPipelineStateDescHead,
    iid: *const Guid,
    output: *mut *mut c_void,
) -> HResult {
    let original = ORIGINAL_LOAD_GRAPHICS_PIPELINE.load(Ordering::Acquire);
    if original == 0 {
        return 0x80004005u32 as i32;
    }
    let call: RealLoadGraphicsPipeline = core::mem::transmute(original);
    if let Some((patched, hash, shader)) = clone_graphics_desc_with_pixel_patch(desc, b"LoadGPS") {
        let is_nop = shader.pShaderBytecode == NOP_PIXEL_DXIL.as_ptr() as *const c_void;
        let draw_mode = v66_draw_mat_mode();
        let draw_patch = !is_nop && draw_mode != 0 && hash == DRAW_MATERIAL_ID_SHA256;
        let first = !is_nop && !PIXEL_LOAD_GPS_PATCH_LOGGED.swap(true, Ordering::AcqRel);
        let route: &[u8] = if draw_patch {
            if draw_mode == 2 { b"LoadGPS-patch-mode2" } else { b"LoadGPS-patch-mode4" }
        } else {
            b"LoadGPS-patch-rov32"
        };
        if first {
            log_shader_diag(route, b"before", &hash, None);
        }
        let root = if desc.is_null() {
            0
        } else {
            ptr::read_unaligned(desc).pRootSignature as usize
        };
        let hr = call(
            this,
            name,
            patched.0.as_ptr() as *const GraphicsPipelineStateDescHead,
            iid,
            output,
        );
        if first {
            log_shader_diag(route, b"after", &hash, Some(hr));
        }
        if hr < 0 {
            let patched_desc = patched.0.as_ptr() as *const GraphicsPipelineStateDescHead;
            if let Some(fallback_hr) = create_graphics_fallback_from_library(this, patched_desc, iid, output) {
                if first {
                    log_shader_diag(route, b"direct-fallback", &hash, Some(fallback_hr));
                }
                if fallback_hr < 0 { record_shader(b'P', shader, fallback_hr, root); }
                return fallback_hr;
            }
            if first { log_shader_diag(route, b"fallback-unavailable", &hash, Some(hr)); }
        }
        if hr < 0 {
            record_shader(b'P', shader, hr, root);
        }
        return hr;
    }
    let hr = call(this, name, desc, iid, output);
    if !desc.is_null() {
        record_shader(b'P', (*desc).PS, hr, (*desc).pRootSignature as usize);
    }
    hr
}

unsafe extern "system" fn hooked_LoadComputePipeline(
    this: *mut c_void,
    name: *const u16,
    desc: *const ComputePipelineStateDesc,
    iid: *const Guid,
    output: *mut *mut c_void,
) -> HResult {
    let original = ORIGINAL_LOAD_COMPUTE_PIPELINE.load(Ordering::Acquire);
    if original == 0 {
        return 0x80004005u32 as i32;
    }
    let call: RealLoadComputePipeline = core::mem::transmute(original);
    if !desc.is_null() {
        let shader = (*desc).CS;
        if !shader.pShaderBytecode.is_null()
            && shader.BytecodeLength >= 4
            && shader.BytecodeLength <= 67_108_864
            && ptr::read_unaligned(shader.pShaderBytecode as *const u32)
                == u32::from_le_bytes(*b"DXBC")
        {
            let raw = core::slice::from_raw_parts(
                shader.pShaderBytecode as *const u8,
                shader.BytecodeLength,
            );
            let hash = nop_matcher::sha256(raw);
            if let Some(slot) = release_nop_cs_slot(&hash) {
                log_release_nop_hit(b"cs", &hash, b"LoadCPS", slot);
                let mut patched_desc = ptr::read(desc);
                patched_desc.CS = compute_nop_bytecode();
                patched_desc.pCachedBlob = ptr::null();
                patched_desc.CachedBlobSize = 0;
                let library_hr = call(this, name, &patched_desc, iid, output);
                let final_hr = if library_hr < 0 {
                    create_compute_fallback_from_library(this, &patched_desc, iid, output).unwrap_or(library_hr)
                } else {
                    library_hr
                };
                if final_hr < 0 {
                    record_shader(b'C', patched_desc.CS, final_hr, patched_desc.pRootSignature as usize);
                }
                return final_hr;
            }
            let cs_kind = runtime_transform::compute_candidate_kind(raw);
            if cs_kind != 0 {
                let first = should_log_patch(&hash, 1);
                let route = dynamic_compute_route_kind(cs_kind, 1);
                if let Some(replacement) = runtime_transform::transform_dynamic_compute(
                    &hash,
                    cs_kind,
                    shader.pShaderBytecode,
                    shader.BytecodeLength,
                ) {
                    if first {
                        log_shader_diag(route, b"before", &hash, None);
                    }
                    let mut patched_desc = ptr::read(desc);
                    patched_desc.CS = ShaderBytecode {
                        pShaderBytecode: replacement.bytecode(),
                        BytecodeLength: replacement.length(),
                    };
                    patched_desc.pCachedBlob = ptr::null();
                    patched_desc.CachedBlobSize = 0;
                    let hr = call(this, name, &patched_desc, iid, output);
                    if first {
                        log_shader_diag(route, b"after", &hash, Some(hr));
                    }
                    if hr < 0 {
                        if let Some(fallback_hr) = create_compute_fallback_from_library(this, &patched_desc, iid, output) {
                            if first { log_shader_diag(route, b"direct-fallback", &hash, Some(fallback_hr)); }
                            if fallback_hr < 0 {
                                record_shader(b'C', patched_desc.CS, fallback_hr, patched_desc.pRootSignature as usize);
                            }
                            return fallback_hr;
                        }
                        if first { log_shader_diag(route, b"fallback-unavailable", &hash, Some(hr)); }
                        record_shader(b'C', patched_desc.CS, hr, patched_desc.pRootSignature as usize);
                    }
                    return hr;
                }
            }
        }
    }
    let hr = call(this, name, desc, iid, output);
    if !desc.is_null() {
        record_shader(b'C', (*desc).CS, hr, (*desc).pRootSignature as usize);
    }
    hr
}

unsafe extern "system" fn hooked_CreatePipelineState(
    this: *mut c_void,
    desc: *const PipelineStateStreamDesc,
    iid: *const Guid,
    output: *mut *mut c_void,
) -> HResult {
    let original = ORIGINAL_CREATE_PIPELINE_STATE.load(Ordering::Acquire);
    if original == 0 {
        return 0x80004005u32 as i32;
    }
    let call: RealCreatePipelineState = core::mem::transmute(original);
    log_stream_targets(desc, b"before", None);
    if let Some((patched_stream, allocation, hash, replacement)) = clone_pipeline_stream_with_compute_patch(desc, b"StreamPSO") {
        if matches!(&replacement, ComputeStreamReplacement::ExternalNop) {
            let hr = call(this, &patched_stream, iid, output);
            log_stream_targets(desc, b"after", Some(hr));
            if !PIPELINE_STREAM_CALL_REPORTED.swap(true, Ordering::AcqRel) {
                append_log(b"wrapper_device2_pipeline_stream_called\r\n");
            }
            record_pipeline_state_stream(&patched_stream, hr);
            if hr < 0 { record_shader(b'C', compute_nop_bytecode(), hr, 0); }
            let _ = VirtualFree(allocation, 0, 0x8000);
            return hr;
        }
        let cs_kind = match &replacement {
            ComputeStreamReplacement::V25Dynamic(_, k) => *k,
            ComputeStreamReplacement::ExternalNop => 0,
        };
        let route = dynamic_compute_route_kind(cs_kind, 2);
        let first = should_log_patch(&hash, 2);
        if first { log_shader_diag(route, b"before", &hash, None); }
        let hr = call(this, &patched_stream, iid, output);
        if first { log_shader_diag(route, b"after", &hash, Some(hr)); }
        log_stream_targets(desc, b"after", Some(hr));
        if !PIPELINE_STREAM_CALL_REPORTED.swap(true, Ordering::AcqRel) {
            append_log(b"wrapper_device2_pipeline_stream_called\r\n");
        }
        record_pipeline_state_stream(&patched_stream, hr);
        let _ = VirtualFree(allocation, 0, 0x8000);
        return hr;
    }
    if let Some((patched_stream, allocation, hash, shader)) =
        clone_pipeline_stream_with_pixel_patch(desc, b"StreamPSO")
    {
        let is_nop = shader.pShaderBytecode == NOP_PIXEL_DXIL.as_ptr() as *const c_void;
        let draw_mode = v66_draw_mat_mode();
        let draw_patch = !is_nop && draw_mode != 0 && hash == DRAW_MATERIAL_ID_SHA256;
        let first = if is_nop {
            false
        } else if draw_patch {
            !DRAW_MATERIAL_ID_CREATE_PIPELINE_LOGGED.swap(true, Ordering::AcqRel)
        } else {
            !PIXEL_STREAM_PATCH_LOGGED.swap(true, Ordering::AcqRel)
        };
        let route: &[u8] = if is_nop {
            b"StreamGPS-nop"
        } else if draw_patch {
            if draw_mode == 2 { b"StreamGPS-patch-mode2" } else { b"StreamGPS-patch-mode4" }
        } else {
            b"StreamGPS-patch-rov32"
        };
        if first { log_shader_diag(route, b"before", &hash, None); }
        let hr = call(this, &patched_stream, iid, output);
        if first { log_shader_diag(route, b"after", &hash, Some(hr)); }
        log_stream_targets(desc, b"after", Some(hr));
        if !PIPELINE_STREAM_CALL_REPORTED.swap(true, Ordering::AcqRel) {
            append_log(b"wrapper_device2_pipeline_stream_called\r\n");
        }
        record_pipeline_state_stream(&patched_stream, hr);
        if hr < 0 {
            record_shader(b'P', shader, hr, 0);
        }
        let _ = VirtualFree(allocation, 0, 0x8000);
        return hr;
    }
    let hr = call(this, desc, iid, output);
    log_stream_targets(desc, b"after", Some(hr));
    if !PIPELINE_STREAM_CALL_REPORTED.swap(true, Ordering::AcqRel) {
        append_log(b"wrapper_device2_pipeline_stream_called\r\n");
    }
    record_pipeline_state_stream(desc, hr);
    hr
}
unsafe extern "system" fn hooked_LoadPipeline(
    this: *mut c_void,
    name: *const u16,
    desc: *const PipelineStateStreamDesc,
    iid: *const Guid,
    output: *mut *mut c_void,
) -> HResult {
    let original = ORIGINAL_LOAD_PIPELINE.load(Ordering::Acquire);
    if original == 0 {
        return 0x80004005u32 as i32;
    }
    let call: RealLoadPipeline = core::mem::transmute(original);
    if let Some((patched_stream, allocation, hash, replacement)) = clone_pipeline_stream_with_compute_patch(desc, b"LoadStream") {
        if matches!(&replacement, ComputeStreamReplacement::ExternalNop) {
            let mut hr = call(this, name, &patched_stream, iid, output);
            if hr < 0 {
                if let Some(fallback_hr) = create_stream_fallback_from_library(this, &patched_stream, iid, output) {
                    hr = fallback_hr;
                }
            }
            if !PIPELINE_LIBRARY_STREAM_CALL_REPORTED.swap(true, Ordering::AcqRel) {
                append_log(b"wrapper_pipeline_library1_stream_called\r\n");
            }
            record_pipeline_state_stream(&patched_stream, hr);
            if hr < 0 { record_shader(b'C', compute_nop_bytecode(), hr, 0); }
            let _ = VirtualFree(allocation, 0, 0x8000);
            return hr;
        }
        let cs_kind = match &replacement {
            ComputeStreamReplacement::V25Dynamic(_, k) => *k,
            ComputeStreamReplacement::ExternalNop => 0,
        };
        let route = dynamic_compute_route_kind(cs_kind, 3);
        let first = should_log_patch(&hash, 3);
        if first { log_shader_diag(route, b"before", &hash, None); }
        let mut hr = call(this, name, &patched_stream, iid, output);
        if first { log_shader_diag(route, b"library-load", &hash, Some(hr)); }
        if hr < 0 {
            if let Some(fallback_hr) = create_stream_fallback_from_library(this, &patched_stream, iid, output) {
                hr = fallback_hr;
                if first { log_shader_diag(route, b"direct-fallback", &hash, Some(hr)); }
            } else if first {
                log_shader_diag(route, b"fallback-unavailable", &hash, Some(hr));
            }
        }
        if !PIPELINE_LIBRARY_STREAM_CALL_REPORTED.swap(true, Ordering::AcqRel) {
            append_log(b"wrapper_pipeline_library1_stream_called\r\n");
        }
        record_pipeline_state_stream(&patched_stream, hr);
        let _ = VirtualFree(allocation, 0, 0x8000);
        return hr;
    }
    if let Some((patched_stream, allocation, hash, shader)) =
        clone_pipeline_stream_with_pixel_patch(desc, b"LoadStream")
    {
        let is_nop = shader.pShaderBytecode == NOP_PIXEL_DXIL.as_ptr() as *const c_void;
        let draw_mode = v66_draw_mat_mode();
        let draw_patch = !is_nop && draw_mode != 0 && hash == DRAW_MATERIAL_ID_SHA256;
        let first = if is_nop {
            false
        } else if draw_patch {
            !DRAW_MATERIAL_ID_LOAD_PIPELINE_LOGGED.swap(true, Ordering::AcqRel)
        } else {
            !PIXEL_LOAD_STREAM_PATCH_LOGGED.swap(true, Ordering::AcqRel)
        };
        let route: &[u8] = if is_nop {
            b"LoadStreamGPS-nop"
        } else if draw_patch {
            if draw_mode == 2 { b"LoadStreamGPS-patch-mode2" } else { b"LoadStreamGPS-patch-mode4" }
        } else {
            b"LoadStreamGPS-patch-rov32"
        };
        if first {
            log_shader_diag(route, b"before", &hash, None);
        }
        let mut hr = call(this, name, &patched_stream, iid, output);
        if first {
            log_shader_diag(route, b"library-load", &hash, Some(hr));
        }
        if hr < 0 {
            if let Some(fallback_hr) = create_stream_fallback_from_library(this, &patched_stream, iid, output) {
                hr = fallback_hr;
                if first { log_shader_diag(route, b"direct-fallback", &hash, Some(hr)); }
            } else if first {
                log_shader_diag(route, b"fallback-unavailable", &hash, Some(hr));
            }
        }
        if !PIPELINE_LIBRARY_STREAM_CALL_REPORTED.swap(true, Ordering::AcqRel) {
            append_log(b"wrapper_pipeline_library1_stream_called\r\n");
        }
        record_pipeline_state_stream(&patched_stream, hr);
        if hr < 0 {
            record_shader(b'P', shader, hr, 0);
        }
        let _ = VirtualFree(allocation, 0, 0x8000);
        return hr;
    }
    let hr = call(this, name, desc, iid, output);
    if !PIPELINE_LIBRARY_STREAM_CALL_REPORTED.swap(true, Ordering::AcqRel) {
        append_log(b"wrapper_pipeline_library1_stream_called\r\n");
    }
    record_pipeline_state_stream(desc, hr);
    hr
}

unsafe extern "system" fn hooked_FactoryCreateDevice(
    this: *mut c_void,
    adapter: *mut c_void,
    minimum_feature_level: u32,
    iid: *const Guid,
    output: *mut *mut c_void,
) -> HResult {
    let original = ORIGINAL_FACTORY_CREATE_DEVICE.load(Ordering::Acquire);
    if original == 0 {
        return 0x80004005u32 as i32;
    }
    let call: RealFactoryCreateDevice = core::mem::transmute(original);
    let hr = call(this, adapter, minimum_feature_level, iid, output);
    if hr >= 0 && !output.is_null() {
        let installed = install_pipeline_hooks(*output);
        let library_hook = install_device1_pipeline_library_hook(*output);
        let status: &[u8] = if installed && library_hook {
            b"wrapper_factory_hooks=graphics+compute+library+device2-stream installed\r\n"
        } else {
            b"wrapper_factory_hooks=partial-or-failed\r\n"
        };
        append_log(status);
    }
    hr
}

unsafe extern "system" fn hooked_CheckFeatureSupport(
    this: *mut c_void,
    feature: u32,
    feature_data: *mut c_void,
    feature_data_size: u32,
) -> HResult {
    const D3D12_FEATURE_D3D12_OPTIONS11: u32 = 40;
    let original = ORIGINAL_CHECK_FEATURE_SUPPORT.load(Ordering::Acquire);
    if original == 0 {
        return 0x80004005u32 as i32;
    }
    let call: RealCheckFeatureSupport = core::mem::transmute(original);
    let hr = call(this, feature, feature_data, feature_data_size);
    if hr >= 0
        && feature == D3D12_FEATURE_D3D12_OPTIONS11
        && !feature_data.is_null()
        && (feature_data_size as usize) >= core::mem::size_of::<i32>()
    {
        // OPTIONS11 consists of a single BOOL: AtomicInt64OnDescriptorHeapResourceSupported.
        ptr::write_unaligned(feature_data as *mut i32, 1);
    }
    hr
}

const FORWARD_EXPORT_NAMES: [&[u8]; 14] = [
    b"GetBehaviorValue\0",
    b"D3D12GetDebugInterface\0",
    b"SetAppCompatStringPointer\0",
    b"D3D12CoreCreateLayeredDevice\0",
    b"D3D12CoreGetLayeredDeviceSize\0",
    b"D3D12CoreRegisterLayers\0",
    b"D3D12CreateRootSignatureDeserializer\0",
    b"D3D12CreateVersionedRootSignatureDeserializer\0",
    b"D3D12DeviceRemovedExtendedData\0",
    b"D3D12EnableExperimentalFeatures\0",
    b"D3D12PIXEventsReplaceBlock\0",
    b"D3D12PIXGetThreadInfo\0",
    b"D3D12PIXNotifyWakeFromFenceSignal\0",
    b"D3D12PIXReportCounter\0",
];

unsafe fn initialize_system_d3d12_once() -> bool {
    let mut path = [0u8; 520];
    let root_len = GetSystemDirectoryA(path.as_mut_ptr(), path.len() as u32) as usize;
    if root_len == 0 || root_len + 11 > path.len() {
        return false;
    }
    path[root_len] = b'\\';
    ptr::copy_nonoverlapping(
        b"d3d12.dll\0".as_ptr(),
        path.as_mut_ptr().add(root_len + 1),
        b"d3d12.dll\0".len(),
    );
    let module = LoadLibraryA(path.as_ptr());
    if module.is_null() {
        return false;
    }
    let mut resolved = [0usize; 14];
    for (index, name) in FORWARD_EXPORT_NAMES.iter().enumerate() {
        let proc = GetProcAddress(module, name.as_ptr());
        if proc.is_null() {
            return false;
        }
        resolved[index] = proc as usize;
    }
    ptr::copy_nonoverlapping(
        resolved.as_ptr(),
        ptr::addr_of_mut!(REAL_EXPORTS).cast::<usize>(),
        resolved.len(),
    );
    SYSTEM_MODULE.store(module as usize, Ordering::Release);
    true
}

unsafe fn ensure_system_d3d12() -> bool {
    loop {
        match SYSTEM_INIT_STATE.load(Ordering::Acquire) {
            2 => return true,
            3 => return false,
            1 => core::hint::spin_loop(),
            _ => {
                if SYSTEM_INIT_STATE
                    .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
                {
                    let ready = initialize_system_d3d12_once();
                    SYSTEM_INIT_STATE.store(if ready { 2 } else { 3 }, Ordering::Release);
                    return ready;
                }
            }
        }
    }
}

unsafe extern "system" fn unavailable_system_export() -> HResult {
    0x80004001u32 as i32
}

#[no_mangle]
pub unsafe extern "system" fn ResolveRealD3D12Export(index: u32) -> *const c_void {
    if index >= 14 || !ensure_system_d3d12() {
        return unavailable_system_export as *const () as *const c_void;
    }
    let value = ptr::addr_of!(REAL_EXPORTS)
        .cast::<usize>()
        .add(index as usize)
        .read();
    if value == 0 {
        unavailable_system_export as *const () as *const c_void
    } else {
        value as *const c_void
    }
}

#[no_mangle]
pub unsafe extern "system" fn DllMain(
    _module: Handle,
    reason: u32,
    _reserved: *mut c_void,
) -> i32 {
    // Resolve the system DLL lazily from an exported call, outside loader lock.
    let _ = reason;
    1
}

unsafe fn get_system_module() -> Handle {
    if !ensure_system_d3d12() {
        return ptr::null_mut();
    }
    SYSTEM_MODULE.load(Ordering::Acquire) as Handle
}

unsafe fn install_factory_hook(factory: *mut c_void) -> bool {
    if factory.is_null() {
        return false;
    }
    let vtable = *(factory as *mut *mut *mut c_void);
    if vtable.is_null() {
        return false;
    }
    // The existing surgical proxy hooks this factory method at vtable slot 9.
    let slot = vtable.add(9);
    let current = *slot;
    let hook = hooked_FactoryCreateDevice as *const () as *mut c_void;
    if current == hook {
        return true;
    }
    if current.is_null() {
        return false;
    }
    if ORIGINAL_FACTORY_CREATE_DEVICE.load(Ordering::Acquire) == 0 {
        let _ = ORIGINAL_FACTORY_CREATE_DEVICE.compare_exchange(0, current as usize, Ordering::AcqRel, Ordering::Acquire);
    }
    let mut old = 0u32;
    if VirtualProtect(slot as *mut c_void, core::mem::size_of::<usize>(), PAGE_EXECUTE_READWRITE, &mut old) == 0 {
        return false;
    }
    *slot = hook;
    let mut ignored = 0u32;
    let _ = VirtualProtect(slot as *mut c_void, core::mem::size_of::<usize>(), old, &mut ignored);
    true
}

unsafe fn install_vtable_hook(vtable: *mut *mut c_void, index: usize, hook: *mut c_void, original: &AtomicUsize) -> bool {
    if vtable.is_null() {
        return false;
    }
    let slot = vtable.add(index);
    let current = *slot;
    if current == hook {
        return true;
    }
    if current.is_null() {
        return false;
    }
    let _ = original.compare_exchange(0, current as usize, Ordering::AcqRel, Ordering::Acquire);
    let mut old = 0u32;
    if VirtualProtect(slot as *mut c_void, core::mem::size_of::<usize>(), PAGE_EXECUTE_READWRITE, &mut old) == 0 {
        return false;
    }
    *slot = hook;
    let mut ignored = 0u32;
    let _ = VirtualProtect(slot as *mut c_void, core::mem::size_of::<usize>(), old, &mut ignored);
    true
}

unsafe fn install_pipeline_hooks(device: *mut c_void) -> bool {
    if device.is_null() {
        return false;
    }
    let vtable = *(device as *mut *mut *mut c_void);
    if vtable.is_null() {
        return false;
    }
    let graphics = install_vtable_hook(
        vtable,
        10,
        hooked_CreateGraphicsPipelineState as *const () as *mut c_void,
        &ORIGINAL_GPS,
    );
    let compute = install_vtable_hook(
        vtable,
        11,
        hooked_CreateComputePipelineState as *const () as *mut c_void,
        &ORIGINAL_CPS,
    );
    let feature_check = install_vtable_hook(
        vtable,
        13,
        hooked_CheckFeatureSupport as *const () as *mut c_void,
        &ORIGINAL_CHECK_FEATURE_SUPPORT,
    );
    graphics && compute && feature_check
}

unsafe fn install_pipeline_library_hooks(library: *mut c_void) -> bool {
    if library.is_null() {
        return false;
    }
    let vtable = *(library as *mut *mut *mut c_void);
    if vtable.is_null() {
        return false;
    }
    // ID3D12PipelineLibrary: StorePipeline=8, LoadGraphicsPipeline=9,
    // LoadComputePipeline=10 after IUnknown, ID3D12Object, ID3D12DeviceChild.
    let graphics = install_vtable_hook(
        vtable,
        9,
        hooked_LoadGraphicsPipeline as *const () as *mut c_void,
        &ORIGINAL_LOAD_GRAPHICS_PIPELINE,
    );
    let compute = install_vtable_hook(
        vtable,
        10,
        hooked_LoadComputePipeline as *const () as *mut c_void,
        &ORIGINAL_LOAD_COMPUTE_PIPELINE,
    );
    let query: RealQueryInterface = core::mem::transmute(*vtable);
    let mut library1 = ptr::null_mut();
    let extension_hooks = if query(library, &IID_ID3D12_PIPELINE_LIBRARY1, &mut library1) >= 0
        && !library1.is_null()
    {
        let vtable1 = *(library1 as *mut *mut *mut c_void);
        let graphics1 = install_vtable_hook(
            vtable1,
            9,
            hooked_LoadGraphicsPipeline as *const () as *mut c_void,
            &ORIGINAL_LOAD_GRAPHICS_PIPELINE,
        );
        let compute1 = install_vtable_hook(
            vtable1,
            10,
            hooked_LoadComputePipeline as *const () as *mut c_void,
            &ORIGINAL_LOAD_COMPUTE_PIPELINE,
        );
        // ID3D12PipelineLibrary1 appends LoadPipeline at vtable slot 13.
        let stream1 = install_vtable_hook(
            vtable1,
            13,
            hooked_LoadPipeline as *const () as *mut c_void,
            &ORIGINAL_LOAD_PIPELINE,
        );
        let release: RealRelease = core::mem::transmute(*vtable1.add(2));
        let _ = release(library1);
        graphics1 && compute1 && stream1
    } else {
        false
    };
    append_log(if extension_hooks {
        b"wrapper_pipeline_library1_stream_hook=installed\r\n"
    } else {
        b"wrapper_pipeline_library1_stream_hook=unavailable\r\n"
    });
    graphics && compute
}

unsafe fn install_device2_pipeline_stream_hook(device: *mut c_void) -> bool {
    if device.is_null() {
        return false;
    }
    let base_vtable = *(device as *mut *mut *mut c_void);
    if base_vtable.is_null() {
        return false;
    }
    let query: RealQueryInterface = core::mem::transmute(*base_vtable);
    let mut device2 = ptr::null_mut();
    if query(device, &IID_ID3D12_DEVICE2, &mut device2) < 0 || device2.is_null() {
        append_log(b"wrapper_device2_stream_hook=unavailable\r\n");
        return false;
    }
    let vtable2 = *(device2 as *mut *mut *mut c_void);
    let inherited_hooks = install_pipeline_hooks(device2);
    // ID3D12Device2 appends CreatePipelineState after ID3D12Device1's slots.
    let stream_hook = install_vtable_hook(
        vtable2,
        47,
        hooked_CreatePipelineState as *const () as *mut c_void,
        &ORIGINAL_CREATE_PIPELINE_STATE,
    );
    let release: RealRelease = core::mem::transmute(*vtable2.add(2));
    let _ = release(device2);
    let installed = inherited_hooks && stream_hook;
    append_log(if installed {
        b"wrapper_device2_stream_hook=installed\r\n"
    } else {
        b"wrapper_device2_stream_hook=failed\r\n"
    });
    installed
}

unsafe fn install_device1_pipeline_library_hook(device: *mut c_void) -> bool {
    if device.is_null() {
        return false;
    }
    let base_vtable = *(device as *mut *mut *mut c_void);
    if base_vtable.is_null() {
        return false;
    }
    let query: RealQueryInterface = core::mem::transmute(*base_vtable);
    let mut device1 = ptr::null_mut();
    if query(device, &IID_ID3D12_DEVICE1, &mut device1) < 0 || device1.is_null() {
        return false;
    }
    let device1_vtable = *(device1 as *mut *mut *mut c_void);
    let device_hooks = install_pipeline_hooks(device1);
    // ID3D12Device1 appends CreatePipelineLibrary at vtable slot 44.
    let library_factory = install_vtable_hook(
        device1_vtable,
        44,
        hooked_CreatePipelineLibrary as *const () as *mut c_void,
        &ORIGINAL_CREATE_PIPELINE_LIBRARY,
    );
    let stream_hook = install_device2_pipeline_stream_hook(device);
    let release: RealRelease = core::mem::transmute(*device1_vtable.add(2));
    let _ = release(device1);
    device_hooks && library_factory && stream_hook
}

#[no_mangle]
pub unsafe extern "system" fn D3D12CreateDevice(
    adapter: *mut c_void,
    minimum_feature_level: u32,
    iid: *const Guid,
    output: *mut *mut c_void,
) -> HResult {
    let module = get_system_module();
    if module.is_null() { return 0x80004005u32 as i32; }
    let proc = GetProcAddress(module, b"D3D12CreateDevice\0".as_ptr());
    if proc.is_null() {
        return 0x80004005u32 as i32;
    }
    let create: RealD3D12CreateDevice = core::mem::transmute(proc);
    let hr = create(adapter, minimum_feature_level, iid, output);
    if hr >= 0 && !output.is_null() {
        let installed = install_pipeline_hooks(*output);
        let library_hook = install_device1_pipeline_library_hook(*output);
        let status: &[u8] = if installed && library_hook {
            b"wrapper_hooks=graphics+compute+library+device2-stream installed\r\n"
        } else {
            b"wrapper_hooks=partial-or-failed\r\n"
        };
        append_log(status);
    }
    hr
}

#[no_mangle]
pub unsafe extern "system" fn D3D12GetInterface(
    class_id: *const Guid,
    iid: *const Guid,
    output: *mut *mut c_void,
) -> HResult {
    let module = get_system_module();
    if module.is_null() { return 0x80004005u32 as i32; }
    let proc = GetProcAddress(module, b"D3D12GetInterface\0".as_ptr());
    if proc.is_null() { return 0x80004005u32 as i32; }
    let call: RealD3D12GetInterface = core::mem::transmute(proc);
    let hr = call(class_id, iid, output);
    if hr >= 0 && !output.is_null() {
        let installed = install_factory_hook(*output);
        let status: &[u8] = if installed {
            b"wrapper_factory_hook=installed\r\n"
        } else {
            b"wrapper_factory_hook=not_applicable\r\n"
        };
        append_log(status);
    }
    hr
}

#[no_mangle]
pub unsafe extern "system" fn D3D12SerializeRootSignature(
    desc: *const c_void,
    version: u32,
    blob: *mut *mut c_void,
    error_blob: *mut *mut c_void,
) -> HResult {
    let module = get_system_module();
    if module.is_null() { return 0x80004005u32 as i32; }
    let proc = GetProcAddress(module, b"D3D12SerializeRootSignature\0".as_ptr());
    if proc.is_null() { return 0x80004005u32 as i32; }
    let call: RealD3D12SerializeRootSignature = core::mem::transmute(proc);
    call(desc, version, blob, error_blob)
}

#[no_mangle]
pub unsafe extern "system" fn D3D12SerializeVersionedRootSignature(
    desc: *const c_void,
    blob: *mut *mut c_void,
    error_blob: *mut *mut c_void,
) -> HResult {
    let module = get_system_module();
    if module.is_null() { return 0x80004005u32 as i32; }
    let proc = GetProcAddress(module, b"D3D12SerializeVersionedRootSignature\0".as_ptr());
    if proc.is_null() { return 0x80004005u32 as i32; }
    let call: RealD3D12SerializeVersionedRootSignature = core::mem::transmute(proc);
    call(desc, blob, error_blob)
}

