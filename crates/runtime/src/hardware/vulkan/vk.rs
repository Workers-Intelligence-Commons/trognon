//! The part of the C interface of Vulkan that Trognon calls. Names and layouts come from the Vulkan
//! specification, without their `Vk` or `vk` prefix.
#![allow(non_snake_case)]

use std::{
    ffi::{c_char, c_void},
    sync::OnceLock,
};

pub type Handle = u64;
pub type Pointer = *mut c_void;
pub type Next = *const c_void;

pub const SUCCESS: i32 = 0;
/// Something that was asked for is not there yet.
pub const NOT_READY: i32 = 1;
pub const DEVICE_LOST: i32 = -4;
pub const API_1_3: u32 = (1 << 22) | (3 << 12);
pub const WHOLE_SIZE: u64 = u64::MAX;
pub const COMPUTE_STAGE: u32 = 0x20;
/// The groups of this pipeline can be counted from another one than the first.
pub const DISPATCH_FROM: u32 = 0x10;
/// Every team of threads is full.
pub const FULL_SUBGROUPS: u32 = 2;
pub const STORAGE_BUFFER_USAGE: u32 = 0x20;
pub const QUEUE_GRAPHICS: u32 = 1;
pub const QUEUE_COMPUTE: u32 = 2;
pub const DEVICE_LOCAL: u32 = 1;
pub const HOST_VISIBLE: u32 = 2;
pub const HOST_COHERENT: u32 = 4;
pub const PIPELINE_STAGE_COMPUTE: u32 = 0x800;
pub const PIPELINE_STAGE_TOP: u32 = 1;
pub const PIPELINE_STAGE_HOST: u32 = 0x4000;
pub const PIPELINE_STAGE_ALL: u32 = 0x10000;
pub const HOST_READ: u32 = 0x2000;
pub const ANY_READ: u32 = 0x8000;
pub const ANY_WRITE: u32 = 0x10000;
pub const SHADER_WRITE: u32 = 0x40;
pub const QUERY_TIMESTAMP: u32 = 2;
pub const QUERY_64: u32 = 1;
/// The kind of a device that is a processor.
pub const PROCESSOR: u32 = 4;
pub const MORE_DEVICE_FEATURES: u32 = 1000059000;
pub const MORE_DEVICE_PROPERTIES: u32 = 1000059001;
pub const MORE_MEMORY_PROPERTIES: u32 = 1000059006;
pub const ADDRESS_USAGE: u32 = 0x20000;
pub const COPY_USAGE: u32 = 3;
pub const ALLOCATE_ADDRESS: u32 = 2;
pub const NO_HOST_MEMORY: i32 = -1;
pub const NO_DEVICE_MEMORY: i32 = -2;
/// The rank of `shaderFloat64` among the features.
pub const FLOAT_64: usize = 39;
/// The rank of `shaderInt64`.
pub const NATURAL_64: usize = 40;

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
    CommandPoolCreateInfo = 39 { sType: u32, pNext: Next, flags: u32, family: u32 }
    CommandBufferAllocateInfo = 40 { sType: u32, pNext: Next, pool: Handle, level: u32, count: u32 }
    CommandBufferBeginInfo = 42 { sType: u32, pNext: Next, flags: u32, inheritance: *const c_void }
    MemoryBarrier = 46 { sType: u32, pNext: Next, before: u32, after: u32 }
    HalfStorageFeatures = 1000083000 { sType: u32, pNext: Next, buffer: u32, uniform: u32, push: u32, io: u32 }
    MaintenanceFeatures = 1000413000 { sType: u32, pNext: Next, maintenance4: u32 }
    SubgroupSizes = 1000225000 { sType: u32, pNext: Next, smallest: u32, largest: u32, most: u32, stages: u32 }
    SubgroupSize = 1000225001 { sType: u32, pNext: Next, size: u32 }
    SubgroupSizeFeatures = 1000225002 { sType: u32, pNext: Next, control: u32, full: u32 }
    SubgroupProperties = 1000094000 { sType: u32, pNext: Next, size: u32, stages: u32, operations: u32, quad: u32 }
    FloatControls = 1000197000 { sType: u32, pNext: Next, denormBehavior: u32, roundingBehavior: u32, preserves: [u32; 3], keepsSmall: [u32; 3], dropsSmall: [u32; 3], roundsToEven: [u32; 3], roundsToZero: [u32; 3] }
    HostQueryResetFeatures = 1000261000 { sType: u32, pNext: Next, reset: u32 }
    MemoryAllocateFlagsInfo = 1000060000 { sType: u32, pNext: Next, flags: u32, devices: u32 }
    BufferAddressInfo = 1000244001 { sType: u32, pNext: Next, buffer: Handle }
    AddressFeatures = 1000257000 { sType: u32, pNext: Next, address: u32, replay: u32, devices: u32 }
    MemoryBudget = 1000237000 { sType: u32, pNext: Next, budget: [u64; 16], usage: [u64; 16] }
    SpecializationEntry { name: u32, offset: u32, bytes: usize }
    Specialization { count: u32, places: *const SpecializationEntry, bytes: usize, numbers: *const c_void }
    BufferCopy { from: u64, to: u64, bytes: u64 }
    PushConstantRange { stages: u32, offset: u32, bytes: u32 }
    QueueFamilyProperties { flags: u32, count: u32, timestampBits: u32, granularity: [u32; 3] }
    MemoryType { flags: u32, heap: u32 }
    MemoryHeap { size: u64, flags: u32 }
    MemoryProperties { typeCount: u32, types: [MemoryType; 32], heapCount: u32, heaps: [MemoryHeap; 16] }
    MemoryRequirements { size: u64, alignment: u64, kinds: u32 }
    DriverProperties = 1000196000 { sType: u32, pNext: Next, number: u32, name: [c_char; 256], about: [c_char; 256], conformance: [u8; 4] }
    UnitsOfAmd = 1000227000 { sType: u32, pNext: Next, features: u32, units: u32 }
    UnitsOfNvidia = 1000154001 { sType: u32, pNext: Next, units: u32, teams: u32 }
    MostMemory = 1000168000 { sType: u32, pNext: Next, descriptors: u32, bytes: u64 }
    PlaceOnBus = 1000212000 { sType: u32, pNext: Next, domain: u32, bus: u32, device: u32, function: u32 }
    MostBuffer = 1000413001 { sType: u32, pNext: Next, bytes: u64 }
}

/// `VkExtensionProperties`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ExtensionProperties {
    pub name: [c_char; 256],
    pub version: u32,
}

/// `VkPhysicalDeviceProperties2`, which gives what its next structures ask for.
#[repr(C)]
pub struct MoreDeviceProperties {
    pub sType: u32,
    pub pNext: *mut c_void,
    pub properties: DeviceProperties,
}

/// `VkPhysicalDeviceMemoryProperties2`.
#[repr(C)]
pub struct MoreMemoryProperties {
    pub sType: u32,
    pub pNext: *mut c_void,
    pub properties: MemoryProperties,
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
    pub fn name(&self) -> String {
        String::from_utf8_lossy(self.0[20..276].split(|&x| x == 0).next().unwrap_or(&[])).into()
    }
    /// The number of its maker, then that of its model.
    pub fn numbers(&self) -> [u32; 2] {
        [8, 12].map(|at| u32::from_ne_bytes(self.0[at..at + 4].try_into().unwrap()))
    }
    /// The version of the driver, and the identifier that it changes when it would compile differently.
    pub fn driver(&self) -> [&[u8]; 2] {
        [&self.0[4..8], &self.0[276..292]]
    }
    /// How many groups can be started at once, across and down.
    /// The bytes that a launch can receive, those that a group can share, and the threads that it can have.
    pub fn most_for_kernels(&self) -> [u32; 3] {
        [328, 512, 528].map(|at| u32::from_ne_bytes(self.0[at..at + 4].try_into().unwrap()))
    }
    pub fn most_groups(&self) -> [u32; 3] {
        [516, 520, 524].map(|at| u32::from_ne_bytes(self.0[at..at + 4].try_into().unwrap()))
    }
    pub fn kind(&self) -> u32 {
        u32::from_ne_bytes(self.0[16..20].try_into().unwrap())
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
        /// The functions of the driver, found while running, so that the library also works without Vulkan.
        pub struct Functions { $(pub $name: unsafe extern "C" fn($($argument),*) $(-> $result)?),* }
        impl Functions {
            fn find(library: *mut c_void) -> Option<Functions> {
                Some(Functions { $($name: unsafe {
                    let found = system::function(library, concat!($c, "\0").as_ptr().cast());
                    if found.is_null() { return None; }
                    std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($argument),*) $(-> $result)?>(found)
                }),* })
            }
        }
    };
}

/// None when this machine has no Vulkan.
pub fn functions() -> Option<&'static Functions> {
    static FOUND: OnceLock<Option<Functions>> = OnceLock::new();
    let find = || Functions::find(unsafe { system::library() });
    FOUND.get_or_init(find).as_ref()
}

#[cfg(unix)]
mod system {
    use std::ffi::{c_char, c_int, c_void};
    unsafe extern "C" {
        fn dlopen(name: *const c_char, how: c_int) -> *mut c_void;
        fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    pub unsafe fn library() -> *mut c_void {
        const NOW: c_int = 2;
        unsafe { dlopen(c"libvulkan.so.1".as_ptr(), NOW) }
    }
    pub unsafe fn function(library: *mut c_void, name: *const c_char) -> *mut c_void {
        if library.is_null() { library } else { unsafe { dlsym(library, name) } }
    }
}

#[cfg(windows)]
mod system {
    use std::ffi::{c_char, c_void};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryA(name: *const c_char) -> *mut c_void;
        fn GetProcAddress(library: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    pub unsafe fn library() -> *mut c_void {
        unsafe { LoadLibraryA(c"vulkan-1.dll".as_ptr()) }
    }
    pub unsafe fn function(library: *mut c_void, name: *const c_char) -> *mut c_void {
        if library.is_null() { library } else { unsafe { GetProcAddress(library, name) } }
    }
}

functions! {
    create_instance = "vkCreateInstance"(*const InstanceCreateInfo, Next, *mut P) -> i32;
    destroy_instance = "vkDestroyInstance"(P, Next);
    enumerate_devices = "vkEnumeratePhysicalDevices"(P, *mut u32, *mut P) -> i32;
    more_device_properties = "vkGetPhysicalDeviceProperties2"(P, *mut MoreDeviceProperties);
    more_device_features = "vkGetPhysicalDeviceFeatures2"(P, *mut MoreDeviceFeatures);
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
    create_layout = "vkCreatePipelineLayout"(P, *const PipelineLayoutCreateInfo, Next, *mut H) -> i32;
    destroy_layout = "vkDestroyPipelineLayout"(P, H, Next);
    create_pipelines = "vkCreateComputePipelines"(P, H, u32, *const ComputePipelineCreateInfo, Next, *mut H) -> i32;
    destroy_pipeline = "vkDestroyPipeline"(P, H, Next);
    create_command_pool = "vkCreateCommandPool"(P, *const CommandPoolCreateInfo, Next, *mut H) -> i32;
    destroy_command_pool = "vkDestroyCommandPool"(P, H, Next);
    allocate_commands = "vkAllocateCommandBuffers"(P, *const CommandBufferAllocateInfo, *mut P) -> i32;
    begin = "vkBeginCommandBuffer"(P, *const CommandBufferBeginInfo) -> i32;
    end = "vkEndCommandBuffer"(P) -> i32;
    bind_pipeline = "vkCmdBindPipeline"(P, u32, H);
    push = "vkCmdPushConstants"(P, H, u32, u32, u32, *const c_void);
    dispatch = "vkCmdDispatch"(P, u32, u32, u32);
    dispatch_from = "vkCmdDispatchBase"(P, u32, u32, u32, u32, u32, u32);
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
    buffer_address = "vkGetBufferDeviceAddress"(P, *const BufferAddressInfo) -> u64;
    copy_buffer = "vkCmdCopyBuffer"(P, H, H, u32, *const BufferCopy);
    more_memory_properties = "vkGetPhysicalDeviceMemoryProperties2"(P, *mut MoreMemoryProperties);
    extensions = "vkEnumerateDeviceExtensionProperties"(P, *const c_char, *mut u32, *mut ExtensionProperties) -> i32;
    reset_commands = "vkResetCommandPool"(P, H, u32) -> i32;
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
        assert_eq!(size_of::<SubgroupProperties>(), 32);
        assert_eq!(size_of::<SubgroupSizes>(), 32);
        assert_eq!(size_of::<SubgroupSize>(), 24);
        assert_eq!(size_of::<SubgroupSizeFeatures>(), 24);
        assert_eq!(size_of::<FloatControls>(), 88);
        assert_eq!(size_of::<MemoryAllocateFlagsInfo>(), 24);
        assert_eq!(size_of::<BufferAddressInfo>(), 24);
        assert_eq!(size_of::<AddressFeatures>(), 32);
        assert_eq!(size_of::<MemoryBudget>(), 272);
        assert_eq!(size_of::<BufferCopy>(), 24);
        assert_eq!(size_of::<SpecializationEntry>(), 16);
        assert_eq!(size_of::<Specialization>(), 32);
        assert_eq!(size_of::<MoreMemoryProperties>(), 536);
        assert_eq!(size_of::<MaintenanceFeatures>(), 24);
        assert_eq!(size_of::<MostMemory>(), 32);
        assert_eq!(size_of::<MostBuffer>(), 24);
        assert_eq!(size_of::<ExtensionProperties>(), 260);
        assert_eq!(size_of::<MoreDeviceProperties>(), 840);
        assert_eq!(size_of::<MoreDeviceFeatures>(), 240);
    }
}
