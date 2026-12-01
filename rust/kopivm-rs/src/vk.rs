//! Vulkan backend through `dlopen`, mirroring `vm/gfx_vk.inc`.
//!
//! The C backend declares its own minimal Vulkan structs and resolves every
//! entry point at run time. This port keeps the same layout, the same call
//! order and the same fallbacks, including the offscreen target used when the
//! program passes `surface = 0` and no host window exists.
//!
//! Only the offscreen path is functional on desktop: the onscreen path needs
//! `vkCreateAndroidSurfaceKHR`, exactly like the C backend, so a prepared host
//! window makes `vkInit` fail on Linux.

use std::ffi::{c_char, c_void, CString};
use std::sync::{Mutex, MutexGuard, OnceLock};

use crate::dl::{func, Lib};
use crate::host;

type VkResult = i32;
const VK_SUCCESS: VkResult = 0;
const VK_WHOLE_SIZE: u64 = u64::MAX;

const VKS_APPLICATION_INFO: u32 = 0;
const VKS_INSTANCE_CREATE_INFO: u32 = 1;
const VKS_DEVICE_QUEUE_CREATE_INFO: u32 = 2;
const VKS_DEVICE_CREATE_INFO: u32 = 3;
const VKS_SUBMIT_INFO: u32 = 4;
const VKS_MEMORY_ALLOCATE_INFO: u32 = 5;
const VKS_BUFFER_CREATE_INFO: u32 = 12;
const VKS_IMAGE_CREATE_INFO: u32 = 14;
const VKS_IMAGE_VIEW_CREATE_INFO: u32 = 15;
const VKS_SHADER_MODULE_CREATE_INFO: u32 = 16;
const VKS_PIPELINE_SHADER_STAGE_CREATE_INFO: u32 = 18;
const VKS_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO: u32 = 19;
const VKS_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO: u32 = 20;
const VKS_PIPELINE_VIEWPORT_STATE_CREATE_INFO: u32 = 22;
const VKS_PIPELINE_RASTERIZATION_STATE_CREATE_INFO: u32 = 23;
const VKS_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO: u32 = 24;
const VKS_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO: u32 = 26;
const VKS_PIPELINE_DYNAMIC_STATE_CREATE_INFO: u32 = 27;
const VKS_GRAPHICS_PIPELINE_CREATE_INFO: u32 = 28;
const VKS_PIPELINE_LAYOUT_CREATE_INFO: u32 = 30;
const VKS_SAMPLER_CREATE_INFO: u32 = 31;
const VKS_DESCRIPTOR_SET_LAYOUT_CREATE_INFO: u32 = 32;
const VKS_DESCRIPTOR_POOL_CREATE_INFO: u32 = 33;
const VKS_DESCRIPTOR_SET_ALLOCATE_INFO: u32 = 34;
const VKS_WRITE_DESCRIPTOR_SET: u32 = 35;
const VKS_FRAMEBUFFER_CREATE_INFO: u32 = 37;
const VKS_RENDER_PASS_CREATE_INFO: u32 = 38;
const VKS_COMMAND_POOL_CREATE_INFO: u32 = 39;
const VKS_COMMAND_BUFFER_ALLOCATE_INFO: u32 = 40;
const VKS_COMMAND_BUFFER_BEGIN_INFO: u32 = 42;
const VKS_RENDER_PASS_BEGIN_INFO: u32 = 43;
const VKS_IMAGE_MEMORY_BARRIER: u32 = 45;

const VK_FORMAT_R8G8B8A8_UNORM: u32 = 37;

const VK_IMAGE_TILING_OPTIMAL: u32 = 0;
const VK_IMAGE_USAGE_TRANSFER_SRC: u32 = 0x1;
const VK_IMAGE_USAGE_TRANSFER_DST: u32 = 0x2;
const VK_IMAGE_USAGE_SAMPLED: u32 = 0x4;
const VK_IMAGE_USAGE_COLOR_ATTACHMENT: u32 = 0x10;
const VK_SHARING_MODE_EXCLUSIVE: u32 = 0;
const VK_IMAGE_LAYOUT_UNDEFINED: u32 = 0;
const VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL: u32 = 5;
const VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL: u32 = 6;
const VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL: u32 = 7;
const VK_IMAGE_VIEW_TYPE_2D: u32 = 1;
const VK_IMAGE_ASPECT_COLOR_BIT: u32 = 1;
const VK_IMAGE_TYPE_2D: u32 = 0;
const VK_SAMPLE_COUNT_1_BIT: u32 = 1;

const VK_BUFFER_USAGE_TRANSFER_SRC: u32 = 0x1;
const VK_BUFFER_USAGE_TRANSFER_DST: u32 = 0x2;
const VK_BUFFER_USAGE_INDEX: u32 = 0x40;
const VK_BUFFER_USAGE_VERTEX: u32 = 0x80;

const VK_MEMORY_PROPERTY_DEVICE_LOCAL: u32 = 0x1;
const VK_MEMORY_PROPERTY_HOST_VISIBLE: u32 = 0x2;
const VK_MEMORY_PROPERTY_HOST_COHERENT: u32 = 0x4;

const VK_ATTACHMENT_LOAD_OP_LOAD: u32 = 0;
const VK_ATTACHMENT_LOAD_OP_CLEAR: u32 = 1;
const VK_ATTACHMENT_STORE_OP_STORE: u32 = 0;

const VK_PIPELINE_BIND_POINT_GRAPHICS: u32 = 0;
const VK_PIPELINE_STAGE_TOP_OF_PIPE: u32 = 0x1;
const VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT: u32 = 0x400;
const VK_PIPELINE_STAGE_FRAGMENT_SHADER: u32 = 0x10;
const VK_PIPELINE_STAGE_TRANSFER: u32 = 0x1000;
const VK_ACCESS_COLOR_ATTACHMENT_WRITE: u32 = 0x400;
const VK_ACCESS_SHADER_READ: u32 = 0x20;
const VK_ACCESS_TRANSFER_WRITE: u32 = 0x200;
const VK_ACCESS_TRANSFER_READ: u32 = 0x80;

const VK_SHADER_STAGE_VERTEX: u32 = 0x1;
const VK_SHADER_STAGE_FRAGMENT: u32 = 0x10;
const VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST: u32 = 3;
const VK_POLYGON_MODE_FILL: u32 = 0;
const VK_CULL_MODE_NONE: u32 = 0;
const VK_FRONT_FACE_COUNTER_CLOCKWISE: u32 = 0;
const VK_BLEND_FACTOR_ONE: u32 = 1;
const VK_BLEND_FACTOR_SRC_ALPHA: u32 = 6;
const VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA: u32 = 7;
const VK_BLEND_OP_ADD: u32 = 0;
const VK_COLOR_COMPONENT_RGBA: u32 = 0xF;
const VK_DYNAMIC_STATE_VIEWPORT: u32 = 0;
const VK_DYNAMIC_STATE_SCISSOR: u32 = 1;
const VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER: u32 = 1;
const VK_FILTER_NEAREST: u32 = 0;
const VK_FILTER_LINEAR: u32 = 1;
const VK_SAMPLER_MIPMAP_MODE_NEAREST: u32 = 0;
const VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE: u32 = 2;
const VK_COMMAND_BUFFER_LEVEL_PRIMARY: u32 = 0;
const VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT: u32 = 0x1;
const VK_QUEUE_GRAPHICS_BIT: u32 = 0x1;
const VK_INDEX_TYPE_UINT32: u32 = 1;

const MAX_BUF: usize = 256;
const MAX_TEX: usize = 64;
const MAX_PIPE: usize = 64;

// ── builtin SPIR-V (verbatim from gfx_vk_spv.inc) ────────────────────

const VERT_SPV: [u32; 338] = [
    0x07230203u32, 0x00010000u32, 0x0008000bu32, 0x0000002bu32, 0x00000000u32, 0x00020011u32,
    0x00000001u32, 0x0006000bu32, 0x00000001u32, 0x4c534c47u32, 0x6474732eu32, 0x3035342eu32,
    0x00000000u32, 0x0003000eu32, 0x00000000u32, 0x00000001u32, 0x000b000fu32, 0x00000000u32,
    0x00000004u32, 0x6e69616du32, 0x00000000u32, 0x0000000du32, 0x00000019u32, 0x00000024u32,
    0x00000025u32, 0x00000027u32, 0x00000029u32, 0x00030003u32, 0x00000002u32, 0x000001c2u32,
    0x00040005u32, 0x00000004u32, 0x6e69616du32, 0x00000000u32, 0x00060005u32, 0x0000000bu32,
    0x505f6c67u32, 0x65567265u32, 0x78657472u32, 0x00000000u32, 0x00060006u32, 0x0000000bu32,
    0x00000000u32, 0x505f6c67u32, 0x7469736fu32, 0x006e6f69u32, 0x00070006u32, 0x0000000bu32,
    0x00000001u32, 0x505f6c67u32, 0x746e696fu32, 0x657a6953u32, 0x00000000u32, 0x00070006u32,
    0x0000000bu32, 0x00000002u32, 0x435f6c67u32, 0x4470696cu32, 0x61747369u32, 0x0065636eu32,
    0x00070006u32, 0x0000000bu32, 0x00000003u32, 0x435f6c67u32, 0x446c6c75u32, 0x61747369u32,
    0x0065636eu32, 0x00030005u32, 0x0000000du32, 0x00000000u32, 0x00030005u32, 0x00000011u32,
    0x00004350u32, 0x00050006u32, 0x00000011u32, 0x00000000u32, 0x6f725075u32, 0x0000006au32,
    0x00030005u32, 0x00000013u32, 0x00006370u32, 0x00040005u32, 0x00000019u32, 0x736f5061u32,
    0x00000000u32, 0x00030005u32, 0x00000024u32, 0x00565576u32, 0x00030005u32, 0x00000025u32,
    0x00565561u32, 0x00040005u32, 0x00000027u32, 0x6c6f4376u32, 0x0000726fu32, 0x00040005u32,
    0x00000029u32, 0x6c6f4361u32, 0x0000726fu32, 0x00030047u32, 0x0000000bu32, 0x00000002u32,
    0x00050048u32, 0x0000000bu32, 0x00000000u32, 0x0000000bu32, 0x00000000u32, 0x00050048u32,
    0x0000000bu32, 0x00000001u32, 0x0000000bu32, 0x00000001u32, 0x00050048u32, 0x0000000bu32,
    0x00000002u32, 0x0000000bu32, 0x00000003u32, 0x00050048u32, 0x0000000bu32, 0x00000003u32,
    0x0000000bu32, 0x00000004u32, 0x00030047u32, 0x00000011u32, 0x00000002u32, 0x00040048u32,
    0x00000011u32, 0x00000000u32, 0x00000005u32, 0x00050048u32, 0x00000011u32, 0x00000000u32,
    0x00000007u32, 0x00000010u32, 0x00050048u32, 0x00000011u32, 0x00000000u32, 0x00000023u32,
    0x00000000u32, 0x00040047u32, 0x00000019u32, 0x0000001eu32, 0x00000000u32, 0x00040047u32,
    0x00000024u32, 0x0000001eu32, 0x00000000u32, 0x00040047u32, 0x00000025u32, 0x0000001eu32,
    0x00000001u32, 0x00040047u32, 0x00000027u32, 0x0000001eu32, 0x00000001u32, 0x00040047u32,
    0x00000029u32, 0x0000001eu32, 0x00000002u32, 0x00020013u32, 0x00000002u32, 0x00030021u32,
    0x00000003u32, 0x00000002u32, 0x00030016u32, 0x00000006u32, 0x00000020u32, 0x00040017u32,
    0x00000007u32, 0x00000006u32, 0x00000004u32, 0x00040015u32, 0x00000008u32, 0x00000020u32,
    0x00000000u32, 0x0004002bu32, 0x00000008u32, 0x00000009u32, 0x00000001u32, 0x0004001cu32,
    0x0000000au32, 0x00000006u32, 0x00000009u32, 0x0006001eu32, 0x0000000bu32, 0x00000007u32,
    0x00000006u32, 0x0000000au32, 0x0000000au32, 0x00040020u32, 0x0000000cu32, 0x00000003u32,
    0x0000000bu32, 0x0004003bu32, 0x0000000cu32, 0x0000000du32, 0x00000003u32, 0x00040015u32,
    0x0000000eu32, 0x00000020u32, 0x00000001u32, 0x0004002bu32, 0x0000000eu32, 0x0000000fu32,
    0x00000000u32, 0x00040018u32, 0x00000010u32, 0x00000007u32, 0x00000004u32, 0x0003001eu32,
    0x00000011u32, 0x00000010u32, 0x00040020u32, 0x00000012u32, 0x00000009u32, 0x00000011u32,
    0x0004003bu32, 0x00000012u32, 0x00000013u32, 0x00000009u32, 0x00040020u32, 0x00000014u32,
    0x00000009u32, 0x00000010u32, 0x00040017u32, 0x00000017u32, 0x00000006u32, 0x00000002u32,
    0x00040020u32, 0x00000018u32, 0x00000001u32, 0x00000017u32, 0x0004003bu32, 0x00000018u32,
    0x00000019u32, 0x00000001u32, 0x0004002bu32, 0x00000006u32, 0x0000001bu32, 0x00000000u32,
    0x0004002bu32, 0x00000006u32, 0x0000001cu32, 0x3f800000u32, 0x00040020u32, 0x00000021u32,
    0x00000003u32, 0x00000007u32, 0x00040020u32, 0x00000023u32, 0x00000003u32, 0x00000017u32,
    0x0004003bu32, 0x00000023u32, 0x00000024u32, 0x00000003u32, 0x0004003bu32, 0x00000018u32,
    0x00000025u32, 0x00000001u32, 0x0004003bu32, 0x00000021u32, 0x00000027u32, 0x00000003u32,
    0x00040020u32, 0x00000028u32, 0x00000001u32, 0x00000007u32, 0x0004003bu32, 0x00000028u32,
    0x00000029u32, 0x00000001u32, 0x00050036u32, 0x00000002u32, 0x00000004u32, 0x00000000u32,
    0x00000003u32, 0x000200f8u32, 0x00000005u32, 0x00050041u32, 0x00000014u32, 0x00000015u32,
    0x00000013u32, 0x0000000fu32, 0x0004003du32, 0x00000010u32, 0x00000016u32, 0x00000015u32,
    0x0004003du32, 0x00000017u32, 0x0000001au32, 0x00000019u32, 0x00050051u32, 0x00000006u32,
    0x0000001du32, 0x0000001au32, 0x00000000u32, 0x00050051u32, 0x00000006u32, 0x0000001eu32,
    0x0000001au32, 0x00000001u32, 0x00070050u32, 0x00000007u32, 0x0000001fu32, 0x0000001du32,
    0x0000001eu32, 0x0000001bu32, 0x0000001cu32, 0x00050091u32, 0x00000007u32, 0x00000020u32,
    0x00000016u32, 0x0000001fu32, 0x00050041u32, 0x00000021u32, 0x00000022u32, 0x0000000du32,
    0x0000000fu32, 0x0003003eu32, 0x00000022u32, 0x00000020u32, 0x0004003du32, 0x00000017u32,
    0x00000026u32, 0x00000025u32, 0x0003003eu32, 0x00000024u32, 0x00000026u32, 0x0004003du32,
    0x00000007u32, 0x0000002au32, 0x00000029u32, 0x0003003eu32, 0x00000027u32, 0x0000002au32,
    0x000100fdu32, 0x00010038u32,
];

const FRAG_SPV: [u32; 164] = [
    0x07230203u32, 0x00010000u32, 0x0008000bu32, 0x00000018u32, 0x00000000u32, 0x00020011u32,
    0x00000001u32, 0x0006000bu32, 0x00000001u32, 0x4c534c47u32, 0x6474732eu32, 0x3035342eu32,
    0x00000000u32, 0x0003000eu32, 0x00000000u32, 0x00000001u32, 0x0008000fu32, 0x00000004u32,
    0x00000004u32, 0x6e69616du32, 0x00000000u32, 0x00000009u32, 0x00000011u32, 0x00000015u32,
    0x00030010u32, 0x00000004u32, 0x00000007u32, 0x00030003u32, 0x00000002u32, 0x000001c2u32,
    0x00040005u32, 0x00000004u32, 0x6e69616du32, 0x00000000u32, 0x00050005u32, 0x00000009u32,
    0x4374756fu32, 0x726f6c6fu32, 0x00000000u32, 0x00040005u32, 0x0000000du32, 0x78655475u32,
    0x00000000u32, 0x00030005u32, 0x00000011u32, 0x00565576u32, 0x00040005u32, 0x00000015u32,
    0x6c6f4376u32, 0x0000726fu32, 0x00040047u32, 0x00000009u32, 0x0000001eu32, 0x00000000u32,
    0x00040047u32, 0x0000000du32, 0x00000021u32, 0x00000000u32, 0x00040047u32, 0x0000000du32,
    0x00000022u32, 0x00000000u32, 0x00040047u32, 0x00000011u32, 0x0000001eu32, 0x00000000u32,
    0x00040047u32, 0x00000015u32, 0x0000001eu32, 0x00000001u32, 0x00020013u32, 0x00000002u32,
    0x00030021u32, 0x00000003u32, 0x00000002u32, 0x00030016u32, 0x00000006u32, 0x00000020u32,
    0x00040017u32, 0x00000007u32, 0x00000006u32, 0x00000004u32, 0x00040020u32, 0x00000008u32,
    0x00000003u32, 0x00000007u32, 0x0004003bu32, 0x00000008u32, 0x00000009u32, 0x00000003u32,
    0x00090019u32, 0x0000000au32, 0x00000006u32, 0x00000001u32, 0x00000000u32, 0x00000000u32,
    0x00000000u32, 0x00000001u32, 0x00000000u32, 0x0003001bu32, 0x0000000bu32, 0x0000000au32,
    0x00040020u32, 0x0000000cu32, 0x00000000u32, 0x0000000bu32, 0x0004003bu32, 0x0000000cu32,
    0x0000000du32, 0x00000000u32, 0x00040017u32, 0x0000000fu32, 0x00000006u32, 0x00000002u32,
    0x00040020u32, 0x00000010u32, 0x00000001u32, 0x0000000fu32, 0x0004003bu32, 0x00000010u32,
    0x00000011u32, 0x00000001u32, 0x00040020u32, 0x00000014u32, 0x00000001u32, 0x00000007u32,
    0x0004003bu32, 0x00000014u32, 0x00000015u32, 0x00000001u32, 0x00050036u32, 0x00000002u32,
    0x00000004u32, 0x00000000u32, 0x00000003u32, 0x000200f8u32, 0x00000005u32, 0x0004003du32,
    0x0000000bu32, 0x0000000eu32, 0x0000000du32, 0x0004003du32, 0x0000000fu32, 0x00000012u32,
    0x00000011u32, 0x00050057u32, 0x00000007u32, 0x00000013u32, 0x0000000eu32, 0x00000012u32,
    0x0004003du32, 0x00000007u32, 0x00000016u32, 0x00000015u32, 0x00050085u32, 0x00000007u32,
    0x00000017u32, 0x00000013u32, 0x00000016u32, 0x0003003eu32, 0x00000009u32, 0x00000017u32,
    0x000100fdu32, 0x00010038u32,
];

// ── structs (layout identical to the declarations in gfx_vk.inc) ─────

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Extent3D {
    width: u32,
    height: u32,
    depth: u32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Extent2D {
    width: u32,
    height: u32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Offset3D {
    x: i32,
    y: i32,
    z: i32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Offset2D {
    x: i32,
    y: i32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Rect2D {
    offset: Offset2D,
    extent: Extent2D,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Viewport {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    min_depth: f32,
    max_depth: f32,
}

#[repr(C)]
struct ApplicationInfo {
    s_type: u32,
    p_next: *const c_void,
    app_name: *const c_char,
    application_version: u32,
    engine_name: *const c_char,
    engine_version: u32,
    api_version: u32,
}

#[repr(C)]
struct InstanceCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    p_application_info: *const ApplicationInfo,
    enabled_layer_count: u32,
    pp_enabled_layer_names: *const *const c_char,
    enabled_extension_count: u32,
    pp_enabled_extension_names: *const *const c_char,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct QueueFamilyProperties {
    queue_flags: u32,
    queue_count: u32,
    timestamp_valid_bits: u32,
    granularity: Extent3D,
}

#[repr(C)]
struct DeviceQueueCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    queue_family_index: u32,
    queue_count: u32,
    p_queue_priorities: *const f32,
}

#[repr(C)]
struct DeviceCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    queue_create_info_count: u32,
    p_queue_create_infos: *const DeviceQueueCreateInfo,
    enabled_layer_count: u32,
    pp_enabled_layer_names: *const *const c_char,
    enabled_extension_count: u32,
    pp_enabled_extension_names: *const *const c_char,
    p_enabled_features: *const c_void,
}

#[repr(C)]
struct MemoryAllocateInfo {
    s_type: u32,
    p_next: *const c_void,
    allocation_size: u64,
    memory_type_index: u32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct MemoryRequirements {
    size: u64,
    alignment: u64,
    memory_type_bits: u32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct MemoryType {
    property_flags: u32,
    heap_index: u32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct MemoryHeap {
    size: u64,
    flags: u32,
}

#[repr(C)]
struct PhysicalDeviceMemoryProperties {
    memory_type_count: u32,
    memory_types: [MemoryType; 32],
    memory_heap_count: u32,
    memory_heaps: [MemoryHeap; 16],
}

#[repr(C)]
struct BufferCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    size: u64,
    usage: u32,
    sharing_mode: u32,
    queue_family_index_count: u32,
    p_queue_family_indices: *const u32,
}

#[repr(C)]
struct ImageCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    image_type: u32,
    format: u32,
    extent: Extent3D,
    mip_levels: u32,
    array_layers: u32,
    samples: u32,
    tiling: u32,
    usage: u32,
    sharing_mode: u32,
    queue_family_index_count: u32,
    p_queue_family_indices: *const u32,
    initial_layout: u32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct ImageSubresourceRange {
    aspect_mask: u32,
    base_mip_level: u32,
    level_count: u32,
    base_array_layer: u32,
    layer_count: u32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct ComponentMapping {
    r: u32,
    g: u32,
    b: u32,
    a: u32,
}

#[repr(C)]
struct ImageViewCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    image: u64,
    view_type: u32,
    format: u32,
    components: ComponentMapping,
    subresource_range: ImageSubresourceRange,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct AttachmentDescription {
    flags: u32,
    format: u32,
    samples: u32,
    load_op: u32,
    store_op: u32,
    stencil_load_op: u32,
    stencil_store_op: u32,
    initial_layout: u32,
    final_layout: u32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct AttachmentReference {
    attachment: u32,
    layout: u32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct SubpassDescription {
    flags: u32,
    pipeline_bind_point: u32,
    input_attachment_count: u32,
    p_input_attachments: *const AttachmentReference,
    color_attachment_count: u32,
    p_color_attachments: *const AttachmentReference,
    p_resolve_attachments: *const AttachmentReference,
    p_depth_stencil_attachment: *const AttachmentReference,
    preserve_attachment_count: u32,
    p_preserve_attachments: *const u32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct SubpassDependency {
    src_subpass: u32,
    dst_subpass: u32,
    src_stage_mask: u32,
    dst_stage_mask: u32,
    src_access_mask: u32,
    dst_access_mask: u32,
    dependency_flags: u32,
}

#[repr(C)]
struct RenderPassCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    attachment_count: u32,
    p_attachments: *const AttachmentDescription,
    subpass_count: u32,
    p_subpasses: *const SubpassDescription,
    dependency_count: u32,
    p_dependencies: *const SubpassDependency,
}

#[repr(C)]
struct FramebufferCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    render_pass: u64,
    attachment_count: u32,
    p_attachments: *const u64,
    width: u32,
    height: u32,
    layers: u32,
}

#[repr(C)]
struct CommandPoolCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    queue_family_index: u32,
}

#[repr(C)]
struct CommandBufferAllocateInfo {
    s_type: u32,
    p_next: *const c_void,
    cmd_pool: u64,
    level: u32,
    count: u32,
}

#[repr(C)]
struct CommandBufferBeginInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    p_inheritance_info: *const c_void,
}

#[repr(C)]
struct RenderPassBeginInfo {
    s_type: u32,
    p_next: *const c_void,
    render_pass: u64,
    framebuffer: u64,
    render_area: Rect2D,
    clear_value_count: u32,
    p_clear_values: *const [f32; 4],
}

#[repr(C)]
struct SubmitInfo {
    s_type: u32,
    p_next: *const c_void,
    wait_count: u32,
    p_wait: *const u64,
    p_wait_stage: *const u32,
    cmd_count: u32,
    p_cmds: *const u64,
    signal_count: u32,
    p_signal: *const u64,
}

#[repr(C)]
struct ShaderModuleCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    code_size: usize,
    p_code: *const u32,
}

#[repr(C)]
struct PipelineShaderStageCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    stage: u32,
    module: u64,
    p_name: *const c_char,
    p_spec: *const c_void,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct VertexInputBindingDescription {
    binding: u32,
    stride: u32,
    input_rate: u32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct VertexInputAttributeDescription {
    location: u32,
    binding: u32,
    format: u32,
    offset: u32,
}

#[repr(C)]
struct PipelineVertexInputStateCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    binding_count: u32,
    p_bindings: *const VertexInputBindingDescription,
    attr_count: u32,
    p_attrs: *const VertexInputAttributeDescription,
}

#[repr(C)]
struct PipelineInputAssemblyStateCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    topology: u32,
    primitive_restart_enable: u32,
}

#[repr(C)]
struct PipelineViewportStateCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    viewport_count: u32,
    p_viewports: *const Viewport,
    scissor_count: u32,
    p_scissors: *const Rect2D,
}

#[repr(C)]
struct PipelineRasterizationStateCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    depth_clamp_enable: u32,
    rasterizer_discard_enable: u32,
    polygon_mode: u32,
    cull_mode: u32,
    front_face: u32,
    depth_bias_enable: u32,
    depth_bias_constant_factor: f32,
    depth_bias_clamp: f32,
    depth_bias_slope_factor: f32,
    line_width: f32,
}

#[repr(C)]
struct PipelineMultisampleStateCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    rasterization_samples: u32,
    sample_shading_enable: u32,
    min_sample_shading: f32,
    p_sample_mask: *const c_void,
    alpha_to_coverage_enable: u32,
    alpha_to_one_enable: u32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct PipelineColorBlendAttachmentState {
    blend_enable: u32,
    src_color_blend_factor: u32,
    dst_color_blend_factor: u32,
    color_blend_op: u32,
    src_alpha_blend_factor: u32,
    dst_alpha_blend_factor: u32,
    alpha_blend_op: u32,
    color_write_mask: u32,
}

#[repr(C)]
struct PipelineColorBlendStateCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    logic_op_enable: u32,
    logic_op: u32,
    attachment_count: u32,
    p_attachments: *const PipelineColorBlendAttachmentState,
    blend_constants: [f32; 4],
}

#[repr(C)]
struct PipelineDynamicStateCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    dynamic_state_count: u32,
    p_dynamic_states: *const u32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct PushConstantRange {
    stage_flags: u32,
    offset: u32,
    size: u32,
}

#[repr(C)]
struct PipelineLayoutCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    set_layout_count: u32,
    p_set_layouts: *const u64,
    push_range_count: u32,
    p_push_ranges: *const PushConstantRange,
}

#[repr(C)]
struct GraphicsPipelineCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    stage_count: u32,
    p_stages: *const PipelineShaderStageCreateInfo,
    p_vertex_input: *const PipelineVertexInputStateCreateInfo,
    p_input_assembly: *const PipelineInputAssemblyStateCreateInfo,
    p_tessellation: *const c_void,
    p_viewport: *const PipelineViewportStateCreateInfo,
    p_raster: *const PipelineRasterizationStateCreateInfo,
    p_multisample: *const PipelineMultisampleStateCreateInfo,
    p_depth_stencil: *const c_void,
    p_color_blend: *const PipelineColorBlendStateCreateInfo,
    p_dynamic: *const PipelineDynamicStateCreateInfo,
    layout: u64,
    render_pass: u64,
    subpass: u32,
    base_pipeline: u64,
    base_pipeline_index: i32,
}

#[repr(C)]
struct DescriptorSetLayoutBinding {
    binding: u32,
    descriptor_type: u32,
    descriptor_count: u32,
    stage_flags: u32,
    p_immutable_samplers: *const c_void,
}

#[repr(C)]
struct DescriptorSetLayoutCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    binding_count: u32,
    p_bindings: *const DescriptorSetLayoutBinding,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct DescriptorPoolSize {
    ty: u32,
    descriptor_count: u32,
}

#[repr(C)]
struct DescriptorPoolCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    max_sets: u32,
    pool_size_count: u32,
    p_pool_sizes: *const DescriptorPoolSize,
}

#[repr(C)]
struct DescriptorSetAllocateInfo {
    s_type: u32,
    p_next: *const c_void,
    pool: u64,
    set_count: u32,
    p_set_layouts: *const u64,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct DescriptorImageInfo {
    sampler: u64,
    image_view: u64,
    image_layout: u32,
}

#[repr(C)]
struct WriteDescriptorSet {
    s_type: u32,
    p_next: *const c_void,
    dst_set: u64,
    dst_binding: u32,
    dst_array_element: u32,
    descriptor_count: u32,
    descriptor_type: u32,
    p_image_info: *const DescriptorImageInfo,
    p_buffer_info: *const c_void,
    p_texel_buffer_view: *const u64,
}

#[repr(C)]
struct SamplerCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    mag_filter: u32,
    min_filter: u32,
    mipmap_mode: u32,
    address_mode_u: u32,
    address_mode_v: u32,
    address_mode_w: u32,
    mip_lod_bias: f32,
    anisotropy_enable: u32,
    max_anisotropy: f32,
    compare_enable: u32,
    compare_op: u32,
    min_lod: f32,
    max_lod: f32,
    border_color: u32,
    unnormalized_coordinates: u32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct ImageSubresourceLayers {
    aspect_mask: u32,
    mip_level: u32,
    base_array_layer: u32,
    layer_count: u32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct BufferImageCopy {
    buffer_offset: u64,
    buffer_row_length: u32,
    buffer_image_height: u32,
    image_subresource: ImageSubresourceLayers,
    image_offset: Offset3D,
    image_extent: Extent3D,
}

#[repr(C)]
struct ImageMemoryBarrier {
    s_type: u32,
    p_next: *const c_void,
    src_access_mask: u32,
    dst_access_mask: u32,
    old_layout: u32,
    new_layout: u32,
    src_queue_family_index: u32,
    dst_queue_family_index: u32,
    image: u64,
    subresource_range: ImageSubresourceRange,
}

// ── function table ───────────────────────────────────────────────────

#[allow(clippy::struct_field_names)]
struct Api {
    lib: Lib,
    create_instance: unsafe extern "C" fn(*const InstanceCreateInfo, *const c_void, *mut u64) -> VkResult,
    enumerate_physical_devices:
        unsafe extern "C" fn(u64, *mut u32, *mut u64) -> VkResult,
    get_physical_device_queue_family_properties:
        unsafe extern "C" fn(u64, *mut u32, *mut QueueFamilyProperties),
    get_physical_device_memory_properties:
        unsafe extern "C" fn(u64, *mut PhysicalDeviceMemoryProperties),
    create_device:
        unsafe extern "C" fn(u64, *const DeviceCreateInfo, *const c_void, *mut u64) -> VkResult,
    get_device_queue: unsafe extern "C" fn(u64, u32, u32, *mut u64),
    destroy_instance: unsafe extern "C" fn(u64, *const c_void),
    destroy_device: unsafe extern "C" fn(u64, *const c_void),
    get_device_proc_addr: unsafe extern "C" fn(u64, *const c_char) -> *mut c_void,
    dev: Option<Dev>,
}

/// Device-level entry points, resolved once the `VkDevice` exists.
macro_rules! dev_api {
    ($( $field:ident : $name:literal : $ty:ty ),* $(,)?) => {
        #[allow(clippy::struct_field_names)]
        struct Dev { $( $field: $ty, )* }

        // SAFETY: the table only holds C function pointers.
        unsafe impl Send for Dev {}
        // SAFETY: see above.
        unsafe impl Sync for Dev {}

        fn load_device(api: &Api, dev: u64) -> Option<Dev> {
            Some(Dev { $(
                $field: {
                    let p = api.dev_sym(dev, $name)?;
                    // SAFETY: Vulkan device API signature.
                    unsafe { func::<$ty>(p) }
                },
            )* })
        }
    };
}

dev_api! {
    device_wait_idle: "vkDeviceWaitIdle": unsafe extern "C" fn(u64) -> VkResult,
    create_command_pool: "vkCreateCommandPool": unsafe extern "C" fn(u64, *const CommandPoolCreateInfo, *const c_void, *mut u64) -> VkResult,
    destroy_command_pool: "vkDestroyCommandPool": unsafe extern "C" fn(u64, u64, *const c_void),
    reset_command_pool: "vkResetCommandPool": unsafe extern "C" fn(u64, u64, u32) -> VkResult,
    allocate_command_buffers: "vkAllocateCommandBuffers": unsafe extern "C" fn(u64, *const CommandBufferAllocateInfo, *mut u64) -> VkResult,
    begin_command_buffer: "vkBeginCommandBuffer": unsafe extern "C" fn(u64, *const CommandBufferBeginInfo) -> VkResult,
    end_command_buffer: "vkEndCommandBuffer": unsafe extern "C" fn(u64) -> VkResult,
    cmd_pipeline_barrier: "vkCmdPipelineBarrier": unsafe extern "C" fn(u64, u32, u32, u32, u32, *const c_void, u32, *const c_void, u32, *const ImageMemoryBarrier),
    queue_submit: "vkQueueSubmit": unsafe extern "C" fn(u64, u32, *const SubmitInfo, u64) -> VkResult,
    queue_wait_idle: "vkQueueWaitIdle": unsafe extern "C" fn(u64) -> VkResult,
    create_buffer: "vkCreateBuffer": unsafe extern "C" fn(u64, *const BufferCreateInfo, *const c_void, *mut u64) -> VkResult,
    destroy_buffer: "vkDestroyBuffer": unsafe extern "C" fn(u64, u64, *const c_void),
    get_buffer_memory_requirements: "vkGetBufferMemoryRequirements": unsafe extern "C" fn(u64, u64, *mut MemoryRequirements),
    allocate_memory: "vkAllocateMemory": unsafe extern "C" fn(u64, *const MemoryAllocateInfo, *const c_void, *mut u64) -> VkResult,
    free_memory: "vkFreeMemory": unsafe extern "C" fn(u64, u64, *const c_void),
    bind_buffer_memory: "vkBindBufferMemory": unsafe extern "C" fn(u64, u64, u64, u64) -> VkResult,
    map_memory: "vkMapMemory": unsafe extern "C" fn(u64, u64, u64, u64, u32, *mut *mut c_void) -> VkResult,
    unmap_memory: "vkUnmapMemory": unsafe extern "C" fn(u64, u64),
    create_image: "vkCreateImage": unsafe extern "C" fn(u64, *const ImageCreateInfo, *const c_void, *mut u64) -> VkResult,
    destroy_image: "vkDestroyImage": unsafe extern "C" fn(u64, u64, *const c_void),
    get_image_memory_requirements: "vkGetImageMemoryRequirements": unsafe extern "C" fn(u64, u64, *mut MemoryRequirements),
    bind_image_memory: "vkBindImageMemory": unsafe extern "C" fn(u64, u64, u64, u64) -> VkResult,
    create_image_view: "vkCreateImageView": unsafe extern "C" fn(u64, *const ImageViewCreateInfo, *const c_void, *mut u64) -> VkResult,
    destroy_image_view: "vkDestroyImageView": unsafe extern "C" fn(u64, u64, *const c_void),
    create_sampler: "vkCreateSampler": unsafe extern "C" fn(u64, *const SamplerCreateInfo, *const c_void, *mut u64) -> VkResult,
    destroy_sampler: "vkDestroySampler": unsafe extern "C" fn(u64, u64, *const c_void),
    create_render_pass: "vkCreateRenderPass": unsafe extern "C" fn(u64, *const RenderPassCreateInfo, *const c_void, *mut u64) -> VkResult,
    destroy_render_pass: "vkDestroyRenderPass": unsafe extern "C" fn(u64, u64, *const c_void),
    create_framebuffer: "vkCreateFramebuffer": unsafe extern "C" fn(u64, *const FramebufferCreateInfo, *const c_void, *mut u64) -> VkResult,
    destroy_framebuffer: "vkDestroyFramebuffer": unsafe extern "C" fn(u64, u64, *const c_void),
    create_shader_module: "vkCreateShaderModule": unsafe extern "C" fn(u64, *const ShaderModuleCreateInfo, *const c_void, *mut u64) -> VkResult,
    destroy_shader_module: "vkDestroyShaderModule": unsafe extern "C" fn(u64, u64, *const c_void),
    create_pipeline_layout: "vkCreatePipelineLayout": unsafe extern "C" fn(u64, *const PipelineLayoutCreateInfo, *const c_void, *mut u64) -> VkResult,
    destroy_pipeline_layout: "vkDestroyPipelineLayout": unsafe extern "C" fn(u64, u64, *const c_void),
    create_graphics_pipelines: "vkCreateGraphicsPipelines": unsafe extern "C" fn(u64, u64, u32, *const GraphicsPipelineCreateInfo, *const c_void, *mut u64) -> VkResult,
    destroy_pipeline: "vkDestroyPipeline": unsafe extern "C" fn(u64, u64, *const c_void),
    create_descriptor_set_layout: "vkCreateDescriptorSetLayout": unsafe extern "C" fn(u64, *const DescriptorSetLayoutCreateInfo, *const c_void, *mut u64) -> VkResult,
    create_descriptor_pool: "vkCreateDescriptorPool": unsafe extern "C" fn(u64, *const DescriptorPoolCreateInfo, *const c_void, *mut u64) -> VkResult,
    allocate_descriptor_sets: "vkAllocateDescriptorSets": unsafe extern "C" fn(u64, *const DescriptorSetAllocateInfo, *mut u64) -> VkResult,
    update_descriptor_sets: "vkUpdateDescriptorSets": unsafe extern "C" fn(u64, u32, *const WriteDescriptorSet, u32, *const c_void),
    cmd_begin_render_pass: "vkCmdBeginRenderPass": unsafe extern "C" fn(u64, *const RenderPassBeginInfo, u32),
    cmd_end_render_pass: "vkCmdEndRenderPass": unsafe extern "C" fn(u64),
    cmd_bind_pipeline: "vkCmdBindPipeline": unsafe extern "C" fn(u64, u32, u64),
    cmd_bind_vertex_buffers: "vkCmdBindVertexBuffers": unsafe extern "C" fn(u64, u32, u32, *const u64, *const u64),
    cmd_bind_index_buffer: "vkCmdBindIndexBuffer": unsafe extern "C" fn(u64, u64, u64, u32),
    cmd_bind_descriptor_sets: "vkCmdBindDescriptorSets": unsafe extern "C" fn(u64, u32, u64, u32, u32, *const u64, u32, *const u32),
    cmd_push_constants: "vkCmdPushConstants": unsafe extern "C" fn(u64, u64, u32, u32, u32, *const c_void),
    cmd_set_viewport: "vkCmdSetViewport": unsafe extern "C" fn(u64, u32, u32, *const Viewport),
    cmd_set_scissor: "vkCmdSetScissor": unsafe extern "C" fn(u64, u32, u32, *const Rect2D),
    cmd_draw_indexed: "vkCmdDrawIndexed": unsafe extern "C" fn(u64, u32, u32, u32, i32, u32),
    cmd_copy_buffer_to_image: "vkCmdCopyBufferToImage": unsafe extern "C" fn(u64, u64, u64, u32, u32, *const BufferImageCopy),
    cmd_copy_image_to_buffer: "vkCmdCopyImageToBuffer": unsafe extern "C" fn(u64, u64, u32, u64, u32, *const BufferImageCopy),
}

// SAFETY: the table only holds C function pointers plus the `dlopen` handle.
unsafe impl Send for Api {}
// SAFETY: see above.
unsafe impl Sync for Api {}

impl Api {
    /// Device-level entry points; only valid once `init` succeeded.
    fn d(&self) -> &Dev {
        self.dev.as_ref().expect("device functions loaded")
    }

    fn load() -> Option<Self> {
        let lib = Lib::open(&["libvulkan.so.1", "libvulkan.so"])?;
        macro_rules! req {
            ($name:literal, $ty:ty) => {{
                // SAFETY: Vulkan loader API signature.
                unsafe { func::<$ty>(lib.sym($name)?) }
            }};
        }
        Some(Self {
            create_instance: req!(
                "vkCreateInstance",
                unsafe extern "C" fn(*const InstanceCreateInfo, *const c_void, *mut u64) -> VkResult
            ),
            enumerate_physical_devices: req!(
                "vkEnumeratePhysicalDevices",
                unsafe extern "C" fn(u64, *mut u32, *mut u64) -> VkResult
            ),
            get_physical_device_queue_family_properties: req!(
                "vkGetPhysicalDeviceQueueFamilyProperties",
                unsafe extern "C" fn(u64, *mut u32, *mut QueueFamilyProperties)
            ),
            get_physical_device_memory_properties: req!(
                "vkGetPhysicalDeviceMemoryProperties",
                unsafe extern "C" fn(u64, *mut PhysicalDeviceMemoryProperties)
            ),
            create_device: req!(
                "vkCreateDevice",
                unsafe extern "C" fn(
                    u64,
                    *const DeviceCreateInfo,
                    *const c_void,
                    *mut u64
                ) -> VkResult
            ),
            get_device_queue: req!(
                "vkGetDeviceQueue",
                unsafe extern "C" fn(u64, u32, u32, *mut u64)
            ),
            destroy_instance: req!("vkDestroyInstance", unsafe extern "C" fn(u64, *const c_void)),
            destroy_device: req!("vkDestroyDevice", unsafe extern "C" fn(u64, *const c_void)),
            get_device_proc_addr: req!(
                "vkGetDeviceProcAddr",
                unsafe extern "C" fn(u64, *const c_char) -> *mut c_void
            ),
            dev: None,
            lib,
        })
    }

    fn dev_sym(&self, dev: u64, name: &str) -> Option<*mut c_void> {
        let cname = CString::new(name).ok()?;
        // SAFETY: resolves through the loader for this device.
        let p = unsafe { (self.get_device_proc_addr)(dev, cname.as_ptr()) };
        if !p.is_null() {
            return Some(p);
        }
        self.lib.sym(name)
    }
}


// ── state ────────────────────────────────────────────────────────────

#[derive(Clone, Copy)]
struct Buf {
    used: bool,
    buf: u64,
    mem: u64,
    map: *mut c_void,
    size: u64,
}

impl Default for Buf {
    fn default() -> Self {
        Self {
            used: false,
            buf: 0,
            mem: 0,
            map: std::ptr::null_mut(),
            size: 0,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Tex {
    used: bool,
    img: u64,
    mem: u64,
    view: u64,
    smp: u64,
    w: i32,
    h: i32,
}

#[derive(Clone, Copy, Default)]
struct Pipe {
    used: bool,
    pipe: u64,
    layout: u64,
    vs: u64,
    fs: u64,
}

struct Vk {
    ready: bool,
    surface: i64,
    width: i32,
    height: i32,
    inst: u64,
    phys: u64,
    dev: u64,
    queue: u64,
    qfam: u32,
    pool: u64,
    pool_up: u64,
    cmd: u64,
    cmd_up: u64,
    target_img: u64,
    target_mem: u64,
    target_view: u64,
    fb: u64,
    rp: u64,
    sampler: u64,
    dsl: u64,
    dpool: u64,
    dset: u64,
    proj: [f32; 16],
    clear: [f32; 4],
    frame_open: bool,
    cur_tex: i32,
    bufs: Vec<Buf>,
    texs: Vec<Tex>,
    pipes: Vec<Pipe>,
}

// SAFETY: every raw Vulkan handle is only used through the module mutex.
unsafe impl Send for Vk {}

impl Vk {
    fn fresh() -> Self {
        Self {
            ready: false,
            surface: 0,
            width: 0,
            height: 0,
            inst: 0,
            phys: 0,
            dev: 0,
            queue: 0,
            qfam: 0,
            pool: 0,
            pool_up: 0,
            cmd: 0,
            cmd_up: 0,
            target_img: 0,
            target_mem: 0,
            target_view: 0,
            fb: 0,
            rp: 0,
            sampler: 0,
            dsl: 0,
            dpool: 0,
            dset: 0,
            proj: [0.0; 16],
            clear: [0.0; 4],
            frame_open: false,
            cur_tex: 0,
            bufs: vec![Buf::default(); MAX_BUF],
            texs: vec![Tex::default(); MAX_TEX],
            pipes: vec![Pipe::default(); MAX_PIPE],
        }
    }
}

fn state() -> MutexGuard<'static, Vk> {
    static STATE: OnceLock<Mutex<Vk>> = OnceLock::new();
    STATE
        .get_or_init(|| Mutex::new(Vk::fresh()))
        .lock()
        .unwrap()
}

fn slot() -> MutexGuard<'static, Option<Api>> {
    static API: OnceLock<Mutex<Option<Api>>> = OnceLock::new();
    API.get_or_init(|| Mutex::new(None)).lock().unwrap()
}

fn ensure_api() -> bool {
    let mut slot = slot();
    if slot.is_none() {
        *slot = Api::load();
    }
    slot.is_some()
}

/// `gfx_vk_available`.
#[must_use]
pub fn available() -> bool {
    ensure_api()
}

// ── small helpers ────────────────────────────────────────────────────

fn z<T>() -> T {
    // SAFETY: every Vulkan create-info struct is plain data whose all-zero
    // state is valid (null pointers, zero counts), same as the C `memset`.
    unsafe { std::mem::zeroed() }
}

fn mem_type(api: &Api, phys: u64, bits: u32, want: u32) -> u32 {
    let mut mp: PhysicalDeviceMemoryProperties = z();
    // SAFETY: writes into local storage for this physical device.
    unsafe { (api.get_physical_device_memory_properties)(phys, &mut mp) };
    for i in 0..mp.memory_type_count.min(32) {
        let t = mp.memory_types[i as usize];
        if bits & (1 << i) != 0 && (t.property_flags & want) == want {
            return i;
        }
    }
    for i in 0..mp.memory_type_count.min(32) {
        if bits & (1 << i) != 0 {
            return i;
        }
    }
    0
}

fn begin(api: &Api, st: &Vk, cmd: u64) -> i32 {
    let pool = if cmd == st.cmd { st.pool } else { st.pool_up };
    // SAFETY: resets the pool that owns `cmd`.
    unsafe { (api.d().reset_command_pool)(st.dev, pool, 0) };
    let mut bi: CommandBufferBeginInfo = z();
    bi.s_type = VKS_COMMAND_BUFFER_BEGIN_INFO;
    bi.flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT;
    // SAFETY: `cmd` was allocated from that pool.
    let r = unsafe { (api.d().begin_command_buffer)(cmd, &bi) };
    i32::from(r != VK_SUCCESS) * -1
}

fn submit(api: &Api, st: &Vk, cmd: u64) -> i32 {
    // SAFETY: closing and submitting the recorded buffer.
    unsafe {
        if (api.d().end_command_buffer)(cmd) != VK_SUCCESS {
            return -1;
        }
        let mut si: SubmitInfo = z();
        si.s_type = VKS_SUBMIT_INFO;
        si.cmd_count = 1;
        si.p_cmds = &cmd;
        if (api.d().queue_submit)(st.queue, 1, &si, 0) != VK_SUCCESS {
            return -1;
        }
        (api.d().queue_wait_idle)(st.queue);
    }
    0
}

#[allow(clippy::too_many_arguments)]
fn barrier(
    api: &Api,
    cmd: u64,
    img: u64,
    src_stage: u32,
    dst_stage: u32,
    src_access: u32,
    dst_access: u32,
    old_layout: u32,
    new_layout: u32,
) {
    let mut b: ImageMemoryBarrier = z();
    b.s_type = VKS_IMAGE_MEMORY_BARRIER;
    b.src_access_mask = src_access;
    b.dst_access_mask = dst_access;
    b.old_layout = old_layout;
    b.new_layout = new_layout;
    b.src_queue_family_index = u32::MAX;
    b.dst_queue_family_index = u32::MAX;
    b.image = img;
    b.subresource_range.aspect_mask = VK_IMAGE_ASPECT_COLOR_BIT;
    b.subresource_range.level_count = 1;
    b.subresource_range.layer_count = 1;
    // SAFETY: pipeline barrier on the recording buffer.
    unsafe {
        (api.d().cmd_pipeline_barrier)(
            cmd,
            src_stage,
            dst_stage,
            0,
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
            1,
            &b,
        );
    }
}

fn image_alloc(api: &Api, st: &Vk, w: u32, h: u32, usage: u32) -> Option<(u64, u64)> {
    let mut ci: ImageCreateInfo = z();
    ci.s_type = VKS_IMAGE_CREATE_INFO;
    ci.image_type = VK_IMAGE_TYPE_2D;
    ci.format = VK_FORMAT_R8G8B8A8_UNORM;
    ci.extent = Extent3D {
        width: w,
        height: h,
        depth: 1,
    };
    ci.mip_levels = 1;
    ci.array_layers = 1;
    ci.samples = VK_SAMPLE_COUNT_1_BIT;
    ci.tiling = VK_IMAGE_TILING_OPTIMAL;
    ci.usage = usage;
    ci.sharing_mode = VK_SHARING_MODE_EXCLUSIVE;
    ci.initial_layout = VK_IMAGE_LAYOUT_UNDEFINED;
    let mut img = 0u64;
    // SAFETY: image creation on this device.
    unsafe {
        if (api.d().create_image)(st.dev, &ci, std::ptr::null(), &mut img) != VK_SUCCESS {
            return None;
        }
        let mut mr: MemoryRequirements = z();
        (api.d().get_image_memory_requirements)(st.dev, img, &mut mr);
        let mut ai: MemoryAllocateInfo = z();
        ai.s_type = VKS_MEMORY_ALLOCATE_INFO;
        ai.allocation_size = mr.size;
        ai.memory_type_index =
            mem_type(api, st.phys, mr.memory_type_bits, VK_MEMORY_PROPERTY_DEVICE_LOCAL);
        let mut mem = 0u64;
        if (api.d().allocate_memory)(st.dev, &ai, std::ptr::null(), &mut mem) != VK_SUCCESS {
            (api.d().destroy_image)(st.dev, img, std::ptr::null());
            return None;
        }
        if (api.d().bind_image_memory)(st.dev, img, mem, 0) != VK_SUCCESS {
            (api.d().free_memory)(st.dev, mem, std::ptr::null());
            (api.d().destroy_image)(st.dev, img, std::ptr::null());
            return None;
        }
        Some((img, mem))
    }
}

fn make_view(api: &Api, st: &Vk, img: u64, fmt: u32) -> Option<u64> {
    let mut ci: ImageViewCreateInfo = z();
    ci.s_type = VKS_IMAGE_VIEW_CREATE_INFO;
    ci.image = img;
    ci.view_type = VK_IMAGE_VIEW_TYPE_2D;
    ci.format = fmt;
    ci.components.r = 0;
    ci.components.g = 1;
    ci.components.b = 2;
    ci.components.a = 3;
    ci.subresource_range.aspect_mask = VK_IMAGE_ASPECT_COLOR_BIT;
    ci.subresource_range.level_count = 1;
    ci.subresource_range.layer_count = 1;
    let mut out = 0u64;
    // SAFETY: view creation for `img`.
    unsafe {
        ((api.d().create_image_view)(st.dev, &ci, std::ptr::null(), &mut out) == VK_SUCCESS)
            .then_some(out)
    }
}

fn render_pass(api: &Api, st: &Vk, fmt: u32, window: bool) -> Option<u64> {
    let mut att: AttachmentDescription = z();
    att.format = fmt;
    att.samples = VK_SAMPLE_COUNT_1_BIT;
    att.load_op = VK_ATTACHMENT_LOAD_OP_CLEAR;
    att.store_op = VK_ATTACHMENT_STORE_OP_STORE;
    att.stencil_load_op = VK_ATTACHMENT_LOAD_OP_LOAD;
    att.stencil_store_op = VK_ATTACHMENT_STORE_OP_STORE;
    att.initial_layout = if window {
        VK_IMAGE_LAYOUT_UNDEFINED
    } else {
        VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL
    };
    att.final_layout = if window {
        1_000_001_002
    } else {
        VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL
    };

    let reference = AttachmentReference {
        attachment: 0,
        layout: 2,
    };
    let mut sub: SubpassDescription = z();
    sub.pipeline_bind_point = VK_PIPELINE_BIND_POINT_GRAPHICS;
    sub.color_attachment_count = 1;
    sub.p_color_attachments = &reference;

    let mut dep: SubpassDependency = z();
    dep.src_subpass = u32::MAX;
    dep.dst_subpass = 0;
    dep.src_stage_mask = VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT;
    dep.dst_stage_mask = VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT;
    dep.src_access_mask = 0;
    dep.dst_access_mask = VK_ACCESS_COLOR_ATTACHMENT_WRITE;

    let mut ci: RenderPassCreateInfo = z();
    ci.s_type = VKS_RENDER_PASS_CREATE_INFO;
    ci.attachment_count = 1;
    ci.p_attachments = &att;
    ci.subpass_count = 1;
    ci.p_subpasses = &sub;
    ci.dependency_count = 1;
    ci.p_dependencies = &dep;
    let mut out = 0u64;
    // SAFETY: render pass creation on this device.
    unsafe {
        ((api.d().create_render_pass)(st.dev, &ci, std::ptr::null(), &mut out) == VK_SUCCESS)
            .then_some(out)
    }
}

fn framebuffer(api: &Api, st: &Vk, rp: u64, view: u64, w: u32, h: u32) -> Option<u64> {
    let mut ci: FramebufferCreateInfo = z();
    ci.s_type = VKS_FRAMEBUFFER_CREATE_INFO;
    ci.render_pass = rp;
    ci.attachment_count = 1;
    ci.p_attachments = &view;
    ci.width = w;
    ci.height = h;
    ci.layers = 1;
    let mut out = 0u64;
    // SAFETY: framebuffer creation on this device.
    unsafe {
        ((api.d().create_framebuffer)(st.dev, &ci, std::ptr::null(), &mut out) == VK_SUCCESS)
            .then_some(out)
    }
}

fn raw_buffer(api: &Api, st: &mut Vk, kind: i32, size_bytes: i64, data: *const u8) -> i32 {
    if !st.ready || size_bytes <= 0 {
        return -1;
    }
    let Some(id) = (1..MAX_BUF).find(|&i| !st.bufs[i].used) else {
        return -1;
    };
    let mut ci: BufferCreateInfo = z();
    ci.s_type = VKS_BUFFER_CREATE_INFO;
    ci.size = size_bytes as u64;
    ci.usage = if kind == 2 {
        VK_BUFFER_USAGE_INDEX
    } else {
        VK_BUFFER_USAGE_VERTEX
    } | VK_BUFFER_USAGE_TRANSFER_DST;
    ci.sharing_mode = VK_SHARING_MODE_EXCLUSIVE;
    let mut b = 0u64;
    // SAFETY: buffer creation, memory binding and mapping on this device.
    unsafe {
        if (api.d().create_buffer)(st.dev, &ci, std::ptr::null(), &mut b) != VK_SUCCESS {
            return -1;
        }
        let mut mr: MemoryRequirements = z();
        (api.d().get_buffer_memory_requirements)(st.dev, b, &mut mr);
        let mut ai: MemoryAllocateInfo = z();
        ai.s_type = VKS_MEMORY_ALLOCATE_INFO;
        ai.allocation_size = mr.size;
        ai.memory_type_index = mem_type(
            api,
            st.phys,
            mr.memory_type_bits,
            VK_MEMORY_PROPERTY_HOST_VISIBLE | VK_MEMORY_PROPERTY_HOST_COHERENT,
        );
        let mut mem = 0u64;
        if (api.d().allocate_memory)(st.dev, &ai, std::ptr::null(), &mut mem) != VK_SUCCESS {
            (api.d().destroy_buffer)(st.dev, b, std::ptr::null());
            return -1;
        }
        if (api.d().bind_buffer_memory)(st.dev, b, mem, 0) != VK_SUCCESS {
            (api.d().free_memory)(st.dev, mem, std::ptr::null());
            (api.d().destroy_buffer)(st.dev, b, std::ptr::null());
            return -1;
        }
        let mut map: *mut c_void = std::ptr::null_mut();
        if (api.d().map_memory)(st.dev, mem, 0, VK_WHOLE_SIZE, 0, &mut map) != VK_SUCCESS {
            (api.d().free_memory)(st.dev, mem, std::ptr::null());
            (api.d().destroy_buffer)(st.dev, b, std::ptr::null());
            return -1;
        }
        if data.is_null() {
            std::ptr::write_bytes(map.cast::<u8>(), 0, size_bytes as usize);
        } else {
            std::ptr::copy_nonoverlapping(data, map.cast::<u8>(), size_bytes as usize);
        }
        st.bufs[id] = Buf {
            used: true,
            buf: b,
            mem,
            map,
            size: size_bytes as u64,
        };
    }
    id as i32
}

/// `gfx_vk_create_buffer`.
pub fn create_buffer(kind: i32, count_floats: i32, n: i32, data: &[i64]) -> i32 {
    let mut st = state();
    if !st.ready || count_floats < 0 {
        return -1;
    }
    let mut bytes = count_floats * 4;
    if bytes <= 0 {
        bytes = 4;
    }
    let mut tmp = vec![0u8; bytes as usize];
    let take = (n.max(0) as usize).min(count_floats as usize);
    for (i, slot) in tmp.chunks_exact_mut(4).enumerate().take(take) {
        let bits = data.get(i).copied().unwrap_or(0) as u32;
        slot.copy_from_slice(&bits.to_ne_bytes());
    }
    let Some(api) = slot().take() else {
        return -1;
    };
    let r = raw_buffer(&api, &mut st, kind, i64::from(bytes), tmp.as_ptr());
    *slot() = Some(api);
    r
}

/// `gfx_vk_create_index_buffer`.
pub fn create_index_buffer(count: i32, n: i32, data: &[i64]) -> i32 {
    let mut st = state();
    if !st.ready || count < 0 {
        return -1;
    }
    let mut bytes = count * 4;
    if bytes <= 0 {
        bytes = 4;
    }
    let mut tmp = vec![0u8; bytes as usize];
    let take = (n.max(0) as usize).min(count as usize);
    for (i, slot) in tmp.chunks_exact_mut(4).enumerate().take(take) {
        let value = data.get(i).copied().unwrap_or(0) as u32;
        slot.copy_from_slice(&value.to_ne_bytes());
    }
    let Some(api) = slot().take() else {
        return -1;
    };
    let r = raw_buffer(&api, &mut st, 2, i64::from(bytes), tmp.as_ptr());
    *slot() = Some(api);
    r
}

/// `gfx_vk_update_buffer`: returns the uploaded float count.
pub fn update_buffer(id: i32, offset_floats: i32, n: i32, data: &[i64]) -> i32 {
    let st = state();
    if !st.ready || id < 1 || id as usize >= MAX_BUF || !st.bufs[id as usize].used {
        return -1;
    }
    let buf = st.bufs[id as usize];
    let count = n.max(0) as usize;
    let off = (offset_floats as u64) * 4;
    let mut take = count;
    if off + (count as u64) * 4 > buf.size {
        if off >= buf.size {
            return -1;
        }
        take = ((buf.size - off) / 4) as usize;
    }
    // SAFETY: the mapping covers `buf.size` bytes.
    unsafe {
        let dst = buf.map.cast::<u8>().add(off as usize);
        for i in 0..take {
            let bits = data.get(i).copied().unwrap_or(0) as u32;
            std::ptr::copy_nonoverlapping(bits.to_ne_bytes().as_ptr(), dst.add(i * 4), 4);
        }
    }
    take as i32
}

/// `gfx_vk_create_texture`.
pub fn create_texture(w: i32, h: i32, _fmt: i32, n: i32, data: &[i64]) -> i32 {
    let mut st = state();
    if !st.ready || w <= 0 || h <= 0 {
        return -1;
    }
    let Some(id) = (1..MAX_TEX).find(|&i| !st.texs[i].used) else {
        return -1;
    };
    let Some((img, mem)) = image_alloc(
        &slot().as_ref().unwrap(),
        &st,
        w as u32,
        h as u32,
        VK_IMAGE_USAGE_SAMPLED | VK_IMAGE_USAGE_TRANSFER_DST,
    ) else {
        return -1;
    };
    let Some(api) = slot().take() else {
        return -1;
    };
    let Some(view) = make_view(&api, &st, img, VK_FORMAT_R8G8B8A8_UNORM) else {
        // SAFETY: cleanup of this texture's own resources.
        unsafe {
            (api.d().free_memory)(st.dev, mem, std::ptr::null());
            (api.d().destroy_image)(st.dev, img, std::ptr::null());
        }
        *slot() = Some(api);
        return -1;
    };
    let need = w as usize * h as usize * 4;
    let mut px = vec![255u8; need];
    let take = (n.max(0) as usize).min(need);
    for (i, value) in data.iter().enumerate().take(take) {
        px[i] = (*value & 0xff) as u8;
    }

    let mut bci: BufferCreateInfo = z();
    bci.s_type = VKS_BUFFER_CREATE_INFO;
    bci.size = need as u64;
    bci.usage = VK_BUFFER_USAGE_TRANSFER_SRC;
    bci.sharing_mode = VK_SHARING_MODE_EXCLUSIVE;
    let mut staging = 0u64;
    let mut smem = 0u64;
    let mut smap: *mut c_void = std::ptr::null_mut();
    let mut ok = false;
    // SAFETY: staging upload into this device.
    unsafe {
        if (api.d().create_buffer)(st.dev, &bci, std::ptr::null(), &mut staging) == VK_SUCCESS {
            let mut mr: MemoryRequirements = z();
            (api.d().get_buffer_memory_requirements)(st.dev, staging, &mut mr);
            let mut ai: MemoryAllocateInfo = z();
            ai.s_type = VKS_MEMORY_ALLOCATE_INFO;
            ai.allocation_size = mr.size;
            ai.memory_type_index = mem_type(
                &api,
                st.phys,
                mr.memory_type_bits,
                VK_MEMORY_PROPERTY_HOST_VISIBLE | VK_MEMORY_PROPERTY_HOST_COHERENT,
            );
            if (api.d().allocate_memory)(st.dev, &ai, std::ptr::null(), &mut smem) == VK_SUCCESS
                && (api.d().bind_buffer_memory)(st.dev, staging, smem, 0) == VK_SUCCESS
                && (api.d().map_memory)(st.dev, smem, 0, VK_WHOLE_SIZE, 0, &mut smap) == VK_SUCCESS
            {
                std::ptr::copy_nonoverlapping(px.as_ptr(), smap.cast::<u8>(), need);
                if begin(&api, &st, st.cmd_up) == 0 {
                    barrier(
                        &api,
                        st.cmd_up,
                        img,
                        VK_PIPELINE_STAGE_TOP_OF_PIPE,
                        VK_PIPELINE_STAGE_TRANSFER,
                        0,
                        VK_ACCESS_TRANSFER_WRITE,
                        VK_IMAGE_LAYOUT_UNDEFINED,
                        VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                    );
                    let mut cp: BufferImageCopy = z();
                    cp.image_subresource.aspect_mask = VK_IMAGE_ASPECT_COLOR_BIT;
                    cp.image_subresource.layer_count = 1;
                    cp.image_extent = Extent3D {
                        width: w as u32,
                        height: h as u32,
                        depth: 1,
                    };
                    (api.d().cmd_copy_buffer_to_image)(
                        st.cmd_up,
                        staging,
                        img,
                        VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                        1,
                        &cp,
                    );
                    barrier(
                        &api,
                        st.cmd_up,
                        img,
                        VK_PIPELINE_STAGE_TRANSFER,
                        VK_PIPELINE_STAGE_FRAGMENT_SHADER,
                        VK_ACCESS_TRANSFER_WRITE,
                        VK_ACCESS_SHADER_READ,
                        VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                        VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                    );
                    ok = submit(&api, &st, st.cmd_up) == 0;
                }
            }
        }
    }
    if !smap.is_null() {
        // SAFETY: unmapping the staging memory we mapped above.
        unsafe { (api.d().unmap_memory)(st.dev, smem) };
    }
    if staging != 0 {
        // SAFETY: destroying the staging buffer.
        unsafe { (api.d().destroy_buffer)(st.dev, staging, std::ptr::null()) };
    }
    if smem != 0 {
        // SAFETY: freeing the staging memory.
        unsafe { (api.d().free_memory)(st.dev, smem, std::ptr::null()) };
    }
    if !ok {
        // SAFETY: cleanup of the texture that failed to upload.
        unsafe {
            (api.d().destroy_image_view)(st.dev, view, std::ptr::null());
            (api.d().free_memory)(st.dev, mem, std::ptr::null());
            (api.d().destroy_image)(st.dev, img, std::ptr::null());
        }
        *slot() = Some(api);
        return -1;
    }
    st.texs[id] = Tex {
        used: true,
        img,
        mem,
        view,
        smp: st.sampler,
        w,
        h,
    };
    *slot() = Some(api);
    id as i32
}

fn is_spirv(bytes: &[u8]) -> bool {
    bytes.len() >= 4 && bytes[0] == 0x03 && bytes[1] == 0x02 && bytes[2] == 0x23 && bytes[3] == 0x07
}

fn shader_module(api: &Api, st: &Vk, bytes: &[u8]) -> Option<u64> {
    let mut ci: ShaderModuleCreateInfo = z();
    ci.s_type = VKS_SHADER_MODULE_CREATE_INFO;
    if is_spirv(bytes) {
        // C stops at the first NUL and rounds down to a multiple of four.
        let len = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len()).min(65536);
        let words: Vec<u32> = bytes[..len & !3]
            .chunks_exact(4)
            .map(|c| u32::from_ne_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        ci.code_size = words.len() * 4;
        ci.p_code = words.as_ptr();
        let mut out = 0u64;
        // SAFETY: module creation from `words`, alive for the call.
        unsafe {
            return ((api.d().create_shader_module)(st.dev, &ci, std::ptr::null(), &mut out)
                == VK_SUCCESS)
                .then_some(out);
        }
    }
    ci.code_size = std::mem::size_of_val(&VERT_SPV);
    ci.p_code = VERT_SPV.as_ptr();
    let mut out = 0u64;
    // SAFETY: builtin SPIR-V blob, static for the process.
    unsafe {
        ((api.d().create_shader_module)(st.dev, &ci, std::ptr::null(), &mut out) == VK_SUCCESS)
            .then_some(out)
    }
}

fn module_for(api: &Api, st: &Vk, bytes: &[u8], vertex: bool) -> Option<u64> {
    if is_spirv(bytes) {
        return shader_module(api, st, bytes);
    }
    let blob: &[u32] = if vertex { &VERT_SPV } else { &FRAG_SPV };
    let mut ci: ShaderModuleCreateInfo = z();
    ci.s_type = VKS_SHADER_MODULE_CREATE_INFO;
    ci.code_size = std::mem::size_of_val(blob);
    ci.p_code = blob.as_ptr();
    let mut out = 0u64;
    // SAFETY: builtin SPIR-V blob, static for the process.
    unsafe {
        ((api.d().create_shader_module)(st.dev, &ci, std::ptr::null(), &mut out) == VK_SUCCESS)
            .then_some(out)
    }
}

/// `gfx_vk_create_pipeline`.
pub fn create_pipeline(vert: &[u8], frag: &[u8], _layout: i32) -> i32 {
    let mut st = state();
    if !st.ready {
        return -1;
    }
    let Some(id) = (1..MAX_PIPE).find(|&i| !st.pipes[i].used) else {
        return -1;
    };
    let Some(mut api) = slot().take() else {
        return -1;
    };
    let Some(vs) = module_for(&api, &st, vert, true) else {
        *slot() = Some(api);
        return -1;
    };
    let Some(fs) = module_for(&api, &st, frag, false) else {
        // SAFETY: destroy the vertex module created above.
        unsafe { (api.d().destroy_shader_module)(st.dev, vs, std::ptr::null()) };
        *slot() = Some(api);
        return -1;
    };
    let main = c"main";
    let mut pcr: PushConstantRange = z();
    pcr.stage_flags = VK_SHADER_STAGE_VERTEX;
    pcr.offset = 0;
    pcr.size = 64;
    let mut lci: PipelineLayoutCreateInfo = z();
    lci.s_type = VKS_PIPELINE_LAYOUT_CREATE_INFO;
    lci.set_layout_count = 1;
    lci.p_set_layouts = &st.dsl;
    lci.push_range_count = 1;
    lci.p_push_ranges = &pcr;
    let mut pl = 0u64;
    // SAFETY: pipeline layout creation on this device.
    unsafe {
        if (api.d().create_pipeline_layout)(st.dev, &lci, std::ptr::null(), &mut pl) != VK_SUCCESS {
            (api.d().destroy_shader_module)(st.dev, vs, std::ptr::null());
            (api.d().destroy_shader_module)(st.dev, fs, std::ptr::null());
            *slot() = Some(api);
            return -1;
        }
    }

    let mut stages: [PipelineShaderStageCreateInfo; 2] = [z(), z()];
    stages[0].s_type = VKS_PIPELINE_SHADER_STAGE_CREATE_INFO;
    stages[0].stage = VK_SHADER_STAGE_VERTEX;
    stages[0].module = vs;
    stages[0].p_name = main.as_ptr();
    stages[1].s_type = VKS_PIPELINE_SHADER_STAGE_CREATE_INFO;
    stages[1].stage = VK_SHADER_STAGE_FRAGMENT;
    stages[1].module = fs;
    stages[1].p_name = main.as_ptr();

    let bind = VertexInputBindingDescription {
        binding: 0,
        stride: 32,
        input_rate: 0,
    };
    let mut attrs: [VertexInputAttributeDescription; 3] = [z(), z(), z()];
    attrs[0].location = 0;
    attrs[0].binding = 0;
    attrs[0].format = 103;
    attrs[0].offset = 0;
    attrs[1].location = 1;
    attrs[1].binding = 0;
    attrs[1].format = 103;
    attrs[1].offset = 8;
    attrs[2].location = 2;
    attrs[2].binding = 0;
    attrs[2].format = 109;
    attrs[2].offset = 16;

    let mut vi: PipelineVertexInputStateCreateInfo = z();
    vi.s_type = VKS_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO;
    vi.binding_count = 1;
    vi.p_bindings = &bind;
    vi.attr_count = 3;
    vi.p_attrs = attrs.as_ptr();

    let mut ia: PipelineInputAssemblyStateCreateInfo = z();
    ia.s_type = VKS_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO;
    ia.topology = VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST;

    let mut vp: PipelineViewportStateCreateInfo = z();
    vp.s_type = VKS_PIPELINE_VIEWPORT_STATE_CREATE_INFO;
    vp.viewport_count = 1;
    vp.scissor_count = 1;

    let mut rs: PipelineRasterizationStateCreateInfo = z();
    rs.s_type = VKS_PIPELINE_RASTERIZATION_STATE_CREATE_INFO;
    rs.polygon_mode = VK_POLYGON_MODE_FILL;
    rs.cull_mode = VK_CULL_MODE_NONE;
    rs.front_face = VK_FRONT_FACE_COUNTER_CLOCKWISE;
    rs.line_width = 1.0;

    let mut ms: PipelineMultisampleStateCreateInfo = z();
    ms.s_type = VKS_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO;
    ms.rasterization_samples = VK_SAMPLE_COUNT_1_BIT;

    let mut ba: PipelineColorBlendAttachmentState = z();
    ba.blend_enable = 1;
    ba.src_color_blend_factor = VK_BLEND_FACTOR_SRC_ALPHA;
    ba.dst_color_blend_factor = VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA;
    ba.color_blend_op = VK_BLEND_OP_ADD;
    ba.src_alpha_blend_factor = VK_BLEND_FACTOR_ONE;
    ba.dst_alpha_blend_factor = VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA;
    ba.alpha_blend_op = VK_BLEND_OP_ADD;
    ba.color_write_mask = VK_COLOR_COMPONENT_RGBA;

    let mut cb: PipelineColorBlendStateCreateInfo = z();
    cb.s_type = VKS_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO;
    cb.attachment_count = 1;
    cb.p_attachments = &ba;

    let dyn_state = [VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR];
    let mut ds: PipelineDynamicStateCreateInfo = z();
    ds.s_type = VKS_PIPELINE_DYNAMIC_STATE_CREATE_INFO;
    ds.dynamic_state_count = 2;
    ds.p_dynamic_states = dyn_state.as_ptr();

    let mut gp: GraphicsPipelineCreateInfo = z();
    gp.s_type = VKS_GRAPHICS_PIPELINE_CREATE_INFO;
    gp.stage_count = 2;
    gp.p_stages = stages.as_ptr();
    gp.p_vertex_input = &vi;
    gp.p_input_assembly = &ia;
    gp.p_viewport = &vp;
    gp.p_raster = &rs;
    gp.p_multisample = &ms;
    gp.p_color_blend = &cb;
    gp.p_dynamic = &ds;
    gp.layout = pl;
    gp.render_pass = st.rp;
    gp.subpass = 0;
    let mut pipe = 0u64;
    // SAFETY: graphics pipeline creation on this device.
    let r = unsafe {
        (api.d().create_graphics_pipelines)(st.dev, 0, 1, &gp, std::ptr::null(), &mut pipe)
    };
    if r != VK_SUCCESS {
        // SAFETY: cleanup of the objects created above.
        unsafe {
            (api.d().destroy_pipeline_layout)(st.dev, pl, std::ptr::null());
            (api.d().destroy_shader_module)(st.dev, vs, std::ptr::null());
            (api.d().destroy_shader_module)(st.dev, fs, std::ptr::null());
        }
        *slot() = Some(api);
        return -1;
    }
    st.pipes[id] = Pipe {
        used: true,
        pipe,
        layout: pl,
        vs,
        fs,
    };
    *slot() = Some(api);
    id as i32
}

/// `gfx_vk_set_viewport`.
pub fn set_viewport(_x: i32, _y: i32, w: i32, h: i32) {
    let mut st = state();
    if !st.ready || w <= 0 || h <= 0 {
        return;
    }
    st.width = w;
    st.height = h;
    let mut m = [0.0f32; 16];
    m[0] = 2.0 / w as f32;
    m[5] = -2.0 / h as f32;
    m[10] = 1.0;
    m[12] = -1.0;
    m[13] = 1.0;
    m[15] = 1.0;
    st.proj = m;
}

/// `gfx_vk_set_projection`.
pub fn set_projection(l: f32, t: f32, r: f32, b: f32) {
    let mut st = state();
    if !st.ready {
        return;
    }
    let mut m = [0.0f32; 16];
    m[0] = 2.0 / (r - l);
    m[5] = 2.0 / (b - t);
    m[10] = 1.0;
    m[12] = -(r + l) / (r - l);
    m[13] = -(b + t) / (b - t);
    m[15] = 1.0;
    st.proj = m;
}

fn begin_frame(api: &Api, st: &mut Vk) -> i32 {
    if !st.ready {
        return -1;
    }
    if st.frame_open {
        return 0;
    }
    // Offscreen only: a prepared host window already failed `init`.
    st.cur_tex = st.cur_tex.max(0);
    if begin(api, st, st.cmd) != 0 {
        return -1;
    }
    let clear = st.clear;
    let mut rbi: RenderPassBeginInfo = z();
    rbi.s_type = VKS_RENDER_PASS_BEGIN_INFO;
    rbi.render_pass = st.rp;
    rbi.framebuffer = st.fb;
    rbi.render_area.extent = Extent2D {
        width: st.width as u32,
        height: st.height as u32,
    };
    rbi.clear_value_count = 1;
    rbi.p_clear_values = &clear;
    // SAFETY: render pass setup on the recording buffer.
    unsafe {
        (api.d().cmd_begin_render_pass)(st.cmd, &rbi, 0);
        let vpt = Viewport {
            x: 0.0,
            y: 0.0,
            width: st.width as f32,
            height: st.height as f32,
            min_depth: 0.0,
            max_depth: 1.0,
        };
        (api.d().cmd_set_viewport)(st.cmd, 0, 1, &vpt);
        let sc = Rect2D {
            offset: Offset2D { x: 0, y: 0 },
            extent: Extent2D {
                width: st.width as u32,
                height: st.height as u32,
            },
        };
        (api.d().cmd_set_scissor)(st.cmd, 0, 1, &sc);
    }
    st.frame_open = true;
    0
}

/// `gfx_vk_clear`.
pub fn clear(rgba: i32) {
    let mut st = state();
    if !st.ready {
        return;
    }
    let u = rgba as u32;
    st.clear = [
        ((u >> 24) & 0xff) as f32 / 255.0,
        ((u >> 16) & 0xff) as f32 / 255.0,
        ((u >> 8) & 0xff) as f32 / 255.0,
        (u & 0xff) as f32 / 255.0,
    ];
    let Some(api) = slot().take() else {
        return;
    };
    begin_frame(&api, &mut st);
    *slot() = Some(api);
}

/// `gfx_vk_draw_indexed`.
#[allow(clippy::too_many_arguments)]
pub fn draw_indexed(
    prog: i32,
    vb: i32,
    ib: i32,
    count: i32,
    instances: i32,
    first_index: i32,
    vertex_offset: i32,
    first_instance: i32,
) -> i32 {
    let mut st = state();
    if !st.ready
        || !(1..MAX_PIPE as i32).contains(&prog)
        || !st.pipes[prog as usize].used
        || !(1..MAX_BUF as i32).contains(&vb)
        || !st.bufs[vb as usize].used
        || !(1..MAX_BUF as i32).contains(&ib)
        || !st.bufs[ib as usize].used
    {
        return -1;
    }
    if count <= 0 {
        return 0;
    }
    let _ = (instances, first_instance);
    let Some(mut api) = slot().take() else {
        return -1;
    };
    if begin_frame(&api, &mut st) != 0 {
        *slot() = Some(api);
        return -1;
    }

    let tex = if st.cur_tex > 0
        && (st.cur_tex as usize) < MAX_TEX
        && st.texs[st.cur_tex as usize].used
    {
        st.texs[st.cur_tex as usize].view
    } else {
        st.texs[1].view
    };
    let di = DescriptorImageInfo {
        sampler: st.sampler,
        image_view: tex,
        image_layout: VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
    };
    let mut wr: WriteDescriptorSet = z();
    wr.s_type = VKS_WRITE_DESCRIPTOR_SET;
    wr.dst_set = st.dset;
    wr.dst_binding = 0;
    wr.descriptor_count = 1;
    wr.descriptor_type = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
    wr.p_image_info = &di;
    let pipe = st.pipes[prog as usize];
    let vbuf = st.bufs[vb as usize].buf;
    let ibuf = st.bufs[ib as usize].buf;
    let proj = st.proj;
    // SAFETY: draw recording on this command buffer.
    unsafe {
        (api.d().update_descriptor_sets)(st.dev, 1, &wr, 0, std::ptr::null());
        (api.d().cmd_bind_pipeline)(st.cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipe.pipe);
        let off = 0u64;
        (api.d().cmd_bind_vertex_buffers)(st.cmd, 0, 1, &vbuf, &off);
        (api.d().cmd_bind_index_buffer)(st.cmd, ibuf, 0, VK_INDEX_TYPE_UINT32);
        (api.d().cmd_bind_descriptor_sets)(
            st.cmd,
            VK_PIPELINE_BIND_POINT_GRAPHICS,
            pipe.layout,
            0,
            1,
            &st.dset,
            0,
            std::ptr::null(),
        );
        (api.d().cmd_push_constants)(
            st.cmd,
            pipe.layout,
            VK_SHADER_STAGE_VERTEX,
            0,
            64,
            proj.as_ptr().cast::<c_void>(),
        );
        (api.d().cmd_draw_indexed)(
            st.cmd,
            count as u32,
            1,
            first_index as u32,
            vertex_offset,
            0,
        );
    }
    *slot() = Some(api);
    0
}

/// `gfx_vk_present`.
pub fn present() -> i32 {
    let mut st = state();
    if !st.ready {
        return -1;
    }
    let Some(api) = slot().take() else {
        return -1;
    };
    if !st.frame_open && begin_frame(&api, &mut st) != 0 {
        *slot() = Some(api);
        return -1;
    }
    // SAFETY: closing the render pass and submitting the frame.
    unsafe {
        (api.d().cmd_end_render_pass)(st.cmd);
    }
    let r = submit(&api, &st, st.cmd);
    *slot() = Some(api);
    if r != 0 {
        return -1;
    }
    st.frame_open = false;
    0
}

/// `gfx_vk_read_pixels`: `out[0]` is the capacity, bytes go to `out[1..]`.
pub fn read_pixels(x: i32, y: i32, w: i32, h: i32, out: &mut [i64]) -> i32 {
    if w <= 0 || h <= 0 || out.is_empty() {
        return -1;
    }
    if st_ready() && state().frame_open && present() != 0 {
        return -1;
    }
    let st = state();
    if !st.ready || st.surface != 0 {
        return -1;
    }
    let total = w * h * 4;
    let n = (out[0].max(0) as i32).min(total) as usize;
    let Some(api) = slot().take() else {
        return -1;
    };
    let Some((rb, rm, map)) = map_readback(&api, &st, total) else {
        *slot() = Some(api);
        return -1;
    };
    let mut ok = false;
    if begin(&api, &st, st.cmd_up) == 0 {
        barrier(
            &api,
            st.cmd_up,
            st.target_img,
            VK_PIPELINE_STAGE_TRANSFER,
            VK_PIPELINE_STAGE_TRANSFER,
            0,
            VK_ACCESS_TRANSFER_READ,
            VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
            VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
        );
        for row in 0..h {
            let mut cp: BufferImageCopy = z();
            cp.buffer_offset = row as u64 * w as u64 * 4;
            cp.buffer_row_length = w as u32;
            cp.buffer_image_height = 1;
            cp.image_subresource.aspect_mask = VK_IMAGE_ASPECT_COLOR_BIT;
            cp.image_subresource.layer_count = 1;
            cp.image_offset = Offset3D {
                x,
                y: y + row,
                z: 0,
            };
            cp.image_extent = Extent3D {
                width: w as u32,
                height: 1,
                depth: 1,
            };
            // SAFETY: per-row copy from the rendered image.
            unsafe {
                (api.d().cmd_copy_image_to_buffer)(
                    st.cmd_up,
                    st.target_img,
                    VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                    rb,
                    1,
                    &cp,
                );
            }
        }
        ok = submit(&api, &st, st.cmd_up) == 0;
    }
    if ok {
        // SAFETY: `map` covers `total` bytes.
        unsafe {
            let px = map.cast::<u8>();
            for i in 0..n.min(out.len().saturating_sub(1)) {
                out[1 + i] = i64::from(*px.add(i));
            }
        }
    }
    // SAFETY: release the temporary readback resources.
    unsafe {
        (api.d().unmap_memory)(st.dev, rm);
        (api.d().destroy_buffer)(st.dev, rb, std::ptr::null());
        (api.d().free_memory)(st.dev, rm, std::ptr::null());
    }
    *slot() = Some(api);
    if ok {
        n as i32
    } else {
        -1
    }
}

fn st_ready() -> bool {
    state().ready
}

fn map_readback(api: &Api, st: &Vk, total: i32) -> Option<(u64, u64, *mut c_void)> {
    let mut bci: BufferCreateInfo = z();
    bci.s_type = VKS_BUFFER_CREATE_INFO;
    bci.size = total as u64;
    bci.usage = VK_BUFFER_USAGE_TRANSFER_DST;
    bci.sharing_mode = VK_SHARING_MODE_EXCLUSIVE;
    let mut rb = 0u64;
    let mut rm = 0u64;
    let mut map: *mut c_void = std::ptr::null_mut();
    // SAFETY: readback buffer creation and mapping.
    unsafe {
        if (api.d().create_buffer)(st.dev, &bci, std::ptr::null(), &mut rb) != VK_SUCCESS {
            return None;
        }
        let mut mr: MemoryRequirements = z();
        (api.d().get_buffer_memory_requirements)(st.dev, rb, &mut mr);
        let mut ai: MemoryAllocateInfo = z();
        ai.s_type = VKS_MEMORY_ALLOCATE_INFO;
        ai.allocation_size = mr.size;
        ai.memory_type_index = mem_type(
            api,
            st.phys,
            mr.memory_type_bits,
            VK_MEMORY_PROPERTY_HOST_VISIBLE | VK_MEMORY_PROPERTY_HOST_COHERENT,
        );
        let ok = (api.d().allocate_memory)(st.dev, &ai, std::ptr::null(), &mut rm) == VK_SUCCESS
            && (api.d().bind_buffer_memory)(st.dev, rb, rm, 0) == VK_SUCCESS
            && (api.d().map_memory)(st.dev, rm, 0, VK_WHOLE_SIZE, 0, &mut map) == VK_SUCCESS;
        if !ok {
            if rm != 0 {
                (api.d().free_memory)(st.dev, rm, std::ptr::null());
            }
            (api.d().destroy_buffer)(st.dev, rb, std::ptr::null());
            return None;
        }
    }
    Some((rb, rm, map))
}

/// `gfx_vk_bind_texture`.
pub fn bind_texture(id: i32) {
    let mut st = state();
    if !st.ready {
        return;
    }
    if id >= 1 && (id as usize) < MAX_TEX && st.texs[id as usize].used {
        st.cur_tex = id;
    } else {
        st.cur_tex = 1;
    }
}

/// `gfx_vk_shutdown`.
pub fn shutdown() {
    let mut st = state();
    if !st.ready {
        return;
    }
    let Some(api) = slot().take() else {
        return;
    };
    // SAFETY: every handle below was created by this module.
    unsafe {
        (api.d().device_wait_idle)(st.dev);
        for i in 1..MAX_PIPE {
            let p = st.pipes[i];
            if !p.used {
                continue;
            }
            if p.pipe != 0 {
                (api.d().destroy_pipeline)(st.dev, p.pipe, std::ptr::null());
            }
            if p.layout != 0 {
                (api.d().destroy_pipeline_layout)(st.dev, p.layout, std::ptr::null());
            }
            if p.vs != 0 {
                (api.d().destroy_shader_module)(st.dev, p.vs, std::ptr::null());
            }
            if p.fs != 0 {
                (api.d().destroy_shader_module)(st.dev, p.fs, std::ptr::null());
            }
        }
        for i in 1..MAX_BUF {
            let b = st.bufs[i];
            if !b.used {
                continue;
            }
            if !b.map.is_null() {
                (api.d().unmap_memory)(st.dev, b.mem);
            }
            if b.buf != 0 {
                (api.d().destroy_buffer)(st.dev, b.buf, std::ptr::null());
            }
            if b.mem != 0 {
                (api.d().free_memory)(st.dev, b.mem, std::ptr::null());
            }
        }
        for i in 1..MAX_TEX {
            let t = st.texs[i];
            if !t.used {
                continue;
            }
            if t.view != 0 {
                (api.d().destroy_image_view)(st.dev, t.view, std::ptr::null());
            }
            if t.img != 0 {
                (api.d().destroy_image)(st.dev, t.img, std::ptr::null());
            }
            if t.mem != 0 {
                (api.d().free_memory)(st.dev, t.mem, std::ptr::null());
            }
        }
        if st.fb != 0 {
            (api.d().destroy_framebuffer)(st.dev, st.fb, std::ptr::null());
        }
        if st.target_view != 0 {
            (api.d().destroy_image_view)(st.dev, st.target_view, std::ptr::null());
        }
        if st.target_img != 0 {
            (api.d().destroy_image)(st.dev, st.target_img, std::ptr::null());
        }
        if st.target_mem != 0 {
            (api.d().free_memory)(st.dev, st.target_mem, std::ptr::null());
        }
        if st.rp != 0 {
            (api.d().destroy_render_pass)(st.dev, st.rp, std::ptr::null());
        }
        if st.sampler != 0 {
            (api.d().destroy_sampler)(st.dev, st.sampler, std::ptr::null());
        }
        if st.pool_up != 0 {
            (api.d().destroy_command_pool)(st.dev, st.pool_up, std::ptr::null());
        }
        if st.pool != 0 {
            (api.d().destroy_command_pool)(st.dev, st.pool, std::ptr::null());
        }
        if st.dev != 0 {
            (api.destroy_device)(st.dev, std::ptr::null());
        }
        if st.inst != 0 {
            (api.destroy_instance)(st.inst, std::ptr::null());
        }
    }
    *st = Vk::fresh();
    *slot() = Some(api);
}

/// `gfx_vk_init`.
pub fn init(surface: i64, w: i32, h: i32) -> i32 {
    let mut st = state();
    if st.ready {
        return 0;
    }
    if !ensure_api() {
        return -1;
    }
    let Some(mut api) = slot().take() else {
        return -1;
    };
    let mut surface = surface;
    if surface == 0 {
        let win = host::window();
        if win != 0 {
            surface = win as i64;
        }
    }
    *st = Vk::fresh();
    st.surface = surface;
    let w = if w <= 0 { 640 } else { w };
    let h = if h <= 0 { 480 } else { h };
    st.width = w;
    st.height = h;

    let app = c"Kopi";
    let engine = c"KopiVM";
    let mut ai: ApplicationInfo = z();
    ai.s_type = VKS_APPLICATION_INFO;
    ai.app_name = app.as_ptr();
    ai.application_version = 1;
    ai.engine_name = engine.as_ptr();
    ai.engine_version = 1;
    ai.api_version = 1 << 22;

    let ext_surface = c"VK_KHR_surface";
    let ext_android = c"VK_KHR_android_surface";
    let exts = [ext_surface.as_ptr(), ext_android.as_ptr()];
    let mut ci: InstanceCreateInfo = z();
    ci.s_type = VKS_INSTANCE_CREATE_INFO;
    ci.p_application_info = &ai;
    if surface != 0 {
        ci.enabled_extension_count = 2;
        ci.pp_enabled_extension_names = exts.as_ptr();
    }
    let mut inst = 0u64;
    // SAFETY: instance creation with static strings.
    unsafe {
        if (api.create_instance)(&ci, std::ptr::null(), &mut inst) != VK_SUCCESS {
            *slot() = Some(api);
            return -1;
        }
    }
    st.inst = inst;

    let mut npd = 0u32;
    // SAFETY: enumeration on the instance created above.
    unsafe {
        if (api.enumerate_physical_devices)(inst, &mut npd, std::ptr::null_mut()) != VK_SUCCESS
            || npd == 0
        {
            *slot() = Some(api);
            return -1;
        }
        if npd > 8 {
            npd = 8;
        }
        let mut pds = [0u64; 8];
        if (api.enumerate_physical_devices)(inst, &mut npd, pds.as_mut_ptr()) != VK_SUCCESS {
            *slot() = Some(api);
            return -1;
        }
        st.phys = pds[0];
    }

    let mut nq = 0u32;
    // SAFETY: queue family query on the physical device.
    let mut qs = [QueueFamilyProperties::default(); 32];
    unsafe {
        (api.get_physical_device_queue_family_properties)(st.phys, &mut nq, std::ptr::null_mut());
        if nq == 0 {
            *slot() = Some(api);
            return -1;
        }
        if nq > 32 {
            nq = 32;
        }
        (api.get_physical_device_queue_family_properties)(st.phys, &mut nq, qs.as_mut_ptr());
    }
    let mut found = None;
    for (i, q) in qs.iter().enumerate().take(nq as usize) {
        if q.queue_flags & VK_QUEUE_GRAPHICS_BIT != 0 {
            found = Some(i as u32);
            break;
        }
    }
    let Some(qfam) = found else {
        *slot() = Some(api);
        return -1;
    };
    st.qfam = qfam;

    let prio = 1.0f32;
    let mut qci: DeviceQueueCreateInfo = z();
    qci.s_type = VKS_DEVICE_QUEUE_CREATE_INFO;
    qci.queue_family_index = qfam;
    qci.queue_count = 1;
    qci.p_queue_priorities = &prio;
    let ext_swapchain = c"VK_KHR_swapchain";
    let dext = [ext_swapchain.as_ptr()];
    let mut dci: DeviceCreateInfo = z();
    dci.s_type = VKS_DEVICE_CREATE_INFO;
    dci.queue_create_info_count = 1;
    dci.p_queue_create_infos = &qci;
    if surface != 0 {
        dci.enabled_extension_count = 1;
        dci.pp_enabled_extension_names = dext.as_ptr();
    }
    let mut dev = 0u64;
    // SAFETY: device creation for the chosen queue family.
    unsafe {
        if (api.create_device)(st.phys, &dci, std::ptr::null(), &mut dev) != VK_SUCCESS {
            *slot() = Some(api);
            return -1;
        }
    }
    st.dev = dev;
    // SAFETY: queue lookup on the new device.
    unsafe {
        (api.get_device_queue)(dev, qfam, 0, &mut st.queue);
    }
    if st.queue == 0 {
        *slot() = Some(api);
        return -1;
    }
    let Some(dev_api) = load_device(&api, dev) else {
        *slot() = Some(api);
        return -1;
    };
    api.dev = Some(dev_api);

    let mut pci: CommandPoolCreateInfo = z();
    pci.s_type = VKS_COMMAND_POOL_CREATE_INFO;
    pci.flags = 0x2;
    pci.queue_family_index = qfam;
    let mut cbi: CommandBufferAllocateInfo = z();
    cbi.s_type = VKS_COMMAND_BUFFER_ALLOCATE_INFO;
    cbi.level = VK_COMMAND_BUFFER_LEVEL_PRIMARY;
    cbi.count = 1;
    // SAFETY: command pool/buffer setup on this device.
    unsafe {
        if (api.d().create_command_pool)(dev, &pci, std::ptr::null(), &mut st.pool) != VK_SUCCESS
            || (api.d().create_command_pool)(dev, &pci, std::ptr::null(), &mut st.pool_up)
                != VK_SUCCESS
        {
            *slot() = Some(api);
            return -1;
        }
        cbi.cmd_pool = st.pool;
        if (api.d().allocate_command_buffers)(dev, &cbi, &mut st.cmd) != VK_SUCCESS {
            *slot() = Some(api);
            return -1;
        }
        cbi.cmd_pool = st.pool_up;
        if (api.d().allocate_command_buffers)(dev, &cbi, &mut st.cmd_up) != VK_SUCCESS {
            *slot() = Some(api);
            return -1;
        }
    }

    if surface != 0 {
        // Same failure as C: the Android surface entry point is not exported
        // by the desktop loader, so the onscreen path aborts here.
        let missing = api.lib.sym("vkCreateAndroidSurfaceKHR").is_none();
        if missing {
            *slot() = Some(api);
            return -1;
        }
        *slot() = Some(api);
        return -1;
    }

    let Some((img, mem)) = image_alloc(
        &api,
        &st,
        st.width as u32,
        st.height as u32,
        VK_IMAGE_USAGE_COLOR_ATTACHMENT | VK_IMAGE_USAGE_TRANSFER_SRC,
    ) else {
        *slot() = Some(api);
        return -1;
    };
    st.target_img = img;
    st.target_mem = mem;
    let Some(rp) = render_pass(&api, &st, VK_FORMAT_R8G8B8A8_UNORM, false) else {
        *slot() = Some(api);
        return -1;
    };
    st.rp = rp;
    let Some(view) = make_view(&api, &st, img, VK_FORMAT_R8G8B8A8_UNORM) else {
        *slot() = Some(api);
        return -1;
    };
    st.target_view = view;
    let Some(fb) = framebuffer(
        &api,
        &st,
        rp,
        view,
        st.width as u32,
        st.height as u32,
    ) else {
        *slot() = Some(api);
        return -1;
    };
    st.fb = fb;
    if begin(&api, &st, st.cmd_up) != 0 {
        *slot() = Some(api);
        return -1;
    }
    barrier(
        &api,
        st.cmd_up,
        img,
        VK_PIPELINE_STAGE_TOP_OF_PIPE,
        VK_PIPELINE_STAGE_TRANSFER,
        0,
        0,
        VK_IMAGE_LAYOUT_UNDEFINED,
        VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
    );
    if submit(&api, &st, st.cmd_up) != 0 {
        *slot() = Some(api);
        return -1;
    }

    let mut sci: SamplerCreateInfo = z();
    sci.s_type = VKS_SAMPLER_CREATE_INFO;
    sci.mag_filter = VK_FILTER_LINEAR;
    sci.min_filter = VK_FILTER_LINEAR;
    sci.mipmap_mode = VK_SAMPLER_MIPMAP_MODE_NEAREST;
    sci.address_mode_u = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    sci.address_mode_v = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    sci.address_mode_w = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    sci.max_lod = 0.0;
    // SAFETY: sampler + descriptor setup on this device.
    unsafe {
        if (api.d().create_sampler)(dev, &sci, std::ptr::null(), &mut st.sampler) != VK_SUCCESS {
            *slot() = Some(api);
            return -1;
        }
        let mut b: DescriptorSetLayoutBinding = z();
        b.binding = 0;
        b.descriptor_type = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        b.descriptor_count = 1;
        b.stage_flags = VK_SHADER_STAGE_FRAGMENT;
        let mut lci: DescriptorSetLayoutCreateInfo = z();
        lci.s_type = VKS_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
        lci.binding_count = 1;
        lci.p_bindings = &b;
        if (api.d().create_descriptor_set_layout)(dev, &lci, std::ptr::null(), &mut st.dsl)
            != VK_SUCCESS
        {
            *slot() = Some(api);
            return -1;
        }
        let psz = DescriptorPoolSize {
            ty: VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
            descriptor_count: 1,
        };
        let mut dpci: DescriptorPoolCreateInfo = z();
        dpci.s_type = VKS_DESCRIPTOR_POOL_CREATE_INFO;
        dpci.max_sets = 1;
        dpci.pool_size_count = 1;
        dpci.p_pool_sizes = &psz;
        if (api.d().create_descriptor_pool)(dev, &dpci, std::ptr::null(), &mut st.dpool)
            != VK_SUCCESS
        {
            *slot() = Some(api);
            return -1;
        }
        let mut dsa: DescriptorSetAllocateInfo = z();
        dsa.s_type = VKS_DESCRIPTOR_SET_ALLOCATE_INFO;
        dsa.pool = st.dpool;
        dsa.set_count = 1;
        dsa.p_set_layouts = &st.dsl;
        if (api.d().allocate_descriptor_sets)(dev, &dsa, &mut st.dset) != VK_SUCCESS {
            *slot() = Some(api);
            return -1;
        }
    }

    st.proj = [0.0; 16];
    st.proj[0] = 2.0 / st.width as f32;
    st.proj[5] = -2.0 / st.height as f32;
    st.proj[10] = 1.0;
    st.proj[12] = -1.0;
    st.proj[13] = 1.0;
    st.proj[15] = 1.0;
    st.clear = [0.0, 0.0, 0.0, 1.0];
    st.cur_tex = 0;
    st.ready = true;
    drop(st);
    *slot() = Some(api);

    let white = [4i64, 255, 255, 255, 255];
    if create_texture(1, 1, 0, 4, &white) < 1 {
        return -1;
    }
    state().cur_tex = 1;
    0
}
