use eframe::wgpu;

#[derive(Clone)]
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub name: String,
    pub backend: wgpu::Backend,
}

impl Gpu {
    /// for the command line and tests, the window brings its own
    pub fn headless() -> Result<Gpu, String> {
        #[cfg(test)]
        crate::crash::watch(None);
        // a driver can show up and still refuse, so try the next backend
        let mut why = String::new();
        for backends in Gpu::backends() {
            let mut desc = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
            desc.backends = backends;
            let instance = wgpu::Instance::new(desc);
            let options = wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() };
            let adapter = match pollster::block_on(instance.request_adapter(&options)) {
                Ok(a) => a,
                Err(e) => {
                    why += &format!("\n{backends:?}: {e}");
                    continue;
                }
            };
            match pollster::block_on(adapter.request_device(&Gpu::wants(&adapter))) {
                Ok((device, queue)) => {
                    let i = adapter.get_info();
                    return Ok(Gpu { device, queue, backend: i.backend, name: format!("{} ({:?})", i.name, i.backend) });
                }
                Err(e) => why += &format!("\n{backends:?}: {e}"),
            }
        }
        Err(tf!("no usable graphics driver{why}"))
    }

    /// best first, WGPU_BACKEND picks one by hand
    pub fn backends() -> Vec<wgpu::Backends> {
        match wgpu::Backends::from_env() {
            Some(b) => vec![b],
            None => vec![wgpu::Backends::DX12, wgpu::Backends::VULKAN, wgpu::Backends::METAL, wgpu::Backends::GL],
        }
    }

    pub fn wants(adapter: &wgpu::Adapter) -> wgpu::DeviceDescriptor<'static> {
        let max = adapter.limits().max_texture_dimension_2d;
        wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits {
                max_texture_dimension_2d: max,
                ..wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits())
            },
            ..Default::default()
        }
    }
}
