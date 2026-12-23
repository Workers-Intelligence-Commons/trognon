//! A graphics card, its memory, its kernels, and plans: lists of launches
//! prepared once and run many times.

use crate::{
    glsl::{FEATURES, HALVES, MATRICES, TEAMS, THREADS},
    vk::{self, Handle, Pointer},
};
use std::{
    ffi::{CStr, c_void},
    ptr::null,
    rc::Rc,
    time::Duration,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// No graphics card on this machine speaks Vulkan.
    NoDevice,
    /// The card, or its driver, lacks something the kernels of Trognon need.
    Unsupported,
    /// Not enough memory of the needed kind.
    NoMemory,
    /// The driver refused a kernel.
    RefusedKernel,
    /// The driver gave up on the card, and nothing on this device can be used any more.
    DeviceLost,
    /// The driver failed for another reason, with this code of Vulkan.
    Driver(i32),
}

type Result<T> = std::result::Result<T, Failure>;

fn check(code: i32) -> Result<()> {
    match code {
        vk::SUCCESS => Ok(()),
        vk::DEVICE_LOST => Err(Failure::DeviceLost),
        code => Err(Failure::Driver(code)),
    }
}

struct Raw {
    instance: Pointer,
    device: Pointer,
    queue: Pointer,
    family: u32,
    clock_step: f32,
    memory: vk::MemoryProperties,
}

impl Drop for Raw {
    fn drop(&mut self) {
        unsafe {
            vk::device_wait_idle(self.device);
            vk::destroy_device(self.device, null());
            vk::destroy_instance(self.instance, null());
        }
    }
}

pub struct Device {
    raw: Rc<Raw>,
    properties: vk::DeviceProperties,
    name: String,
    features: Vec<&'static str>,
}

impl Device {
    /// The first graphics card that has what the kernels need.
    pub fn open() -> Result<Device> {
        Device::open_with(&FEATURES, false)
    }

    /// The same, with only these features when the card has them. `processor` asks for a processor
    /// that imitates a graphics card instead, which is slow and only serves to test.
    pub fn open_with(wanted: &[&str], processor: bool) -> Result<Device> {
        let mut application = vk::ApplicationInfo::new();
        application.apiVersion = vk::API_1_3;
        let mut info = vk::InstanceCreateInfo::new();
        info.application = &application;
        let mut instance = std::ptr::null_mut();
        if unsafe { vk::create_instance(&info, null(), &mut instance) } != vk::SUCCESS {
            return Err(Failure::NoDevice);
        }
        let mut cards = [std::ptr::null_mut(); 16];
        let mut count = cards.len() as u32;
        let code = unsafe { vk::enumerate_devices(instance, &mut count, cards.as_mut_ptr()) };
        let mut failure = Failure::NoDevice;
        if code == vk::SUCCESS || code == vk::INCOMPLETE {
            for card in &cards[..count as usize] {
                match open_card(instance, *card, wanted, processor) {
                    Ok(device) => return Ok(device),
                    Err(f) => failure = f,
                }
            }
        }
        unsafe { vk::destroy_instance(instance, null()) };
        Err(failure)
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// What this card has, among the features that some kernels use.
    pub fn features(&self) -> &[&'static str] {
        &self.features
    }

    /// What tells this card and its driver from any other.
    pub(crate) fn identity(&self) -> &[u8] {
        self.properties.identity()
    }

    /// The most bytes a group of threads can keep for itself.
    pub fn group_memory(&self) -> u32 {
        self.properties.group_memory()
    }

    /// Memory that both the processor and the graphics card can use.
    pub fn buffer(&self, bytes: usize) -> Result<Buffer> {
        let raw = &self.raw;
        let mut info = vk::BufferCreateInfo::new();
        // Kernels read small numbers by words of 32 bits, so the last word has to be whole.
        info.size = bytes.max(1).next_multiple_of(4) as u64;
        info.usage = vk::STORAGE_BUFFER_USAGE;
        // From here on, dropping `buffer` gives back what was taken.
        let mut buffer = Buffer {
            raw: raw.clone(),
            handle: 0,
            memory: 0,
            start: std::ptr::null_mut(),
            bytes,
        };
        let mut needs: vk::MemoryRequirements = unsafe { std::mem::zeroed() };
        unsafe {
            check(vk::create_buffer(
                raw.device,
                &info,
                null(),
                &mut buffer.handle,
            ))?;
            vk::buffer_requirements(raw.device, buffer.handle, &mut needs);
        }
        let shared = vk::HOST_VISIBLE | vk::HOST_COHERENT;
        let find = |flags: u32| {
            (0..raw.memory.typeCount).find(|i| {
                needs.kinds >> i & 1 == 1 && raw.memory.types[*i as usize].flags & flags == flags
            })
        };
        let mut allocate = vk::MemoryAllocateInfo::new();
        allocate.size = needs.size;
        allocate.kind = find(shared | vk::DEVICE_LOCAL)
            .or_else(|| find(shared))
            .ok_or(Failure::NoMemory)?;
        unsafe {
            if vk::allocate_memory(raw.device, &allocate, null(), &mut buffer.memory) != 0 {
                return Err(Failure::NoMemory);
            }
            check(vk::bind_buffer(raw.device, buffer.handle, buffer.memory, 0))?;
            let start = &mut buffer.start;
            check(vk::map_memory(
                raw.device,
                buffer.memory,
                0,
                vk::WHOLE_SIZE,
                0,
                start,
            ))?;
        }
        Ok(buffer)
    }

    /// Loads a kernel in SPIR-V that uses the first `buffers` bindings and
    /// `constants` numbers of 32 bits. All the threads of a group are one team when the card can.
    pub fn pipeline(&self, code: &[u32], buffers: usize, constants: usize) -> Result<Pipeline> {
        let device = self.raw.device;
        let mut kernel = Pipeline {
            raw: self.raw.clone(),
            set_layout: 0,
            layout: 0,
            pipeline: 0,
            buffers,
            constants,
        };
        let bindings: Vec<_> = (0..buffers as u32)
            .map(|binding| vk::DescriptorSetLayoutBinding {
                binding,
                kind: vk::STORAGE_BUFFER,
                count: 1,
                stages: vk::COMPUTE_STAGE,
                samplers: null(),
            })
            .collect();
        let mut sets = vk::DescriptorSetLayoutCreateInfo::new();
        sets.count = buffers as u32;
        sets.bindings = bindings.as_ptr();
        let range = vk::PushConstantRange {
            stages: vk::COMPUTE_STAGE,
            offset: 0,
            bytes: constants as u32 * 4,
        };
        let mut module_info = vk::ShaderModuleCreateInfo::new();
        module_info.bytes = size_of_val(code);
        module_info.code = code.as_ptr();
        let mut size = vk::RequiredSubgroupSize::new();
        size.size = THREADS;
        let mut info = vk::ComputePipelineCreateInfo::new();
        info.stage = vk::PipelineShaderStageCreateInfo::new();
        if self.features.contains(&TEAMS) {
            info.stage.pNext = &size as *const _ as *const c_void;
            info.stage.flags = vk::FULL_SUBGROUPS;
        }
        info.stage.stage = vk::COMPUTE_STAGE;
        info.stage.name = c"main".as_ptr();
        unsafe {
            check(vk::create_set_layout(
                device,
                &sets,
                null(),
                &mut kernel.set_layout,
            ))?;
            let mut layout = vk::PipelineLayoutCreateInfo::new();
            layout.setCount = 1;
            layout.sets = &kernel.set_layout;
            layout.rangeCount = (constants > 0) as u32;
            layout.ranges = &range;
            check(vk::create_layout(
                device,
                &layout,
                null(),
                &mut kernel.layout,
            ))?;
            let mut module = 0;
            if vk::create_module(device, &module_info, null(), &mut module) != 0 {
                return Err(Failure::RefusedKernel);
            }
            info.stage.module = module;
            info.layout = kernel.layout;
            let code = vk::create_pipelines(device, 0, 1, &info, null(), &mut kernel.pipeline);
            vk::destroy_module(device, module, null());
            if code != 0 {
                return Err(Failure::RefusedKernel);
            }
        }
        Ok(kernel)
    }

    /// Prepares launches that run one after the other, each seeing what the ones before wrote.
    pub fn plan(&self, launches: &[Launch]) -> Result<Plan> {
        self.plan_stretches(&[launches])
    }

    /// The same, with a time for each stretch of launches.
    pub fn plan_stretches(&self, stretches: &[&[Launch]]) -> Result<Plan> {
        let launches: Vec<Launch> = stretches.concat();
        let device = self.raw.device;
        let mut plan = Plan {
            raw: self.raw.clone(),
            commands: std::ptr::null_mut(),
            command_pool: 0,
            descriptor_pool: 0,
            queries: 0,
            stretches: stretches.len(),
            fence: 0,
            _kept: launches
                .iter()
                .map(|l| (l.pipeline.clone(), l.buffers.to_vec()))
                .collect(),
        };
        let buffers: usize = launches.iter().map(|l| l.buffers.len()).sum();
        let size = vk::DescriptorPoolSize {
            kind: vk::STORAGE_BUFFER,
            count: buffers.max(1) as u32,
        };
        let mut pool = vk::DescriptorPoolCreateInfo::new();
        pool.maxSets = launches.len().max(1) as u32;
        pool.sizeCount = 1;
        pool.sizes = &size;
        let mut command_pool = vk::CommandPoolCreateInfo::new();
        command_pool.family = self.raw.family;
        let mut queries = vk::QueryPoolCreateInfo::new();
        queries.kind = vk::QUERY_TIMESTAMP;
        queries.count = stretches.len() as u32 + 1;
        unsafe {
            check(vk::create_descriptor_pool(
                device,
                &pool,
                null(),
                &mut plan.descriptor_pool,
            ))?;
            check(vk::create_command_pool(
                device,
                &command_pool,
                null(),
                &mut plan.command_pool,
            ))?;
            check(vk::create_query_pool(
                device,
                &queries,
                null(),
                &mut plan.queries,
            ))?;
            check(vk::create_fence(
                device,
                &vk::FenceCreateInfo::new(),
                null(),
                &mut plan.fence,
            ))?;
            let mut allocate = vk::CommandBufferAllocateInfo::new();
            allocate.pool = plan.command_pool;
            allocate.count = 1;
            check(vk::allocate_commands(device, &allocate, &mut plan.commands))?;
            check(vk::begin(plan.commands, &vk::CommandBufferBeginInfo::new()))?;
            // A first stamp at the end of the pipeline, like the second, comes late when
            // the card was idle, and short plans then seem to take no time.
            vk::timestamp(plan.commands, vk::PIPELINE_STAGE_TOP, plan.queries, 0);
            for (at, stretch) in stretches.iter().enumerate() {
                for launch in *stretch {
                    plan.record(launch)?;
                }
                // The barrier after each launch holds the entry of the pipeline until its end.
                // A stamp at the end of the pipeline can wait for the next stretch as well.
                let last = at + 1 == stretches.len();
                let stage = if last {
                    vk::PIPELINE_STAGE_BOTTOM
                } else {
                    vk::PIPELINE_STAGE_TOP
                };
                vk::timestamp(plan.commands, stage, plan.queries, at as u32 + 1);
            }
            check(vk::end(plan.commands))?;
        }
        Ok(plan)
    }
}

const MATRIX_EXTENSION: &CStr = c"VK_KHR_cooperative_matrix";

/// Whether the card multiplies matrices as the kernels do: 16 by 16 numbers of 16 bits, added in
/// 32 bits, by the threads of a team.
fn has_matrices(instance: Pointer, card: Pointer) -> bool {
    let mut count = 0;
    let known = unsafe { vk::extensions(card, null(), &mut count, std::ptr::null_mut()) };
    let empty = vk::ExtensionProperties {
        name: [0; 256],
        version: 0,
    };
    let mut extensions = vec![empty; count as usize];
    let listed = unsafe { vk::extensions(card, null(), &mut count, extensions.as_mut_ptr()) };
    let named = |e: &vk::ExtensionProperties| unsafe {
        CStr::from_ptr(e.name.as_ptr()) == MATRIX_EXTENSION
    };
    if known != vk::SUCCESS || listed != vk::SUCCESS || !extensions.iter().any(named) {
        return false;
    }
    let name = c"vkGetPhysicalDeviceCooperativeMatrixPropertiesKHR";
    let list = unsafe { vk::instance_function(instance, name.as_ptr()) };
    if list.is_null() {
        return false;
    }
    let list: vk::ListMatrices = unsafe { std::mem::transmute(list) };
    let mut kinds = [vk::MatrixProperties::new(); 256];
    let mut count = kinds.len() as u32;
    let code = unsafe { list(card, &mut count, kinds.as_mut_ptr()) };
    (code == vk::SUCCESS || code == vk::INCOMPLETE)
        && kinds[..count as usize].iter().any(|k| {
            (k.rows, k.columns, k.terms) == (16, 16, 16)
                && (k.left, k.right) == (vk::HALF, vk::HALF)
                && (k.sum, k.result) == (vk::SINGLE, vk::SINGLE)
                && k.scope == vk::TEAM
        })
}

fn open_card(instance: Pointer, card: Pointer, wanted: &[&str], processor: bool) -> Result<Device> {
    let mut properties = vk::DeviceProperties([0; 824]);
    let mut memory: vk::MemoryProperties = unsafe { std::mem::zeroed() };
    let mut families: [vk::QueueFamilyProperties; 16] = unsafe { std::mem::zeroed() };
    let mut count = families.len() as u32;
    unsafe {
        vk::device_properties(card, &mut properties);
        vk::memory_properties(card, &mut memory);
        vk::queue_families(card, &mut count, families.as_mut_ptr());
    }
    if (properties.kind() == vk::PROCESSOR) != processor {
        return Err(Failure::NoDevice);
    }
    let mut sizes = vk::SubgroupSizeProperties::new();
    let mut together = vk::SubgroupProperties::new();
    together.pNext = &mut sizes as *mut _ as *const c_void;
    let mut more = vk::MoreDeviceProperties {
        sType: vk::MORE_DEVICE_PROPERTIES,
        pNext: &mut together as *mut _ as *mut c_void,
        properties: vk::DeviceProperties([0; 824]),
    };
    unsafe { vk::more_device_properties(card, &mut more) };
    let mut storage = vk::HalfStorageFeatures::new();
    let mut half = vk::HalfFloatFeatures::new();
    let mut teams = vk::SubgroupSizeFeatures::new();
    let mut model = vk::MemoryModelFeatures::new();
    model.pNext = &mut teams as *mut _ as *const c_void;
    half.pNext = &mut model as *mut _ as *const c_void;
    storage.pNext = &mut half as *mut _ as *const c_void;
    let mut can = vk::MoreDeviceFeatures {
        sType: vk::MORE_DEVICE_FEATURES,
        pNext: &mut storage as *mut _ as *mut c_void,
        features: [0; 55],
    };
    unsafe { vk::more_device_features(card, &mut can) };
    if storage.buffer == 0 {
        return Err(Failure::Unsupported);
    }
    let adds = vk::SUBGROUP_ARITHMETIC | vk::SUBGROUP_CLUSTERED;
    let has_teams = together.stages & sizes.stages & vk::COMPUTE_STAGE != 0
        && together.operations & adds == adds
        && (sizes.least..=sizes.most).contains(&THREADS)
        && (teams.control, teams.full) == (1, 1);
    let has = |feature: &str| match feature {
        // The kernels for matrices need teams of a known size.
        MATRICES => {
            wanted.contains(&TEAMS) && has_teams && model.model == 1 && has_matrices(instance, card)
        }
        TEAMS => has_teams,
        HALVES => half.float16 == 1,
        _ => false,
    };
    let features = FEATURES.into_iter();
    let features: Vec<_> = features.filter(|f| wanted.contains(f) && has(f)).collect();
    let uses = |feature: &str| features.contains(&feature);
    let matrices = uses(MATRICES);
    // A queue without graphics does not wait for what draws the screen.
    let usable =
        |i: &usize| families[*i].flags & vk::QUEUE_COMPUTE != 0 && families[*i].timestampBits != 0;
    let family = (0..count as usize)
        .filter(usable)
        .min_by_key(|i| families[*i].flags & vk::QUEUE_GRAPHICS)
        .ok_or(Failure::Unsupported)? as u32;

    // Only what serves is asked for, because a card can refuse the rest.
    let mut matrix = vk::MatrixFeatures::new();
    matrix.matrix = 1;
    let mut model = vk::MemoryModelFeatures::new();
    model.model = 1;
    model.pNext = &matrix as *const _ as *const c_void;
    let mut teams = vk::SubgroupSizeFeatures::new();
    (teams.control, teams.full) = (uses(TEAMS) as u32, uses(TEAMS) as u32);
    if matrices {
        teams.pNext = &model as *const _ as *const c_void;
    }
    let mut reset = vk::HostQueryResetFeatures::new();
    reset.reset = 1;
    reset.pNext = &teams as *const _ as *const c_void;
    let mut half = vk::HalfFloatFeatures::new();
    half.float16 = uses(HALVES) as u32;
    half.pNext = &reset as *const _ as *const c_void;
    let mut storage = vk::HalfStorageFeatures::new();
    storage.buffer = 1;
    storage.pNext = &half as *const _ as *const c_void;

    let priority = 1.0;
    let mut queue_info = vk::DeviceQueueCreateInfo::new();
    queue_info.family = family;
    queue_info.count = 1;
    queue_info.priorities = &priority;
    let extensions = [MATRIX_EXTENSION.as_ptr()];
    let mut info = vk::DeviceCreateInfo::new();
    info.pNext = &storage as *const _ as *const c_void;
    info.queueCount = 1;
    info.queues = &queue_info;
    info.extensionCount = matrices as u32;
    info.extensions = extensions.as_ptr();
    let (mut device, mut queue) = (std::ptr::null_mut(), std::ptr::null_mut());
    unsafe {
        if vk::create_device(card, &info, null(), &mut device) != vk::SUCCESS {
            return Err(Failure::Unsupported);
        }
        vk::get_queue(device, family, 0, &mut queue);
    }
    let clock_step = properties.clock_step();
    Ok(Device {
        name: properties.name(),
        features,
        properties,
        raw: Rc::new(Raw {
            instance,
            device,
            queue,
            family,
            clock_step,
            memory,
        }),
    })
}

pub struct Buffer {
    raw: Rc<Raw>,
    handle: Handle,
    memory: Handle,
    start: Pointer,
    bytes: usize,
}

/// A number whose bits a kernel can read, and for which any bits are a value.
pub trait Plain: Copy {}
impl Plain for u8 {}
impl Plain for u16 {}
impl Plain for u32 {}
impl Plain for f32 {}

/// The memory of a card is often not in the caches of the processor, which then reads it a few
/// bytes at a time. This instruction reads 16 of them, and keeps the 64 around for the next.
///
/// # Safety
/// Both places hold this many bytes, and `from` is a multiple of 16.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "sse4.1")]
unsafe fn stream(from: *const u8, to: *mut u8, bytes: usize) {
    use std::arch::x86_64::{_mm_mfence, _mm_storeu_si128, _mm_stream_load_si128};
    unsafe {
        // What the card wrote before has to be seen.
        _mm_mfence();
        for at in (0..bytes).step_by(16) {
            _mm_storeu_si128(
                to.add(at).cast(),
                _mm_stream_load_si128(from.add(at).cast()),
            );
        }
    }
}

/// # Safety
/// Both places hold this many bytes.
unsafe fn copy_from_card(from: *const u8, to: *mut u8, bytes: usize) {
    let mut done = 0;
    #[cfg(target_arch = "x86_64")]
    if from.cast::<u128>().is_aligned() && is_x86_feature_detected!("sse4.1") {
        done = bytes / 16 * 16;
        unsafe { stream(from, to, done) }
    }
    unsafe { std::ptr::copy_nonoverlapping(from.add(done), to.add(done), bytes - done) }
}

impl Buffer {
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Copies numbers to the start of the buffer.
    pub fn write<T: Plain>(&self, numbers: &[T]) {
        assert!(
            size_of_val(numbers) <= self.bytes,
            "the buffer is too small"
        );
        // `Plan::run` returns only when the graphics card has finished, so nothing else uses it.
        unsafe {
            std::ptr::copy_nonoverlapping(numbers.as_ptr(), self.start.cast(), numbers.len());
        }
    }

    /// Copies numbers from the start of the buffer.
    pub fn read_into<T: Plain>(&self, numbers: &mut [T]) {
        let bytes = size_of_val(numbers);
        assert!(bytes <= self.bytes, "the buffer is too small");
        unsafe { copy_from_card(self.start.cast(), numbers.as_mut_ptr().cast(), bytes) }
    }

    pub fn read<T: Plain>(&self) -> Vec<T> {
        let count = self.bytes / size_of::<T>();
        let mut numbers: Vec<T> = Vec::with_capacity(count);
        unsafe {
            let bytes = count * size_of::<T>();
            copy_from_card(self.start.cast(), numbers.as_mut_ptr().cast(), bytes);
            numbers.set_len(count);
        }
        numbers
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe {
            vk::destroy_buffer(self.raw.device, self.handle, null());
            vk::free_memory(self.raw.device, self.memory, null());
        }
    }
}

pub struct Pipeline {
    raw: Rc<Raw>,
    set_layout: Handle,
    layout: Handle,
    pipeline: Handle,
    buffers: usize,
    constants: usize,
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        unsafe {
            vk::destroy_pipeline(self.raw.device, self.pipeline, null());
            vk::destroy_layout(self.raw.device, self.layout, null());
            vk::destroy_set_layout(self.raw.device, self.set_layout, null());
        }
    }
}

#[derive(Clone, Copy)]
pub struct Launch<'a> {
    pub pipeline: &'a Rc<Pipeline>,
    pub buffers: &'a [Rc<Buffer>],
    pub constants: &'a [u32],
    pub groups: [u32; 3],
}

pub struct Plan {
    raw: Rc<Raw>,
    commands: Pointer,
    command_pool: Handle,
    descriptor_pool: Handle,
    queries: Handle,
    stretches: usize,
    fence: Handle,
    _kept: Vec<(Rc<Pipeline>, Vec<Rc<Buffer>>)>,
}

impl Plan {
    unsafe fn record(&self, launch: &Launch) -> Result<()> {
        let (device, pipeline) = (self.raw.device, launch.pipeline);
        assert_eq!(
            launch.buffers.len(),
            pipeline.buffers,
            "buffers of the launch"
        );
        assert_eq!(
            launch.constants.len(),
            pipeline.constants,
            "constants of the launch"
        );
        let infos: Vec<_> = launch
            .buffers
            .iter()
            .map(|b| vk::DescriptorBufferInfo {
                buffer: b.handle,
                offset: 0,
                range: vk::WHOLE_SIZE,
            })
            .collect();
        let mut allocate = vk::DescriptorSetAllocateInfo::new();
        allocate.pool = self.descriptor_pool;
        allocate.count = 1;
        allocate.layouts = &pipeline.set_layout;
        let mut set = 0;
        let mut write = vk::WriteDescriptorSet::new();
        write.count = infos.len() as u32;
        write.kind = vk::STORAGE_BUFFER;
        write.buffers = infos.as_ptr();
        let mut barrier = vk::MemoryBarrier::new();
        barrier.before = vk::SHADER_WRITE;
        barrier.after = vk::SHADER_READ | vk::SHADER_WRITE;
        let [x, y, z] = launch.groups;
        let stage = vk::PIPELINE_STAGE_COMPUTE;
        unsafe {
            check(vk::allocate_sets(device, &allocate, &mut set))?;
            write.set = set;
            vk::update_sets(device, 1, &write, 0, null());
            vk::bind_pipeline(self.commands, 1, pipeline.pipeline);
            vk::bind_sets(self.commands, 1, pipeline.layout, 0, 1, &set, 0, null());
            if pipeline.constants > 0 {
                let bytes = pipeline.constants as u32 * 4;
                let constants = launch.constants.as_ptr().cast();
                vk::push(
                    self.commands,
                    pipeline.layout,
                    vk::COMPUTE_STAGE,
                    0,
                    bytes,
                    constants,
                );
            }
            vk::dispatch(self.commands, x, y, z);
            vk::barrier(
                self.commands,
                stage,
                stage,
                0,
                1,
                &barrier,
                0,
                null(),
                0,
                null(),
            );
        }
        Ok(())
    }

    /// Runs every launch, waits for the end, and gives the time the graphics card took.
    pub fn run(&self) -> Result<Duration> {
        Ok(self.run_stretches()?.iter().sum())
    }

    /// The same, with the time of each stretch.
    pub fn run_stretches(&self) -> Result<Vec<Duration>> {
        let device = self.raw.device;
        let mut submit = vk::SubmitInfo::new();
        submit.commandCount = 1;
        submit.commands = &self.commands;
        let mut times = vec![0u64; self.stretches + 1];
        let count = times.len() as u32;
        unsafe {
            vk::reset_queries(device, self.queries, 0, count);
            check(vk::reset_fences(device, 1, &self.fence))?;
            check(vk::submit(self.raw.queue, 1, &submit, self.fence))?;
            // Without a limit, because the card would go on writing after it. When a calculation
            // never ends, the driver stops it and the device is lost.
            check(vk::wait_fences(device, 1, &self.fence, 1, u64::MAX))?;
            let start = times.as_mut_ptr().cast();
            check(vk::query_results(
                device,
                self.queries,
                0,
                count,
                times.len() * 8,
                start,
                8,
                vk::QUERY_64_WAIT,
            ))?;
        }
        let time = |ends: &[u64]| {
            let nanoseconds = (ends[1] - ends[0]) as f64 * self.raw.clock_step as f64;
            Duration::from_nanos(nanoseconds as u64)
        };
        Ok(times.windows(2).map(time).collect())
    }
}

impl Drop for Plan {
    fn drop(&mut self) {
        let device = self.raw.device;
        unsafe {
            // A run that failed may still be using all of this.
            vk::device_wait_idle(device);
            vk::destroy_fence(device, self.fence, null());
            vk::destroy_query_pool(device, self.queries, null());
            vk::destroy_command_pool(device, self.command_pool, null());
            vk::destroy_descriptor_pool(device, self.descriptor_pool, null());
        }
    }
}
