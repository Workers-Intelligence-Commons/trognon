//! The part of the C interface of Vulkan that Trognon calls. Names and layouts
//! come from the Vulkan specification, without their `Vk` or `vk` prefix.
#![allow(non_snake_case)]

use std::ffi::{c_char, c_void};

pub type Handle = u64;
pub type Pointer = *mut c_void;
pub type Next = *const c_void;

pub const SUCCESS: i32 = 0;
pub const INCOMPLETE: i32 = 5;
pub const DEVICE_LOST: i32 = -4;
pub const API_1_3: u32 = (1 << 22) | (3 << 12);
pub const WHOLE_SIZE: u64 = u64::MAX;
pub const COMPUTE_STAGE: u32 = 0x20;
pub const STORAGE_BUFFER: u32 = 7;
pub const STORAGE_BUFFER_USAGE: u32 = 0x20;
pub const QUEUE_GRAPHICS: u32 = 1;
pub const QUEUE_COMPUTE: u32 = 2;
pub const DEVICE_LOCAL: u32 = 1;
pub const HOST_VISIBLE: u32 = 2;
pub const HOST_COHERENT: u32 = 4;
pub const PIPELINE_STAGE_COMPUTE: u32 = 0x800;
pub const PIPELINE_STAGE_TOP: u32 = 1;
pub const PIPELINE_STAGE_BOTTOM: u32 = 0x2000;
pub const SHADER_READ: u32 = 0x20;
pub const SHADER_WRITE: u32 = 0x40;
pub const QUERY_TIMESTAMP: u32 = 2;
pub const QUERY_64_WAIT: u32 = 3;
pub const FULL_SUBGROUPS: u32 = 2;
/// The kind of a device that is a processor.
pub const PROCESSOR: u32 = 4;
pub const MORE_DEVICE_FEATURES: u32 = 1000059000;
pub const MORE_DEVICE_PROPERTIES: u32 = 1000059001;
/// Types of numbers and a scope, for matrices.
pub const HALF: u32 = 0;
pub const SINGLE: u32 = 1;
pub const TEAM: u32 = 3;
pub const SUBGROUP_ARITHMETIC: u32 = 4;
pub const SUBGROUP_CLUSTERED: u32 = 0x40;

macro_rules! structures {
    ($($name:ident $(= $kind:literal)? { $($field:ident: $type:ty),* $(,)? })*) => {$(
        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct $name { $(pub $field: $type),* }
        $(impl $name {
            /// Every field zero, except the one that names the structure.
            pub fn new() -> Self {
                // All fields are numbers, pointers or arrays of them, for which zero is valid.
                let mut s: Self = unsafe { std::mem::zeroed() };
                s.sType = $kind;
                s
            }
        })?
    )*};
}

structures! {
    ApplicationInfo = 0 { sType: u32, pNext: Next, name: *const c_char, version: u32, engine: *const c_char, engineVersion: u32, apiVersion: u32 }
    InstanceCreateInfo = 1 { sType: u32, pNext: Next, flags: u32, application: *const ApplicationInfo, layerCount: u32, layers: *const *const c_char, extensionCount: u32, extensions: *const *const c_char }
    DeviceQueueCreateInfo = 2 { sType: u32, pNext: Next, flags: u32, family: u32, count: u32, priorities: *const f32 }
    DeviceCreateInfo = 3 { sType: u32, pNext: Next, flags: u32, queueCount: u32, queues: *const DeviceQueueCreateInfo, layerCount: u32, layers: *const *const c_char, extensionCount: u32, extensions: *const *const c_char, features: *const c_void }
    SubmitInfo = 4 { sType: u32, pNext: Next, waitCount: u32, waits: *const Handle, waitStages: *const u32, commandCount: u32, commands: *const Pointer, signalCount: u32, signals: *const Handle }
    MemoryAllocateInfo = 5 { sType: u32, pNext: Next, size: u64, kind: u32 }
    FenceCreateInfo = 8 { sType: u32, pNext: Next, flags: u32 }
    QueryPoolCreateInfo = 11 { sType: u32, pNext: Next, flags: u32, kind: u32, count: u32, statistics: u32 }
    BufferCreateInfo = 12 { sType: u32, pNext: Next, flags: u32, size: u64, usage: u32, sharing: u32, familyCount: u32, families: *const u32 }
    ShaderModuleCreateInfo = 16 { sType: u32, pNext: Next, flags: u32, bytes: usize, code: *const u32 }
    PipelineShaderStageCreateInfo = 18 { sType: u32, pNext: Next, flags: u32, stage: u32, module: Handle, name: *const c_char, specialization: *const c_void }
    ComputePipelineCreateInfo = 29 { sType: u32, pNext: Next, flags: u32, stage: PipelineShaderStageCreateInfo, layout: Handle, base: Handle, baseIndex: i32 }
    PipelineLayoutCreateInfo = 30 { sType: u32, pNext: Next, flags: u32, setCount: u32, sets: *const Handle, rangeCount: u32, ranges: *const PushConstantRange }
    DescriptorSetLayoutCreateInfo = 32 { sType: u32, pNext: Next, flags: u32, count: u32, bindings: *const DescriptorSetLayoutBinding }
    DescriptorPoolCreateInfo = 33 { sType: u32, pNext: Next, flags: u32, maxSets: u32, sizeCount: u32, sizes: *const DescriptorPoolSize }
    DescriptorSetAllocateInfo = 34 { sType: u32, pNext: Next, pool: Handle, count: u32, layouts: *const Handle }
    WriteDescriptorSet = 35 { sType: u32, pNext: Next, set: Handle, binding: u32, element: u32, count: u32, kind: u32, images: *const c_void, buffers: *const DescriptorBufferInfo, views: *const c_void }
    CommandPoolCreateInfo = 39 { sType: u32, pNext: Next, flags: u32, family: u32 }
    CommandBufferAllocateInfo = 40 { sType: u32, pNext: Next, pool: Handle, level: u32, count: u32 }
    CommandBufferBeginInfo = 42 { sType: u32, pNext: Next, flags: u32, inheritance: *const c_void }
    MemoryBarrier = 46 { sType: u32, pNext: Next, before: u32, after: u32 }
    HalfFloatFeatures = 1000082000 { sType: u32, pNext: Next, float16: u32, int8: u32 }
    HalfStorageFeatures = 1000083000 { sType: u32, pNext: Next, buffer: u32, uniform: u32, push: u32, io: u32 }
    MemoryModelFeatures = 1000211000 { sType: u32, pNext: Next, model: u32, deviceScope: u32, chains: u32 }
    SubgroupSizeFeatures = 1000225002 { sType: u32, pNext: Next, control: u32, full: u32 }
    SubgroupProperties = 1000094000 { sType: u32, pNext: Next, size: u32, stages: u32, operations: u32, quad: u32 }
    SubgroupSizeProperties = 1000225000 { sType: u32, pNext: Next, least: u32, most: u32, teams: u32, stages: u32 }
    MatrixProperties = 1000506001 { sType: u32, pNext: Next, rows: u32, columns: u32, terms: u32, left: u32, right: u32, sum: u32, result: u32, saturating: u32, scope: u32 }
    RequiredSubgroupSize = 1000225001 { sType: u32, pNext: Next, size: u32 }
    HostQueryResetFeatures = 1000261000 { sType: u32, pNext: Next, reset: u32 }
    MatrixFeatures = 1000506000 { sType: u32, pNext: Next, matrix: u32, robust: u32 }
    PushConstantRange { stages: u32, offset: u32, bytes: u32 }
    DescriptorSetLayoutBinding { binding: u32, kind: u32, count: u32, stages: u32, samplers: *const c_void }
    DescriptorPoolSize { kind: u32, count: u32 }
    DescriptorBufferInfo { buffer: Handle, offset: u64, range: u64 }
    QueueFamilyProperties { flags: u32, count: u32, timestampBits: u32, granularity: [u32; 3] }
    MemoryType { flags: u32, heap: u32 }
    MemoryHeap { size: u64, flags: u32 }
    MemoryProperties { typeCount: u32, types: [MemoryType; 32], heapCount: u32, heaps: [MemoryHeap; 16] }
    MemoryRequirements { size: u64, alignment: u64, kinds: u32 }
}

/// `VkExtensionProperties`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ExtensionProperties {
    pub name: [c_char; 256],
    pub version: u32,
}

/// `vkGetPhysicalDeviceCooperativeMatrixPropertiesKHR`, which only some drivers have.
pub type ListMatrices = unsafe extern "C" fn(Pointer, *mut u32, *mut MatrixProperties) -> i32;

/// `VkPhysicalDeviceProperties2`, which gives what its next structures ask for.
#[repr(C)]
pub struct MoreDeviceProperties {
    pub sType: u32,
    pub pNext: *mut c_void,
    pub properties: DeviceProperties,
}

/// `VkPhysicalDeviceFeatures2`. The card writes what it has in this structure and the next ones.
#[repr(C)]
pub struct MoreDeviceFeatures {
    pub sType: u32,
    pub pNext: *mut c_void,
    pub features: [u32; 55],
}

/// `VkPhysicalDeviceProperties`, of which only some fields are read.
#[repr(C, align(8))]
pub struct DeviceProperties(pub [u8; 824]);

impl DeviceProperties {
    /// What tells a card and its driver from another: versions, numbers, name and
    /// the identifier that the driver changes when it would compile differently.
    pub fn identity(&self) -> &[u8] {
        &self.0[..292]
    }
    pub fn group_memory(&self) -> u32 {
        u32::from_ne_bytes(self.0[512..516].try_into().unwrap())
    }
    pub fn kind(&self) -> u32 {
        u32::from_ne_bytes(self.0[16..20].try_into().unwrap())
    }
    pub fn name(&self) -> String {
        let name = &self.0[20..276];
        let end = name.iter().position(|b| *b == 0).unwrap_or(name.len());
        String::from_utf8_lossy(&name[..end]).into_owned()
    }
    /// Nanoseconds in one step of the graphics card's clock.
    pub fn clock_step(&self) -> f32 {
        f32::from_ne_bytes(self.0[720..724].try_into().unwrap())
    }
}

type P = Pointer;
type H = Handle;

macro_rules! functions {
    ($($name:ident = $c:literal ($($argument:ty),*) $(-> $result:ty)?;)*) => {
        #[link(name = "vulkan")]
        unsafe extern "C" {
            $(#[link_name = $c] pub fn $name($(_: $argument),*) $(-> $result)?;)*
        }
    };
}

functions! {
    create_instance = "vkCreateInstance"(*const InstanceCreateInfo, Next, *mut P) -> i32;
    destroy_instance = "vkDestroyInstance"(P, Next);
    enumerate_devices = "vkEnumeratePhysicalDevices"(P, *mut u32, *mut P) -> i32;
    device_properties = "vkGetPhysicalDeviceProperties"(P, *mut DeviceProperties);
    more_device_properties = "vkGetPhysicalDeviceProperties2"(P, *mut MoreDeviceProperties);
    more_device_features = "vkGetPhysicalDeviceFeatures2"(P, *mut MoreDeviceFeatures);
    extensions = "vkEnumerateDeviceExtensionProperties"(P, *const c_char, *mut u32, *mut ExtensionProperties) -> i32;
    instance_function = "vkGetInstanceProcAddr"(P, *const c_char) -> *const c_void;
    queue_families = "vkGetPhysicalDeviceQueueFamilyProperties"(P, *mut u32, *mut QueueFamilyProperties);
    memory_properties = "vkGetPhysicalDeviceMemoryProperties"(P, *mut MemoryProperties);
    create_device = "vkCreateDevice"(P, *const DeviceCreateInfo, Next, *mut P) -> i32;
    destroy_device = "vkDestroyDevice"(P, Next);
    device_wait_idle = "vkDeviceWaitIdle"(P) -> i32;
    get_queue = "vkGetDeviceQueue"(P, u32, u32, *mut P);
    create_buffer = "vkCreateBuffer"(P, *const BufferCreateInfo, Next, *mut H) -> i32;
    destroy_buffer = "vkDestroyBuffer"(P, H, Next);
    buffer_requirements = "vkGetBufferMemoryRequirements"(P, H, *mut MemoryRequirements);
    allocate_memory = "vkAllocateMemory"(P, *const MemoryAllocateInfo, Next, *mut H) -> i32;
    free_memory = "vkFreeMemory"(P, H, Next);
    bind_buffer = "vkBindBufferMemory"(P, H, H, u64) -> i32;
    map_memory = "vkMapMemory"(P, H, u64, u64, u32, *mut P) -> i32;
    create_module = "vkCreateShaderModule"(P, *const ShaderModuleCreateInfo, Next, *mut H) -> i32;
    destroy_module = "vkDestroyShaderModule"(P, H, Next);
    create_set_layout = "vkCreateDescriptorSetLayout"(P, *const DescriptorSetLayoutCreateInfo, Next, *mut H) -> i32;
    destroy_set_layout = "vkDestroyDescriptorSetLayout"(P, H, Next);
    create_layout = "vkCreatePipelineLayout"(P, *const PipelineLayoutCreateInfo, Next, *mut H) -> i32;
    destroy_layout = "vkDestroyPipelineLayout"(P, H, Next);
    create_pipelines = "vkCreateComputePipelines"(P, H, u32, *const ComputePipelineCreateInfo, Next, *mut H) -> i32;
    destroy_pipeline = "vkDestroyPipeline"(P, H, Next);
    create_descriptor_pool = "vkCreateDescriptorPool"(P, *const DescriptorPoolCreateInfo, Next, *mut H) -> i32;
    destroy_descriptor_pool = "vkDestroyDescriptorPool"(P, H, Next);
    allocate_sets = "vkAllocateDescriptorSets"(P, *const DescriptorSetAllocateInfo, *mut H) -> i32;
    update_sets = "vkUpdateDescriptorSets"(P, u32, *const WriteDescriptorSet, u32, Next);
    create_command_pool = "vkCreateCommandPool"(P, *const CommandPoolCreateInfo, Next, *mut H) -> i32;
    destroy_command_pool = "vkDestroyCommandPool"(P, H, Next);
    allocate_commands = "vkAllocateCommandBuffers"(P, *const CommandBufferAllocateInfo, *mut P) -> i32;
    begin = "vkBeginCommandBuffer"(P, *const CommandBufferBeginInfo) -> i32;
    end = "vkEndCommandBuffer"(P) -> i32;
    bind_pipeline = "vkCmdBindPipeline"(P, u32, H);
    bind_sets = "vkCmdBindDescriptorSets"(P, u32, H, u32, u32, *const H, u32, *const u32);
    push = "vkCmdPushConstants"(P, H, u32, u32, u32, *const c_void);
    dispatch = "vkCmdDispatch"(P, u32, u32, u32);
    barrier = "vkCmdPipelineBarrier"(P, u32, u32, u32, u32, *const MemoryBarrier, u32, Next, u32, Next);
    timestamp = "vkCmdWriteTimestamp"(P, u32, H, u32);
    create_query_pool = "vkCreateQueryPool"(P, *const QueryPoolCreateInfo, Next, *mut H) -> i32;
    destroy_query_pool = "vkDestroyQueryPool"(P, H, Next);
    reset_queries = "vkResetQueryPool"(P, H, u32, u32);
    query_results = "vkGetQueryPoolResults"(P, H, u32, u32, usize, *mut c_void, u64, u32) -> i32;
    create_fence = "vkCreateFence"(P, *const FenceCreateInfo, Next, *mut H) -> i32;
    destroy_fence = "vkDestroyFence"(P, H, Next);
    reset_fences = "vkResetFences"(P, u32, *const H) -> i32;
    wait_fences = "vkWaitForFences"(P, u32, *const H, u32, u64) -> i32;
    submit = "vkQueueSubmit"(P, u32, *const SubmitInfo, H) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::size_of;

    /// A structure with a wrong size would make the driver read other memory.
    /// The sizes come from the C headers of Vulkan 1.4 on a 64-bit machine.
    #[test]
    fn structures_have_the_size_of_the_c_ones() {
        assert_eq!(size_of::<ApplicationInfo>(), 48);
        assert_eq!(size_of::<InstanceCreateInfo>(), 64);
        assert_eq!(size_of::<DeviceQueueCreateInfo>(), 40);
        assert_eq!(size_of::<DeviceCreateInfo>(), 72);
        assert_eq!(size_of::<SubmitInfo>(), 72);
        assert_eq!(size_of::<MemoryAllocateInfo>(), 32);
        assert_eq!(size_of::<BufferCreateInfo>(), 56);
        assert_eq!(size_of::<ShaderModuleCreateInfo>(), 40);
        assert_eq!(size_of::<PipelineShaderStageCreateInfo>(), 48);
        assert_eq!(size_of::<ComputePipelineCreateInfo>(), 96);
        assert_eq!(size_of::<PipelineLayoutCreateInfo>(), 48);
        assert_eq!(size_of::<DescriptorSetLayoutBinding>(), 24);
        assert_eq!(size_of::<DescriptorSetLayoutCreateInfo>(), 32);
        assert_eq!(size_of::<DescriptorPoolCreateInfo>(), 40);
        assert_eq!(size_of::<DescriptorSetAllocateInfo>(), 40);
        assert_eq!(size_of::<WriteDescriptorSet>(), 64);
        assert_eq!(size_of::<CommandPoolCreateInfo>(), 24);
        assert_eq!(size_of::<CommandBufferAllocateInfo>(), 32);
        assert_eq!(size_of::<CommandBufferBeginInfo>(), 32);
        assert_eq!(size_of::<MemoryBarrier>(), 24);
        assert_eq!(size_of::<QueryPoolCreateInfo>(), 32);
        assert_eq!(size_of::<FenceCreateInfo>(), 24);
        assert_eq!(size_of::<QueueFamilyProperties>(), 24);
        assert_eq!(size_of::<MemoryProperties>(), 520);
        assert_eq!(size_of::<MemoryRequirements>(), 24);
        assert_eq!(size_of::<HalfStorageFeatures>(), 32);
        assert_eq!(size_of::<MemoryModelFeatures>(), 32);
        assert_eq!(size_of::<SubgroupProperties>(), 32);
        assert_eq!(size_of::<SubgroupSizeProperties>(), 32);
        assert_eq!(size_of::<MatrixProperties>(), 56);
        assert_eq!(size_of::<ExtensionProperties>(), 260);
        assert_eq!(size_of::<MoreDeviceProperties>(), 840);
        assert_eq!(size_of::<MoreDeviceFeatures>(), 240);
    }
}
