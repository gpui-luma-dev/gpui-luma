//! Isolated producer device and synchronous immutable DMA-BUF export.
//! Adapted from xgpui-ext-lab's Linux video fixture (see NOTICE).
use super::{HEIGHT, WIDTH, Unavailable, extent};
use anyhow::{Context as _, Result, ensure};
use ash::vk;
use gpui_wgpu::wgpu::{self, hal::api::Vulkan};
use std::{
    os::fd::{FromRawFd, OwnedFd},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use xgpui_media::{DmaBufFrame, DmaBufLayout};

// Opt-in native validation also counts errors from the raw producer device.
// Merely setting a layer without observing its callbacks would not make a
// passing pixel test evidence of correct Vulkan object and barrier usage.
struct Validation {
    _host: Arc<wgpu::Device>,
    api: ash::ext::debug_utils::Instance,
    messenger: vk::DebugUtilsMessengerEXT,
    errors: Box<AtomicUsize>,
}
unsafe extern "system" fn validation_message(
    severity: vk::DebugUtilsMessageSeverityFlagsEXT,
    _: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    user: *mut std::ffi::c_void,
) -> vk::Bool32 {
    if severity.contains(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR) {
        // SAFETY: the boxed counter outlives this messenger; Vulkan supplies data.
        unsafe {
            let errors = &*user.cast::<AtomicUsize>();
            errors.fetch_add(1, Ordering::SeqCst);
            if let Some(data) = data.as_ref()
                && !data.p_message.is_null()
            {
                use std::io::Write as _;
                let _ = writeln!(
                    std::io::stderr(),
                    "Linux video Vulkan validation: {}",
                    std::ffi::CStr::from_ptr(data.p_message).to_string_lossy()
                );
            }
        }
    }
    vk::FALSE
}
impl Validation {
    fn new(host: Arc<wgpu::Device>) -> Result<Option<Self>> {
        if !std::env::var("VK_INSTANCE_LAYERS")
            .unwrap_or_default()
            .split(':')
            .any(|layer| layer == "VK_LAYER_KHRONOS_validation")
        {
            return Ok(None);
        }
        // SAFETY: host retains the instance; only debug-utils entry points are read.
        let hal = unsafe { host.as_hal::<Vulkan>() }.context("Vulkan validation needs Vulkan")?;
        ensure!(
            hal.shared_instance().extensions().contains(&ash::ext::debug_utils::NAME),
            "enable WGPU_DEBUG=1 for video validation callbacks"
        );
        let api =
            ash::ext::debug_utils::Instance::new(hal.shared_instance().entry(), hal.shared_instance().raw_instance());
        let mut errors = Box::new(AtomicUsize::new(0));
        let info = vk::DebugUtilsMessengerCreateInfoEXT::default()
            .message_severity(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR)
            .message_type(
                vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
                    | vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
                    | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
            )
            .pfn_user_callback(Some(validation_message))
            .user_data((&mut *errors as *mut AtomicUsize).cast());
        let messenger = unsafe { api.create_debug_utils_messenger(&info, None) }?;
        drop(hal);
        Ok(Some(Self { _host: host, api, messenger, errors }))
    }
    fn check(&self) -> Result<()> {
        ensure!(
            self.errors.load(Ordering::SeqCst) == 0,
            "Linux video Vulkan validation reported errors; see terminal diagnostics"
        );
        Ok(())
    }
}
impl Drop for Validation {
    fn drop(&mut self) {
        unsafe { self.api.destroy_debug_utils_messenger(self.messenger, None) };
    }
}

pub(super) struct Producer {
    // Keeps the shared Vulkan instance alive. This is NOT the device we submit on.
    pub(super) host: Arc<wgpu::Device>,
    instance: ash::Instance,
    device: ash::Device,
    properties: vk::PhysicalDeviceMemoryProperties,
    family: u32,
    queue: vk::Queue,
    // Vulkan queues require external synchronization, including between windows.
    submit: Mutex<()>,
    validation: Option<Validation>,
}
impl Producer {
    /// Keep the debug messenger alive through device teardown.
    pub(super) fn finish(self: Arc<Self>) -> Result<()> {
        let mut producer =
            Arc::try_unwrap(self).map_err(|_| anyhow::anyhow!("video exporter still referenced after capture"))?;
        producer
            .host
            .poll(wgpu::PollType::Wait { submission_index: None, timeout: Some(Duration::from_secs(10)) })?;
        let validation = producer.validation.take();
        drop(producer);
        if let Some(validation) = validation {
            validation.check()?;
        }
        Ok(())
    }

    pub(super) fn new(host: Arc<wgpu::Device>) -> Result<Self> {
        let validation = Validation::new(host.clone())?;
        // SAFETY: wgpu owns the host; the guard lives through all raw handle reads.
        // All submissions below use a NEW logical device and its own queue.
        let hal = unsafe { host.as_hal::<Vulkan>() }.context("Vulkan renderer required")?;
        let instance = hal.shared_instance().raw_instance().clone();
        let physical = hal.raw_physical_device();
        let family = hal.queue_family_index();
        let extensions = [
            ash::khr::external_memory_fd::NAME,
            ash::ext::external_memory_dma_buf::NAME,
            ash::ext::image_drm_format_modifier::NAME,
        ];
        // SAFETY: physical belongs to the live host instance.
        let available = unsafe { instance.enumerate_device_extension_properties(physical) }?;
        for name in extensions {
            ensure!(
                available.iter().any(|e| e.extension_name_as_c_str().is_ok_and(|n| n == name)),
                Unavailable(format!("Video producer requires {}", name.to_string_lossy()))
            );
        }
        let info = unsafe { instance.get_physical_device_properties(physical) };
        ensure!(
            info.api_version >= vk::API_VERSION_1_2,
            Unavailable("video producer requires Vulkan 1.2 or newer".into())
        );
        let mut external_info = vk::PhysicalDeviceExternalImageFormatInfo::default()
            .handle_type(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
        let mut modifier_info = vk::PhysicalDeviceImageDrmFormatModifierInfoEXT::default()
            .drm_format_modifier(0)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let query = vk::PhysicalDeviceImageFormatInfo2::default()
            .format(vk::Format::B8G8R8A8_UNORM)
            .ty(vk::ImageType::TYPE_2D)
            .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
            .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST)
            .push_next(&mut external_info)
            .push_next(&mut modifier_info);
        let mut external_properties = vk::ExternalImageFormatProperties::default();
        let mut image_properties = vk::ImageFormatProperties2::default().push_next(&mut external_properties);
        unsafe { instance.get_physical_device_image_format_properties2(physical, &query, &mut image_properties) }
            .map_err(|error| match error {
                vk::Result::ERROR_FORMAT_NOT_SUPPORTED => {
                    anyhow::Error::new(Unavailable("GPU cannot export linear BGRA video DMA-BUFs".into()))
                }
                other => anyhow::Error::new(other).context("query linear BGRA video support"),
            })?;
        let max_extent = image_properties.image_format_properties.max_extent;
        ensure!(
            external_properties
                .external_memory_properties
                .external_memory_features
                .contains(vk::ExternalMemoryFeatureFlags::IMPORTABLE | vk::ExternalMemoryFeatureFlags::EXPORTABLE),
            Unavailable("linear BGRA video needs DMA-BUF export and import on the same GPU".into())
        );
        ensure!(
            max_extent.width >= WIDTH && max_extent.height >= HEIGHT,
            Unavailable("DMA-BUF extent cannot hold the synthetic source".into())
        );
        let priorities = [1.0];
        let queues = [vk::DeviceQueueCreateInfo::default().queue_family_index(family).queue_priorities(&priorities)];
        let names = extensions.map(|n| n.as_ptr());
        let create = vk::DeviceCreateInfo::default().queue_create_infos(&queues).enabled_extension_names(&names);
        let properties = unsafe { instance.get_physical_device_memory_properties(physical) };
        // SAFETY: extension availability, queue family and Vulkan core version were checked.
        let device = unsafe { instance.create_device(physical, &create, None) }
            .context("create isolated video producer device")?;
        let queue = unsafe { device.get_device_queue(family, 0) };
        drop(hal);
        Ok(Self { host, instance, device, properties, family, queue, submit: Mutex::new(()), validation })
    }
}
impl Drop for Producer {
    fn drop(&mut self) {
        // Each export owns this device through Arc and retires its fence before
        // releasing that reference. No queue operation can remain at this point.
        unsafe {
            self.device.destroy_device(None);
        }
    }
}

struct Exporter<'a> {
    producer: &'a Arc<Producer>,
    image: vk::Image,
    memory: vk::DeviceMemory,
    staging: vk::Buffer,
    staging_memory: vk::DeviceMemory,
    pool: vk::CommandPool,
    fence: vk::Fence,
    submitted: bool,
}
impl Drop for Exporter<'_> {
    fn drop(&mut self) {
        let device = &self.producer.device;
        // Failure/timeout must not free resources that the GPU still references.
        if self.submitted && unsafe { device.wait_for_fences(&[self.fence], true, 10_000_000_000) }.is_err() {
            eprintln!("DMA-BUF producer GPU did not retire; retaining native objects until process exit");
            // Leak a device reference too: freeing VkDevice would invalidate the
            // objects still in flight after a timeout or device error.
            std::mem::forget(Arc::clone(self.producer));
            return;
        }
        unsafe {
            device.destroy_image(self.image, None);
            device.free_memory(self.memory, None);
            device.destroy_buffer(self.staging, None);
            device.free_memory(self.staging_memory, None);
            device.destroy_command_pool(self.pool, None);
            device.destroy_fence(self.fence, None);
        }
    }
}
fn memory_type(
    properties: &vk::PhysicalDeviceMemoryProperties,
    bits: u32,
    flags: vk::MemoryPropertyFlags,
) -> Result<u32> {
    (0..properties.memory_type_count)
        .find(|index| {
            bits & (1 << index) != 0 && properties.memory_types[*index as usize].property_flags.contains(flags)
        })
        .context(Unavailable("DMA-BUF video source has no compatible memory type".into()))
}

pub(super) fn export_frame(producer: &Arc<Producer>, pixels: &[u8]) -> Result<DmaBufFrame> {
    ensure!(pixels.len() == (WIDTH * HEIGHT * 4) as usize, "invalid video frame byte count");
    let _submission = producer.submit.lock().map_err(|_| anyhow::anyhow!("video producer queue poisoned"))?;
    let device = &producer.device;
    let properties = &producer.properties;
    let family = producer.family;
    let queue = producer.queue;
    let mut export = Exporter {
        producer,
        image: vk::Image::null(),
        memory: vk::DeviceMemory::null(),
        staging: vk::Buffer::null(),
        staging_memory: vk::DeviceMemory::null(),
        pool: vk::CommandPool::null(),
        fence: vk::Fence::null(),
        submitted: false,
    };
    let dimensions = extent();
    let extent = vk::Extent3D { width: WIDTH, height: HEIGHT, depth: 1 };
    let modifiers = [0u64];
    let mut modifier = vk::ImageDrmFormatModifierListCreateInfoEXT::default().drm_format_modifiers(&modifiers);
    let mut external =
        vk::ExternalMemoryImageCreateInfo::default().handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
    let create = vk::ImageCreateInfo::default()
        .image_type(vk::ImageType::TYPE_2D)
        .format(vk::Format::B8G8R8A8_UNORM)
        .extent(extent)
        .mip_levels(1)
        .array_layers(1)
        .samples(vk::SampleCountFlags::TYPE_1)
        .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
        .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST)
        .sharing_mode(vk::SharingMode::EXCLUSIVE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .push_next(&mut external)
        .push_next(&mut modifier);
    // SAFETY: the producer owns this device and serializes every submission.
    // All handles below belong to that device. Exporter retires partially
    // initialized resources on error and waits for submitted work before freeing.
    export.image = unsafe { device.create_image(&create, None) }.context("create exportable linear BGRA image")?;
    let requirements = unsafe { device.get_image_memory_requirements(export.image) };
    let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(export.image);
    let mut fd_export =
        vk::ExportMemoryAllocateInfo::default().handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
    let allocate = vk::MemoryAllocateInfo::default()
        .allocation_size(requirements.size)
        .memory_type_index(memory_type(properties, requirements.memory_type_bits, vk::MemoryPropertyFlags::empty())?)
        .push_next(&mut dedicated)
        .push_next(&mut fd_export);
    export.memory = unsafe { device.allocate_memory(&allocate, None) }.context("allocate exportable DMA-BUF memory")?;
    unsafe { device.bind_image_memory(export.image, export.memory, 0) }?;
    let modifier_api = ash::ext::image_drm_format_modifier::Device::new(&producer.instance, device);
    let mut selected = vk::ImageDrmFormatModifierPropertiesEXT::default();
    unsafe { modifier_api.get_image_drm_format_modifier_properties(export.image, &mut selected) }?;
    ensure!(selected.drm_format_modifier == 0, "video source selected a non-linear modifier");
    let layout = unsafe {
        device.get_image_subresource_layout(
            export.image,
            vk::ImageSubresource {
                aspect_mask: vk::ImageAspectFlags::MEMORY_PLANE_0_EXT,
                mip_level: 0,
                array_layer: 0,
            },
        )
    };
    let layout = DmaBufLayout::linear_bgra(dimensions, layout.row_pitch, layout.offset, 0)?;

    export.staging = unsafe {
        device.create_buffer(
            &vk::BufferCreateInfo::default()
                .size(pixels.len() as u64)
                .usage(vk::BufferUsageFlags::TRANSFER_SRC)
                .sharing_mode(vk::SharingMode::EXCLUSIVE),
            None,
        )
    }?;
    let requirements = unsafe { device.get_buffer_memory_requirements(export.staging) };
    export.staging_memory = unsafe {
        device.allocate_memory(
            &vk::MemoryAllocateInfo::default().allocation_size(requirements.size).memory_type_index(memory_type(
                properties,
                requirements.memory_type_bits,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            )?),
            None,
        )
    }?;
    // SAFETY: the coherent staging allocation covers the validated pixel slice.
    // No GPU reads can occur until the copy has finished and memory is unmapped.
    unsafe {
        device.bind_buffer_memory(export.staging, export.staging_memory, 0)?;
        let mapped = device.map_memory(export.staging_memory, 0, pixels.len() as u64, vk::MemoryMapFlags::empty())?;
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), mapped.cast(), pixels.len());
        device.unmap_memory(export.staging_memory);
    }
    export.pool =
        unsafe { device.create_command_pool(&vk::CommandPoolCreateInfo::default().queue_family_index(family), None) }?;
    let command = unsafe {
        device.allocate_command_buffers(
            &vk::CommandBufferAllocateInfo::default()
                .command_pool(export.pool)
                .level(vk::CommandBufferLevel::PRIMARY)
                .command_buffer_count(1),
        )
    }?[0];
    let range = vk::ImageSubresourceRange {
        aspect_mask: vk::ImageAspectFlags::COLOR,
        base_mip_level: 0,
        level_count: 1,
        base_array_layer: 0,
        layer_count: 1,
    };
    // SAFETY: the fresh primary buffer uses the producer queue family. Both
    // allocations remain live and immutable until the fence retires below.
    unsafe {
        device.begin_command_buffer(
            command,
            &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
        )?;
        let initialize = vk::ImageMemoryBarrier::default()
            .image(export.image)
            .subresource_range(range)
            .old_layout(vk::ImageLayout::UNDEFINED)
            .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE);
        device.cmd_pipeline_barrier(
            command,
            vk::PipelineStageFlags::TOP_OF_PIPE,
            vk::PipelineStageFlags::TRANSFER,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &[initialize],
        );
        let copy = vk::BufferImageCopy::default()
            .image_subresource(vk::ImageSubresourceLayers {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                mip_level: 0,
                base_array_layer: 0,
                layer_count: 1,
            })
            .image_extent(extent);
        device.cmd_copy_buffer_to_image(
            command,
            export.staging,
            export.image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &[copy],
        );
        // Resolve the producer's layout first, then perform a matching
        // GENERAL -> GENERAL ownership release for the importer's acquire.
        let ready = vk::ImageMemoryBarrier::default()
            .image(export.image)
            .subresource_range(range)
            .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .new_layout(vk::ImageLayout::GENERAL)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .dst_access_mask(vk::AccessFlags::MEMORY_READ);
        device.cmd_pipeline_barrier(
            command,
            vk::PipelineStageFlags::TRANSFER,
            vk::PipelineStageFlags::ALL_COMMANDS,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &[ready],
        );
        let release = vk::ImageMemoryBarrier::default()
            .image(export.image)
            .subresource_range(range)
            .old_layout(vk::ImageLayout::GENERAL)
            .new_layout(vk::ImageLayout::GENERAL)
            .src_queue_family_index(family)
            .dst_queue_family_index(vk::QUEUE_FAMILY_EXTERNAL)
            .src_access_mask(vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE);
        device.cmd_pipeline_barrier(
            command,
            vk::PipelineStageFlags::ALL_COMMANDS,
            vk::PipelineStageFlags::BOTTOM_OF_PIPE,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &[release],
        );
        device.end_command_buffer(command)?;
        export.fence = device.create_fence(&Default::default(), None)?;
        let commands = [command];
        device.queue_submit(queue, &[vk::SubmitInfo::default().command_buffers(&commands)], export.fence)?;
        export.submitted = true;
        device
            .wait_for_fences(&[export.fence], true, 10_000_000_000)
            .context("DMA-BUF producer fence timeout/failure")?;
        export.submitted = false;
    }
    let fd_api = ash::khr::external_memory_fd::Device::new(&producer.instance, device);
    let raw_fd = unsafe {
        fd_api.get_memory_fd(
            &vk::MemoryGetFdInfoKHR::default()
                .memory(export.memory)
                .handle_type(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT),
        )
    }?;
    // SAFETY: Vulkan returned a new owned DMA-BUF FD. Layout is queried from its
    // initialized allocation; producer fence and matching release have completed.
    let frame = unsafe { DmaBufFrame::from_bgra(OwnedFd::from_raw_fd(raw_fd), layout) };
    // The owned FD retains the allocation; producer image/staging objects may
    // retire after the completed fence. Never write or recycle this allocation.
    drop(export);
    Ok(frame)
}
