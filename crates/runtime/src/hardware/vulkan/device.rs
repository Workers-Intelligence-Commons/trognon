//! A graphics card, its memory and what runs on it.

use crate::hardware::vulkan::{
    join::Pieces,
    vk::{self, Functions, Handle, Pointer},
};
use std::{
    collections::HashMap,
    ffi::{CStr, c_char, c_void},
    ptr::{null, null_mut},
    time::Duration,
};
use crate::kernel_selection::basic_operations::Code;
use crate::hardware::backend::{Backend, Done, Kernel};
use crate::kernel_selection::requests::{Failure, KernelWork, Launch, Memory, Outside, Prepared, Threads};
use crate::kernel_selection::fastest_plan::fingerprint::fingerprint;
use crate::hardware::groups;
use crate::hardware::screen::longest;

type Result<T> = std::result::Result<T, Failure>;

fn check(code: i32) -> Result<()> {
    match code {
        vk::SUCCESS => Ok(()),
        vk::DEVICE_LOST => Err(Failure::Lost),
        vk::NO_HOST_MEMORY | vk::NO_DEVICE_MEMORY => Err(Failure::NoRoom),
        code => Err(Failure::Driver(code)),
    }
}

/// A part of the memory, that the processor can also see when `start` is not null.
struct Buffer {
    handle: Handle,
    memory: Handle,
    address: u64,
    start: *mut u8,
    bytes: u64,
}

/// The layout of `Mistake` in `base.glsl`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Mistake {
    place: f64,
    size: f64,
    is_there: u32,
    step: u32,
    unfinished: u32,
    /// The bytes that C adds at the end.
    nothing: u32,
}

pub struct Device {
    vk: &'static Functions,
    instance: Pointer,
    card: Pointer,
    device: Pointer,
    queue: Pointer,
    clock_step: f64,
    /// How many threads the hardware runs as one. A group of the base has this many.
    team: u32,
    /// The sizes that such a team can have when a kernel asks for one.
    teams: Option<(u32, u32)>,
    most_groups: [u32; 3],
    /// The most bytes that a launch receives, bytes that a group shares and threads that it has.
    most: [u32; 3],
    memory: vk::MemoryProperties,
    can_say_budget: bool,
    /// The most bytes of one memory.
    largest_memory: u64,
    longest: Duration,
    facts: Vec<(&'static str, String)>,
    command_pool: Handle,
    commands: Pointer,
    fence: Handle,
    queries: (Handle, u32),
    layout: Handle,
    base: Pieces,
    /// The same with naturals of 64 bits, where the card has them.
    large: Option<Pieces>,
    /// The same pieces for what comes after a kernel, with naturals of 32 bits, then of 64 bits.
    after: [&'static [u8]; 2],
    buffers: HashMap<u64, Buffer>,
    next_buffer: u64,
    pipelines: Vec<Option<Handle>>,
    /// What each launch reads first: where its tables are, and its sizes.
    given: Option<Buffer>,
    mistake: Option<Buffer>,
}

// The driver lets any thread use these, one at a time, and `&mut self` makes sure of it.
unsafe impl Send for Device {}

/// The cards of this machine, those that only imitate one aside.
fn cards(vk: &Functions, instance: Pointer) -> Vec<Pointer> {
    let mut count = 0;
    unsafe { (vk.enumerate_devices)(instance, &mut count, null_mut()) };
    let mut cards = vec![null_mut(); count as usize];
    unsafe { (vk.enumerate_devices)(instance, &mut count, cards.as_mut_ptr()) };
    cards.truncate(count as usize);
    cards.retain(|&card| properties(vk, card, null_mut()).kind() != vk::PROCESSOR);
    cards
}

fn properties(vk: &Functions, card: Pointer, next: *mut c_void) -> vk::DeviceProperties {
    let mut all = vk::MoreDeviceProperties { sType: vk::MORE_DEVICE_PROPERTIES, pNext: next, properties: vk::DeviceProperties([0; 824]) };
    unsafe { (vk.more_device_properties)(card, &mut all) };
    all.properties
}

impl Device {
    /// The graphics card with this number, from 0.
    pub fn open(number: usize) -> Result<Device> {
        let vk = vk::functions().ok_or(Failure::NoDevice)?;
        let mut application = vk::ApplicationInfo::new();
        application.apiVersion = vk::API_1_3;
        let mut info = vk::InstanceCreateInfo::new();
        info.application = &application;
        let mut instance = null_mut();
        unsafe {
            if (vk.create_instance)(&info, null(), &mut instance) != vk::SUCCESS {
                return Err(Failure::NoDevice);
            }
            let card = cards(vk, instance).get(number).copied().ok_or(Failure::NoDevice);
            let opened = card.and_then(|card| Device::open_card(vk, instance, card));
            if opened.is_err() {
                (vk.destroy_instance)(instance, null());
            }
            opened
        }
    }

    unsafe fn open_card(vk: &'static Functions, instance: Pointer, card: Pointer) -> Result<Device> {
        let mut teams = vk::SubgroupProperties::new();
        let mut floats = vk::FloatControls::new();
        let (mut memories, mut buffers) = (vk::MostMemory::new(), vk::MostBuffer::new());
        memories.pNext = &mut buffers as *mut _ as *const c_void;
        let mut sizes = vk::SubgroupSizes::new();
        buffers.pNext = &mut sizes as *mut _ as *const c_void;
        floats.pNext = &mut memories as *mut _ as *const c_void;
        teams.pNext = &mut floats as *mut _ as *const c_void;
        let about = properties(vk, card, &mut teams as *mut _ as *mut c_void);
        let mut memory: vk::MemoryProperties = unsafe { std::mem::zeroed() };
        let mut families = [vk::QueueFamilyProperties { flags: 0, count: 0, timestampBits: 0, granularity: [0; 3] }; 16];
        let mut count = families.len() as u32;
        let mut addresses = vk::AddressFeatures::new();
        let mut storage = vk::HalfStorageFeatures::new();
        let mut control = vk::SubgroupSizeFeatures::new();
        addresses.pNext = &mut control as *mut _ as *const c_void;
        storage.pNext = &mut addresses as *mut _ as *const c_void;
        let mut can = vk::MoreDeviceFeatures { sType: vk::MORE_DEVICE_FEATURES, pNext: &mut storage as *mut _ as *mut c_void, features: [0; 55] };
        unsafe {
            (vk.memory_properties)(card, &mut memory);
            (vk.queue_families)(card, &mut count, families.as_mut_ptr());
            (vk.more_device_features)(card, &mut can);
        }
        for (has, what) in [
            (can.features[vk::FLOAT_64], "numbers of 64 bits"),
            (storage.buffer, "numbers of 16 bits in memory"),
            (addresses.address, "tables reached by their address"),
            // Of 16, 32 and 64 bits, in this order.
            (floats.preserves[1].min(floats.preserves[2]), "infinity, NaN and the sign of 0 as in IEEE 754"),
        ] {
            if has == 0 {
                return Err(Failure::Lacks(what));
            }
        }
        let facts = {
            let natural = |all: &[u32]| all.iter().flat_map(|x| x.to_ne_bytes()).collect::<Vec<u8>>();
            let text = |x: &[c_char]| String::from_utf8_lossy(&x.iter().take_while(|x| **x != 0).map(|x| *x as u8).collect::<Vec<u8>>()).into_owned();
            let mut driver = vk::DriverProperties::new();
            let (mut amd, mut nvidia) = (vk::UnitsOfAmd::new(), vk::UnitsOfNvidia::new());
            // Only what the card knows can be asked for.
            if has_extension(vk, card, c"VK_AMD_shader_core_properties2") {
                amd.pNext = std::mem::replace(&mut driver.pNext, &mut amd as *mut _ as *const c_void);
            }
            if has_extension(vk, card, c"VK_NV_shader_sm_builtins") {
                nvidia.pNext = std::mem::replace(&mut driver.pNext, &mut nvidia as *mut _ as *const c_void);
            }
            properties(vk, card, &mut driver as *mut _ as *mut c_void);
            let memory_of_the_card: u64 = memory.heaps[..memory.heapCount as usize].iter().filter(|x| x.flags & vk::DEVICE_LOCAL != 0).map(|x| x.size).sum();
            let mut names: Vec<String> = extensions(vk, card).iter().map(|x| format!("{} {}", text(&x.name), x.version)).collect();
            names.sort();
            let heaps: Vec<u8> = memory.heaps[..memory.heapCount as usize].iter().flat_map(|x| [x.size.to_ne_bytes().to_vec(), natural(&[x.flags])].concat()).collect();
            let kinds: Vec<u32> = memory.types[..memory.typeCount as usize].iter().flat_map(|x| [x.flags, x.heap]).collect();
            let queues: Vec<u32> = families[..count as usize].iter().flat_map(|x| [&[x.flags, x.count, x.timestampBits][..], &x.granularity].concat()).collect();
            let floats = [&[floats.denormBehavior, floats.roundingBehavior][..], &floats.preserves, &floats.keepsSmall, &floats.dropsSmall, &floats.roundsToEven, &floats.roundsToZero].concat();
            let others = [teams.size, teams.stages, teams.operations, teams.quad, storage.buffer, storage.uniform, storage.push, storage.io, addresses.address, addresses.replay, addresses.devices];
            let most = [memories.bytes, buffers.bytes].map(u64::to_ne_bytes).concat();
            // The limits, and what the driver says of itself, are in the properties.
            let abilities = fingerprint([&about.0[..], &natural(&can.features), &natural(&others), &natural(&floats), &most, &heaps, &natural(&kinds), &natural(&queues), names.join(" ").as_bytes()]);
            let [maker, model] = about.numbers();
            let [version, compiler] = about.driver().map(|x| x.iter().map(|x| format!("{x:02x}")).collect::<String>());
            vec![
                ("gpu.interface", "vulkan".into()),
                ("gpu.model", about.name()),
                ("gpu.number", format!("{maker:04x}:{model:04x}")),
                ("gpu.units", amd.units.max(nvidia.units).to_string()),
                ("gpu.memory", format!("{memory_of_the_card} bytes")),
                ("gpu.driver", format!("{} {} {version} {compiler}", text(&driver.name), text(&driver.about))),
                ("gpu.abilities", abilities),
            ]
        };
        let longest = {
            let mut place = vk::PlaceOnBus::new();
            if has_extension(vk, card, c"VK_EXT_pci_bus_info") {
                properties(vk, card, &mut place as *mut _ as *mut c_void);
            }
            longest(&format!("{:04x}:{:02x}:{:02x}.{:x}", place.domain, place.bus, place.device, place.function), None)
        };
        // A queue without graphics does not wait for what draws the screen.
        let usable = |i: &usize| families[*i].flags & vk::QUEUE_COMPUTE != 0 && families[*i].timestampBits != 0;
        let family = (0..count as usize).filter(usable).min_by_key(|i| families[*i].flags & vk::QUEUE_GRAPHICS);
        let family = family.ok_or(Failure::Lacks("a queue that calculates and gives times"))? as u32;

        // Only what serves is asked for.
        let can_ask = control.control != 0 && control.full != 0 && sizes.stages & vk::COMPUTE_STAGE != 0;
        let mut control = vk::SubgroupSizeFeatures::new();
        (control.control, control.full) = (can_ask as u32, can_ask as u32);
        let mut addresses = vk::AddressFeatures::new();
        addresses.address = 1;
        addresses.pNext = &control as *const _ as *const c_void;
        let mut storage = vk::HalfStorageFeatures::new();
        storage.buffer = 1;
        storage.pNext = &addresses as *const _ as *const c_void;
        let mut reset = vk::HostQueryResetFeatures::new();
        reset.reset = 1;
        reset.pNext = &storage as *const _ as *const c_void;
        let mut maintenance = vk::MaintenanceFeatures::new();
        maintenance.maintenance4 = 1;
        maintenance.pNext = &reset as *const _ as *const c_void;
        let mut features = [0; 55];
        features[vk::FLOAT_64] = 1;
        // Only a run with a very large table needs it.
        features[vk::NATURAL_64] = can.features[vk::NATURAL_64];
        let wanted = vk::MoreDeviceFeatures { sType: vk::MORE_DEVICE_FEATURES, pNext: &maintenance as *const _ as *mut c_void, features };
        let budget = c"VK_EXT_memory_budget";
        let can_say_budget = has_extension(vk, card, budget);
        let priority = 1.0;
        let mut queue_info = vk::DeviceQueueCreateInfo::new();
        (queue_info.family, queue_info.count, queue_info.priorities) = (family, 1, &priority);
        let mut info = vk::DeviceCreateInfo::new();
        info.pNext = &wanted as *const _ as *const c_void;
        (info.queueCount, info.queues) = (1, &queue_info);
        let extensions = [budget.as_ptr()];
        (info.extensionCount, info.extensions) = (can_say_budget as u32, extensions.as_ptr());
        let mut device = null_mut();
        check(unsafe { (vk.create_device)(card, &info, null(), &mut device) })?;

        let [base, large, after @ ..]: [&[u8]; 4] = if floats.keepsSmall[1] != 0 {
            [
                include_bytes!(concat!(env!("OUT_DIR"), "/vulkan/base.spv")),
                include_bytes!(concat!(env!("OUT_DIR"), "/vulkan/large.spv")),
                include_bytes!(concat!(env!("OUT_DIR"), "/vulkan/base_joined.spv")),
                include_bytes!(concat!(env!("OUT_DIR"), "/vulkan/large_joined.spv")),
            ]
        } else {
            [
                include_bytes!(concat!(env!("OUT_DIR"), "/vulkan/base_drops.spv")),
                include_bytes!(concat!(env!("OUT_DIR"), "/vulkan/large_drops.spv")),
                include_bytes!(concat!(env!("OUT_DIR"), "/vulkan/base_drops_joined.spv")),
                include_bytes!(concat!(env!("OUT_DIR"), "/vulkan/large_drops_joined.spv")),
            ]
        };
        // From here on, dropping `opened` gives back what was taken, the instance included.
        let mut opened = Device {
            vk,
            instance,
            card,
            device,
            queue: null_mut(),
            clock_step: about.clock_step() as f64,
            team: teams.size,
            teams: can_ask.then_some((sizes.smallest, sizes.largest)),
            most: about.most_for_kernels(),
            most_groups: about.most_groups(),
            memory,
            can_say_budget,
            largest_memory: memories.bytes.min(buffers.bytes),
            longest,
            facts,
            command_pool: 0,
            commands: null_mut(),
            fence: 0,
            queries: (0, 0),
            layout: 0,
            base: Pieces::new(base),
            after,
            large: (can.features[vk::NATURAL_64] != 0).then(|| Pieces::new(large)),
            buffers: HashMap::new(),
            next_buffer: 0,
            pipelines: vec![],
            given: None,
            mistake: None,
        };
        let made = unsafe { opened.start(family) };
        if let Err(failure) = made {
            // The one who asked frees the instance.
            opened.instance = null_mut();
            return Err(failure);
        }
        Ok(opened)
    }

    unsafe fn start(&mut self, family: u32) -> Result<()> {
        let (vk, device) = (self.vk, self.device);
        let mut pool = vk::CommandPoolCreateInfo::new();
        pool.family = family;
        let range = vk::PushConstantRange { stages: vk::COMPUTE_STAGE, offset: 0, bytes: self.most[0] };
        let mut layout = vk::PipelineLayoutCreateInfo::new();
        (layout.rangeCount, layout.ranges) = (1, &range);
        unsafe {
            (vk.get_queue)(device, family, 0, &mut self.queue);
            check((vk.create_command_pool)(device, &pool, null(), &mut self.command_pool))?;
            check((vk.create_fence)(device, &vk::FenceCreateInfo::new(), null(), &mut self.fence))?;
            check((vk.create_layout)(device, &layout, null(), &mut self.layout))?;
            let mut commands = vk::CommandBufferAllocateInfo::new();
            (commands.pool, commands.count) = (self.command_pool, 1);
            check((vk.allocate_commands)(device, &commands, &mut self.commands))?;
        }
        self.mistake = Some(self.new_buffer(size_of::<Mistake>() as u64, true)?);
        Ok(())
    }

    /// The kind of memory with all these qualities, on the largest heap.
    fn kind_of_memory(&self, allowed: u32, qualities: u32) -> Option<u32> {
        let all = &self.memory;
        (0..all.typeCount)
            .filter(|&i| allowed >> i & 1 == 1 && all.types[i as usize].flags & qualities == qualities)
            .max_by_key(|&i| (all.heaps[all.types[i as usize].heap as usize].size, u32::MAX - i))
    }

    fn largest_heap(&self) -> usize {
        let is_near = |i: &usize| self.memory.types[..self.memory.typeCount as usize].iter().any(|t| t.heap as usize == *i && t.flags & vk::DEVICE_LOCAL != 0);
        (0..self.memory.heapCount as usize).filter(is_near).max_by_key(|&i| self.memory.heaps[i].size).unwrap_or(0)
    }

    fn new_buffer(&self, bytes: u64, is_shared: bool) -> Result<Buffer> {
        let (vk, device) = (self.vk, self.device);
        let mut info = vk::BufferCreateInfo::new();
        // Small numbers are read by words of 32 bits, so the last word has to be whole.
        info.size = bytes.max(1).next_multiple_of(8);
        info.usage = vk::STORAGE_BUFFER_USAGE | vk::ADDRESS_USAGE | vk::COPY_USAGE;
        let mut buffer = Buffer { handle: 0, memory: 0, address: 0, start: null_mut(), bytes: info.size };
        let made = unsafe {
            check((vk.create_buffer)(device, &info, null(), &mut buffer.handle)).and_then(|()| {
                let mut needs: vk::MemoryRequirements = std::mem::zeroed();
                (vk.buffer_requirements)(device, buffer.handle, &mut needs);
                let shared = vk::HOST_VISIBLE | vk::HOST_COHERENT;
                let near = self.kind_of_memory(needs.kinds, vk::DEVICE_LOCAL);
                let both = self.kind_of_memory(needs.kinds, vk::DEVICE_LOCAL | shared);
                // Memory that both sides reach is the best, when it is not only a small window on the card.
                let is_whole = |i: &u32| self.memory.types[*i as usize].heap as usize == self.largest_heap();
                let kind = if is_shared { both.or_else(|| self.kind_of_memory(needs.kinds, shared)) } else { both.filter(is_whole).or(near) };
                let kind = kind.ok_or(Failure::NoRoom)?;
                let mut flags = vk::MemoryAllocateFlagsInfo::new();
                flags.flags = vk::ALLOCATE_ADDRESS;
                let mut allocate = vk::MemoryAllocateInfo::new();
                allocate.pNext = &flags as *const _ as *const c_void;
                (allocate.size, allocate.kind) = (needs.size, kind);
                check((vk.allocate_memory)(device, &allocate, null(), &mut buffer.memory))?;
                check((vk.bind_buffer)(device, buffer.handle, buffer.memory, 0))?;
                if self.memory.types[kind as usize].flags & shared == shared {
                    let mut start = null_mut();
                    check((vk.map_memory)(device, buffer.memory, 0, vk::WHOLE_SIZE, 0, &mut start))?;
                    buffer.start = start.cast();
                }
                let mut address = vk::BufferAddressInfo::new();
                address.buffer = buffer.handle;
                buffer.address = (vk.buffer_address)(device, &address);
                Ok(())
            })
        };
        match made {
            Ok(()) => Ok(buffer),
            Err(failure) => {
                self.free_buffer(buffer);
                Err(failure)
            }
        }
    }

    fn free_buffer(&self, buffer: Buffer) {
        unsafe {
            (self.vk.destroy_buffer)(self.device, buffer.handle, null());
            (self.vk.free_memory)(self.device, buffer.memory, null());
        }
    }

    /// Writes commands, sends them, and waits until they are done.
    fn send(&mut self, write: impl FnOnce(&Functions, Pointer)) -> Result<()> {
        let (vk, device) = (self.vk, self.device);
        let mut submit = vk::SubmitInfo::new();
        (submit.commandCount, submit.commands) = (1, &self.commands);
        unsafe {
            check((vk.reset_commands)(device, self.command_pool, 0))?;
            check((vk.begin)(self.commands, &vk::CommandBufferBeginInfo::new()))?;
            // What was sent before is seen here, and the processor sees what is written here.
            barrier(vk, self.commands, [vk::PIPELINE_STAGE_ALL, vk::PIPELINE_STAGE_ALL], [vk::ANY_WRITE, vk::ANY_READ | vk::ANY_WRITE]);
            write(vk, self.commands);
            barrier(vk, self.commands, [vk::PIPELINE_STAGE_ALL, vk::PIPELINE_STAGE_HOST], [vk::ANY_WRITE, vk::HOST_READ]);
            check((vk.end)(self.commands))?;
            check((vk.reset_fences)(device, 1, &self.fence))?;
            check((vk.submit)(self.queue, 1, &submit, self.fence))?;
            // Without a limit, because the card would go on writing after it. When a calculation never ends, the
            // driver stops it and the device is lost.
            check((vk.wait_fences)(device, 1, &self.fence, 1, u64::MAX))
        }
    }

    fn copy(&mut self, from: Handle, start: u64, to: Handle, place: u64, bytes: u64) -> Result<()> {
        let region = vk::BufferCopy { from: start, to: place, bytes };
        self.send(|vk, commands| unsafe { (vk.copy_buffer)(commands, from, to, 1, &region) })
    }

    /// Makes sure that the tables and the sizes of `bytes` bytes can be written.
    /// Gives a compiled code to the driver.
    fn pipeline(&mut self, words: &[u32], stage: vk::PipelineShaderStageCreateInfo, settings: &vk::Specialization, flags: u32) -> Result<Prepared> {
        let mut info = vk::ShaderModuleCreateInfo::new();
        (info.bytes, info.code) = (size_of_val(words), words.as_ptr());
        let mut pipeline = vk::ComputePipelineCreateInfo::new();
        (pipeline.stage, pipeline.flags) = (stage, flags);
        (pipeline.stage.stage, pipeline.stage.name) = (vk::COMPUTE_STAGE, c"main".as_ptr());
        pipeline.stage.specialization = settings as *const _ as *const c_void;
        pipeline.layout = self.layout;
        let mut made = 0;
        unsafe {
            check((self.vk.create_module)(self.device, &info, null(), &mut pipeline.stage.module)).map_err(|_| Failure::Refused)?;
            let code = (self.vk.create_pipelines)(self.device, 0, 1, &pipeline, null(), &mut made);
            (self.vk.destroy_module)(self.device, pipeline.stage.module, null());
            check(code).map_err(|_| Failure::Refused)?;
        }
        self.pipelines.push(Some(made));
        Ok(Prepared(self.pipelines.len() - 1))
    }
    fn room_for_given(&mut self, bytes: u64) -> Result<()> {
        if self.given.as_ref().is_none_or(|x| x.bytes < bytes) {
            if let Some(old) = self.given.take() {
                self.free_buffer(old);
            }
            self.given = Some(self.new_buffer(bytes.next_power_of_two(), true)?);
        }
        Ok(())
    }

    fn room_for_times(&mut self, count: u32) -> Result<()> {
        if self.queries.1 < count {
            unsafe { (self.vk.destroy_query_pool)(self.device, self.queries.0, null()) };
            self.queries = (0, 0);
            let mut info = vk::QueryPoolCreateInfo::new();
            (info.kind, info.count) = (vk::QUERY_TIMESTAMP, count.next_power_of_two());
            check(unsafe { (self.vk.create_query_pool)(self.device, &info, null(), &mut self.queries.0) })?;
            self.queries.1 = info.count;
        }
        Ok(())
    }
}

/// What comes after waits for what comes before, and sees what it wrote.
unsafe fn barrier(vk: &Functions, commands: Pointer, stages: [u32; 2], accesses: [u32; 2]) {
    let mut barrier = vk::MemoryBarrier::new();
    [barrier.before, barrier.after] = accesses;
    unsafe { (vk.barrier)(commands, stages[0], stages[1], 0, 1, &barrier, 0, null(), 0, null()) };
}

fn has_extension(vk: &Functions, card: Pointer, name: &CStr) -> bool {
    extensions(vk, card).iter().any(|x| unsafe { CStr::from_ptr(x.name.as_ptr()) } == name)
}
fn extensions(vk: &Functions, card: Pointer) -> Vec<vk::ExtensionProperties> {
    let mut count = 0;
    let empty = vk::ExtensionProperties { name: [0; 256], version: 0 };
    let mut all = vec![];
    unsafe {
        (vk.extensions)(card, null(), &mut count, null_mut());
        all.resize(count as usize, empty);
        (vk.extensions)(card, null(), &mut count, all.as_mut_ptr());
    }
    all.truncate(count as usize);
    all
}

/// Where the tables of a launch are, where its sizes are, and where a mistake is said, as `base.glsl` reads them.
const RECORD: usize = 3;

impl Backend for Device {
    fn longest(&self) -> Duration {
        self.longest
    }
    fn facts(&self) -> Vec<(&'static str, String)> {
        self.facts.clone()
    }

    fn free_bytes(&self) -> u64 {
        let heap = self.largest_heap();
        if !self.can_say_budget {
            return self.memory.heaps[heap].size;
        }
        let mut budget = vk::MemoryBudget::new();
        let mut all = vk::MoreMemoryProperties { sType: vk::MORE_MEMORY_PROPERTIES, pNext: &mut budget as *mut _ as *mut c_void, properties: self.memory };
        unsafe { (self.vk.more_memory_properties)(self.card, &mut all) };
        budget.budget[heap].saturating_sub(budget.usage[heap])
    }

    fn largest_memory(&self) -> u64 {
        self.largest_memory
    }
    fn new_memory(&mut self, bytes: u64) -> Result<Memory> {
        let buffer = self.new_buffer(bytes, false)?;
        self.next_buffer += 1;
        self.buffers.insert(self.next_buffer, buffer);
        Ok(Memory(self.next_buffer))
    }

    fn free_memory(&mut self, memory: Memory) {
        if let Some(buffer) = self.buffers.remove(&memory.0) {
            self.free_buffer(buffer);
        }
    }

    fn write(&mut self, to: Memory, start: u64, bytes: &[u8]) -> Result<()> {
        let buffer = &self.buffers[&to.0];
        assert!(start + bytes.len() as u64 <= buffer.bytes, "the memory is too small");
        if !buffer.start.is_null() {
            unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer.start.add(start as usize), bytes.len()) };
            return Ok(());
        }
        let (handle, middle) = (buffer.handle, self.new_buffer(bytes.len() as u64, true)?);
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), middle.start, bytes.len()) };
        let done = self.copy(middle.handle, 0, handle, start, bytes.len() as u64);
        self.free_buffer(middle);
        done
    }

    fn read(&mut self, from: Memory, start: u64, bytes: &mut [u8]) -> Result<()> {
        let buffer = &self.buffers[&from.0];
        assert!(start + bytes.len() as u64 <= buffer.bytes, "the memory is too small");
        if !buffer.start.is_null() {
            unsafe { std::ptr::copy_nonoverlapping(buffer.start.add(start as usize), bytes.as_mut_ptr(), bytes.len()) };
            return Ok(());
        }
        let (handle, middle) = (buffer.handle, self.new_buffer(bytes.len() as u64, true)?);
        let done = self.copy(handle, start, middle.handle, 0, bytes.len() as u64);
        if done.is_ok() {
            unsafe { std::ptr::copy_nonoverlapping(middle.start, bytes.as_mut_ptr(), bytes.len()) };
        }
        self.free_buffer(middle);
        done
    }

    fn prepare(&mut self, code: &Code) -> Result<Prepared> {
        let pieces = if code.is_large { self.large.as_ref().ok_or(Failure::Lacks("whole numbers of 64 bits"))? } else { &self.base };
        let words = pieces.join(code);
        let place = vk::SpecializationEntry { name: 0, offset: 0, bytes: 4 };
        let team = vk::Specialization { count: 1, places: &place, bytes: 4, numbers: &self.team as *const u32 as *const c_void };
        self.pipeline(&words, vk::PipelineShaderStageCreateInfo::new(), &team, 0)
    }
    fn prepare_kernel(&mut self, kernel: &Kernel) -> Result<Prepared> {
        let group = groups::group(kernel.needs, kernel.settings).ok_or(Failure::Refused)?;
        let bytes = kernel.tables as u64 * 8 + kernel.sizes as u64 * 4;
        for (needed, most, what) in [
            (bytes, self.most[0], "enough room for what this kernel receives"),
            (group.shared_bytes, self.most[1], "enough memory shared by a group"),
            (group.threads as u64, self.most[2], "groups of this many threads"),
        ] {
            if needed > most as u64 {
                return Err(Failure::Lacks(what));
            }
        }
        let mut size = vk::SubgroupSize::new();
        let mut stage = vk::PipelineShaderStageCreateInfo::new();
        if let Some(together) = group.as_one {
            if !self.teams.is_some_and(|(least, most)| together.is_power_of_two() && (least..=most).contains(&together)) {
                return Err(Failure::Lacks("teams of this many threads"));
            }
            size.size = together;
            (stage.pNext, stage.flags) = (&size as *const _ as *const c_void, vk::FULL_SUBGROUPS);
        }
        // SPIR-V is made of words of 32 bits.
        let words: Vec<u32> = match kernel.next {
            None => kernel.code.chunks_exact(4).map(|x| u32::from_le_bytes(x.try_into().expect("four bytes"))).collect(),
            Some(next) if next.is_large && self.large.is_none() => return Err(Failure::Lacks("whole numbers of 64 bits")),
            Some(next) => Pieces::after(self.after[next.is_large as usize], kernel.code)?.join(next),
        };
        let numbers: Vec<u32> = kernel.settings.values().map(|x| *x as u32).collect();
        let places: Vec<_> = (0..numbers.len()).map(|k| vk::SpecializationEntry { name: k as u32, offset: k as u32 * 4, bytes: 4 }).collect();
        let settings = vk::Specialization { count: places.len() as u32, places: places.as_ptr(), bytes: size_of_val(&numbers[..]), numbers: numbers.as_ptr().cast() };
        self.pipeline(&words, stage, &settings, vk::DISPATCH_FROM)
    }
    fn pieces(&self, of: &KernelWork) -> Option<u64> {
        groups::count(of)
    }
    fn at_once(&self, of: &KernelWork, first: u64, most: u64) -> u64 {
        groups::at_once(of, first, most, self.most_groups)
    }
    fn free_prepared(&mut self, code: Prepared) {
        if let Some(pipeline) = self.pipelines[code.0].take() {
            unsafe { (self.vk.destroy_pipeline)(self.device, pipeline, null()) };
        }
    }

    fn run(&mut self, stages: &[Vec<Launch>]) -> Result<Done> {
        // The tables and the sizes that the pieces of the base look for: those of what comes after a kernel, when there is one.
        let numbers = |launch: &Launch| {
            let (tables, sizes) = launch.next.as_ref().map_or((&launch.tables, &launch.sizes), |x| (&x.tables, &x.sizes));
            (tables.iter().map(|(memory, before)| self.buffers[&memory.0].address + before).collect::<Vec<u64>>(), sizes.clone())
        };
        let all: Vec<_> = stages.iter().flatten().map(numbers).collect();
        self.room_for_given(all.iter().map(|x| (x.0.len() + x.1.len() + RECORD) as u64 * 8).sum::<u64>().max(1))?;
        self.room_for_times(stages.len() as u32 + 1)?;
        let (given, mistake) = (self.given.as_ref().expect("made above"), self.mistake.as_ref().expect("made when opened"));
        unsafe { mistake.start.cast::<Mistake>().write(Mistake::default()) };
        // Where the tables are, the sizes, then what says where both are, one launch after the other.
        let mut at = 0;
        let mut pushed = vec![];
        for (launch, (tables, sizes)) in stages.iter().flatten().zip(&all) {
            let start = given.address + at as u64 * 8;
            let record = [start, start + tables.len() as u64 * 8, mistake.address];
            let numbers = [&tables[..], &sizes[..], &record[..]].concat();
            unsafe { std::ptr::copy_nonoverlapping(numbers.as_ptr(), given.start.cast::<u64>().add(at), numbers.len()) };
            let record_at = start + (numbers.len() - RECORD) as u64 * 8;
            pushed.push(match &launch.threads {
                Threads::Each { first, end } => record.iter().chain([first, end]).flat_map(|x| x.to_ne_bytes()).collect::<Vec<u8>>(),
                Threads::Kernel { .. } => {
                    let mut tables: Vec<u64> = launch.tables.iter().map(|(memory, before)| self.buffers[&memory.0].address + before).collect();
                    if let Some(next) = &launch.next {
                        tables.insert(next.place, record_at);
                    }
                    let sizes = launch.sizes.iter().flat_map(|x| u32::try_from(*x).expect("a kernel takes sizes of 32 bits").to_ne_bytes());
                    tables.iter().flat_map(|x| x.to_ne_bytes()).chain(sizes).collect()
                }
            });
            at += numbers.len();
        }
        let (layout, queries, team, most) = (self.layout, self.queries.0, self.team, self.most_groups);
        let pipelines: Vec<Handle> = stages.iter().flatten().map(|x| self.pipelines[x.code.0].expect("the code was freed")).collect();
        unsafe { (self.vk.reset_queries)(self.device, queries, 0, stages.len() as u32 + 1) };
        self.send(|vk, commands| unsafe {
            (vk.timestamp)(commands, vk::PIPELINE_STAGE_TOP, queries, 0);
            let mut each = pipelines.iter().zip(&pushed);
            for (k, launches) in stages.iter().enumerate() {
                for launch in launches {
                    let (&pipeline, pushed) = each.next().expect("one for each launch");
                    let (from, groups) = match &launch.threads {
                        Threads::Each { first, end } => {
                            let groups = u32::try_from(end - first).expect("a launch has fewer threads").div_ceil(team);
                            let across = groups.clamp(1, most[0]);
                            ([0; 3], [across, groups.div_ceil(across), 1])
                        }
                        Threads::Kernel { of, first, end } => groups::between(of, *first, *end, most),
                    };
                    if groups.contains(&0) {
                        continue;
                    }
                    (vk.bind_pipeline)(commands, 1, pipeline);
                    (vk.push)(commands, layout, vk::COMPUTE_STAGE, 0, pushed.len() as u32, pushed.as_ptr().cast());
                    let ([a, b, c], [x, y, z]) = (from, groups);
                    if from == [0; 3] { (vk.dispatch)(commands, x, y, z) } else { (vk.dispatch_from)(commands, a, b, c, x, y, z) }
                }
                // Everything waits, because some hardware takes the time before the end when only the next calculations wait.
                barrier(vk, commands, [vk::PIPELINE_STAGE_COMPUTE, vk::PIPELINE_STAGE_ALL], [vk::SHADER_WRITE, vk::ANY_READ | vk::ANY_WRITE]);
                (vk.timestamp)(commands, vk::PIPELINE_STAGE_ALL, queries, k as u32 + 1);
            }
        })?;
        let mut times = vec![0u64; stages.len() + 1];
        let count = times.len();
        // The work is done, so every time is there, unless the system stopped the work. Waiting for them would then never end.
        match unsafe { (self.vk.query_results)(self.device, queries, 0, count as u32, count * 8, times.as_mut_ptr().cast(), 8, vk::QUERY_64) } {
            vk::NOT_READY => return Err(Failure::Lost),
            code => check(code)?,
        }
        let mistake = unsafe { self.mistake.as_ref().expect("made when opened").start.cast::<Mistake>().read_volatile() };
        Ok(Done {
            times: times.windows(2).map(|x| Duration::from_nanos((x[1].saturating_sub(x[0]) as f64 * self.clock_step) as u64)).collect(),
            outside: (mistake.is_there != 0).then_some(Outside { step: mistake.step, place: mistake.place, size: mistake.size as u64 }),
            is_finished: mistake.unfinished == 0,
        })
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        let (vk, device) = (self.vk, self.device);
        unsafe { (vk.device_wait_idle)(device) };
        let buffers: Vec<Buffer> = self.buffers.drain().map(|x| x.1).chain(self.given.take()).chain(self.mistake.take()).collect();
        buffers.into_iter().for_each(|x| self.free_buffer(x));
        unsafe {
            for pipeline in self.pipelines.drain(..).flatten() {
                (vk.destroy_pipeline)(device, pipeline, null());
            }
            (vk.destroy_query_pool)(device, self.queries.0, null());
            (vk.destroy_layout)(device, self.layout, null());
            (vk.destroy_fence)(device, self.fence, null());
            (vk.destroy_command_pool)(device, self.command_pool, null());
            (vk.destroy_device)(device, null());
            if !self.instance.is_null() {
                (vk.destroy_instance)(self.instance, null());
            }
        }
    }
}
