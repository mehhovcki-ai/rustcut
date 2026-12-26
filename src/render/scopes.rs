//! Charts of the colours in a finished picture, made on the graphics card. Nothing is read back, the window shows the texture.
use super::*;
use eframe::wgpu;

/// in the order of scopes.wgsl
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    Waveform,
    Parade,
    Vector,
    Histogram,
}

impl Scope {
    pub const ALL: [(Scope, &'static str, &'static str); 4] = [
        (Scope::Waveform, "Waveform", "How bright the picture is, from left to right as in the picture. Black is at 0, white at 100"),
        (Scope::Parade, "Parade", "The same for red, green and blue. Something grey is equally high in all three"),
        (
            Scope::Vector,
            "Vectorscope",
            "Which colours there are: the direction is the colour, further out is stronger. Skin lies along the line",
        ),
        (Scope::Histogram, "Histogram", "How much of the picture has which tone, dark is left and bright is right"),
    ];
    pub fn size(self) -> (u32, u32) {
        (if self == Scope::Vector { 256 } else { 512 }, 256)
    }
}

pub struct Scopes {
    layout: wgpu::BindGroupLayout,
    count: wgpu::ComputePipeline,
    paint: wgpu::ComputePipeline,
    bins: wgpu::Buffer,
    how: wgpu::Buffer,
}

/// a count for each place of the largest chart, and one for each of its columns
const BINS: u64 = (512 * 256 + 512) * 4;

impl Scopes {
    pub fn new(gpu: &Gpu) -> Result<Scopes, String> {
        let (d, most) = (&gpu.device, gpu.device.limits());
        if most.max_storage_buffers_per_shader_stage < 1
            || most.max_storage_textures_per_shader_stage < 1
            || most.max_compute_invocations_per_workgroup < 64
        {
            return Err(t!("This graphics card can not count").into());
        }
        let scope = d.push_error_scope(wgpu::ErrorFilter::Validation);
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::COMPUTE, ty, count: None };
        let buffer = |ty| wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None };
        let picture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let chart = wgpu::BindingType::StorageTexture {
            access: wgpu::StorageTextureAccess::WriteOnly,
            format: wgpu::TextureFormat::Rgba8Unorm,
            view_dimension: wgpu::TextureViewDimension::D2,
        };
        let entries = [
            entry(0, picture),
            entry(1, buffer(wgpu::BufferBindingType::Storage { read_only: false })),
            entry(2, buffer(wgpu::BufferBindingType::Uniform)),
            entry(3, chart),
        ];
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("scopes"), entries: &entries });
        let groups = [Some(&layout)];
        let both = wgpu::PipelineLayoutDescriptor { label: Some("scopes"), bind_group_layouts: &groups, immediate_size: 0 };
        let (both, module) = (d.create_pipeline_layout(&both), d.create_shader_module(wgpu::include_wgsl!("scopes.wgsl")));
        let pipe = |name| {
            d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(name),
                layout: Some(&both),
                module: &module,
                entry_point: Some(name),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let buffer = |size, usage| {
            let usage = usage | wgpu::BufferUsages::COPY_DST;
            d.create_buffer(&wgpu::BufferDescriptor { label: Some("scopes"), size, usage, mapped_at_creation: false })
        };
        let (count, paint) = (pipe("count"), pipe("paint"));
        let (bins, how) = (buffer(BINS, wgpu::BufferUsages::STORAGE), buffer(16, wgpu::BufferUsages::UNIFORM));
        match pollster::block_on(scope.pop()) {
            Some(e) => Err(e.to_string()),
            None => Ok(Scopes { layout, count, paint, bins, how }),
        }
    }

    /// A texture for `draw`, as large as it is on screen but not larger than what is counted.
    pub fn chart(gpu: &Gpu, scope: Scope, (w, h): (u32, u32)) -> wgpu::Texture {
        let (width, height) = (w.clamp(64, scope.size().0), h.clamp(64, scope.size().1));
        gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scope"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    }

    pub fn draw(&self, gpu: &Gpu, picture: &wgpu::Texture, scope: Scope, chart: &wgpu::Texture) {
        // more would not be seen in a chart of this size, and an upright picture still needs something in every column
        let (w, h) = (picture.width().clamp(512, 1280), picture.height().min(1280));
        gpu.queue.write_buffer(&self.how, 0, bytemuck::bytes_of(&[scope as u32, w, h, scope.size().0]));
        let views = [picture, chart].map(|t| t.create_view(&Default::default()));
        let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        let entries = [
            entry(0, wgpu::BindingResource::TextureView(&views[0])),
            entry(1, self.bins.as_entire_binding()),
            entry(2, self.how.as_entire_binding()),
            entry(3, wgpu::BindingResource::TextureView(&views[1])),
        ];
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.layout, entries: &entries });
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        enc.clear_buffer(&self.bins, 0, None);
        for (pipe, w, h) in [(&self.count, w, h), (&self.paint, chart.width(), chart.height())] {
            let mut pass = enc.begin_compute_pass(&Default::default());
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        gpu.queue.submit([enc.finish()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a picture out of a formula, and its charts
    fn charts(gpu: &Gpu, (w, h): (u32, u32), at: impl Fn(u32, u32) -> [u8; 3]) -> impl Fn(Scope) -> Vec<[u8; 4]> {
        let picture = canvas(&gpu.device, w, h, wgpu::TextureFormat::Rgba8Unorm);
        let data: Vec<u8> = (0..w * h).flat_map(|i| at(i % w, i / w).into_iter().chain([255])).collect();
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: None };
        gpu.queue.write_texture(picture.as_image_copy(), &data, layout, picture.size());
        let (gpu, scopes) = (gpu.clone(), Scopes::new(gpu).unwrap());
        move |scope| {
            let mut r = Renderer::new(gpu.clone());
            r.target = Scopes::chart(&gpu, scope, scope.size());
            scopes.draw(&gpu, &picture, scope, &r.target);
            r.grab(false).read(&gpu).unwrap().chunks(4).map(|p| [p[0], p[1], p[2], p[3]]).collect()
        }
    }

    #[test]
    fn known_pictures_lie_where_they_belong() {
        let gpu = Gpu::headless().unwrap();
        // four stripes, and one white pixel in the black one
        let bars = [[0; 3], [255; 3], [255, 0, 0], [110; 3]];
        let chart = charts(&gpu, (1024, 512), |x, y| if (x, y) == (30, 300) { [255; 3] } else { bars[x as usize / 256] });
        let lit = |c: &[[u8; 4]], wide: usize, x: usize| (0..256).filter(|y| c[y * wide + x][3] > 0).collect::<Vec<_>>();

        // 0 is the lowest row and 255 the highest, red is as bright as 54
        let wave = chart(Scope::Waveform);
        for (x, row) in [(64, 255), (192, 0), (320, 201), (448, 145)] {
            assert_eq!(lit(&wave, 512, x), [row]);
            assert!(wave[row * 512 + x][1] > 200);
        }
        // the single pixel is there, but dim
        assert_eq!(lit(&wave, 512, 15), [0, 255]);
        assert!((50..120).contains(&wave[15][1]), "{:?}", wave[15]);

        let parade = chart(Scope::Parade);
        // the red stripe is high in the first part and low in the others
        for (part, row) in [(0, 0), (1, 255), (2, 255)] {
            assert_eq!(lit(&parade, 512, part * 171 + 106), [row]);
        }
        let ink = parade[106];
        assert!(ink[0] > 200 && ink[1] < 120, "{ink:?}");
        assert!([170, 341].iter().all(|x| lit(&parade, 512, *x).is_empty()), "a gap between the parts");

        // all greys are the middle, red is up and a little to the left
        let vector = chart(Scope::Vector);
        let at: Vec<_> = (0..65536).filter(|i| vector[*i][3] > 0).map(|i| (i % 256, i / 256)).collect();
        assert_eq!(at, [(101, 12), (128, 128)]);
        assert!(vector[12 * 256 + 101][0] > vector[12 * 256 + 101][2]);
    }

    #[test]
    fn the_histogram_counts() {
        let gpu = Gpu::headless().unwrap();
        // half burnt, the rest of red at 100, green a quarter as often at 150
        let chart = charts(&gpu, (640, 360), |x, y| if x < 320 { [255; 3] } else { [100, if y < 90 { 150 } else { 0 }, 200] });
        let h = chart(Scope::Histogram);
        let high = |tone: usize, i: usize| (0..256).filter(|y| h[y * 512 + tone * 2][i] > 100).count();
        assert_eq!((high(100, 0), high(150, 1), high(200, 2)), (256, 128, 256));
        assert_eq!((high(255, 0), high(99, 0), high(101, 2)), (256, 0, 0));
        // it starts anew each time
        assert!(h == chart(Scope::Histogram));
        // nothing but black does not divide by nothing
        let black = charts(&gpu, (64, 36), |_, _| [0; 3])(Scope::Histogram);
        assert!(black[0][3] > 0 && black[300][3] == 0);
    }

    #[test]
    fn a_ramp_is_a_line_in_the_waveform() {
        let gpu = Gpu::headless().unwrap();
        let wave = charts(&gpu, (1280, 720), |x, _| [(x / 5) as u8; 3])(Scope::Waveform);
        for x in 0..512 {
            let rows: Vec<usize> = (0..256).filter(|y| wave[y * 512 + x][3] > 0).collect();
            assert!(!rows.is_empty() && rows.len() <= 2);
            assert!(rows.iter().all(|y| (255 - y).abs_diff(x / 2) <= 1), "{x}: {rows:?}");
        }
    }

    /// a chart made small keeps every line
    #[test]
    fn small_charts_lose_nothing() {
        let gpu = Gpu::headless().unwrap();
        let scopes = Scopes::new(&gpu).unwrap();
        let mut r = Renderer::new(gpu.clone());
        let picture = canvas(&gpu.device, 64, 36, wgpu::TextureFormat::Rgba8Unorm);
        for v in 0..=255u8 {
            let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(64 * 4), rows_per_image: None };
            gpu.queue.write_texture(picture.as_image_copy(), &[v, v, v, 255].repeat(64 * 36), layout, picture.size());
            r.target = Scopes::chart(&gpu, Scope::Waveform, (300, 171));
            scopes.draw(&gpu, &picture, Scope::Waveform, &r.target);
            let c = r.grab(false).read(&gpu).unwrap();
            let rows: Vec<usize> = (0..171).filter(|y| c[(y * 300 + 2) * 4 + 3] > 200).collect();
            assert_eq!(rows.len(), 1, "{v}");
            assert!((rows[0] as f32 - (255.0 - v as f32) / 256.0 * 171.0).abs() <= 1.0, "{v}: {rows:?}");
        }
    }

    /// Between two parts of the parade a small chart has no bright line that is not in the picture.
    #[test]
    fn a_small_parade_is_even() {
        let gpu = Gpu::headless().unwrap();
        let scopes = Scopes::new(&gpu).unwrap();
        let mut r = Renderer::new(gpu.clone());
        // every column has all tones
        let picture = canvas(&gpu.device, 512, 256, wgpu::TextureFormat::Rgba8Unorm);
        let data: Vec<u8> = (0..256u32).flat_map(|y| [y as u8, y as u8, y as u8, 255].repeat(512)).collect();
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(512 * 4), rows_per_image: None };
        gpu.queue.write_texture(picture.as_image_copy(), &data, layout, picture.size());
        for wide in [213, 300, 333, 511] {
            r.target = Scopes::chart(&gpu, Scope::Parade, (wide, 100));
            scopes.draw(&gpu, &picture, Scope::Parade, &r.target);
            let c = r.grab(false).read(&gpu).unwrap();
            let row = &c[(50 * wide * 4) as usize..][..(wide * 4) as usize];
            let most = row.chunks(4).map(|p| p[3]).max().unwrap();
            let least = row.chunks(4).map(|p| p[3]).filter(|a| *a > 0).min().unwrap();
            assert!(most < 130 && most - least < 25, "{wide}: {least} to {most}");
        }
    }

    /// `cargo test how_long_scopes -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn how_long_scopes_take() {
        let gpu = Gpu::headless().unwrap();
        println!("{}, 1920 x 1080", gpu.name);
        let scopes = Scopes::new(&gpu).unwrap();
        let picture = canvas(&gpu.device, 1920, 1080, wgpu::TextureFormat::Rgba8Unorm);
        for (scope, name, _) in Scope::ALL {
            let chart = Scopes::chart(&gpu, scope, scope.size());
            let run = |n: u32| {
                let start = std::time::Instant::now();
                for _ in 0..n {
                    scopes.draw(&gpu, &picture, scope, &chart);
                    gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                }
                start.elapsed().as_secs_f64() * 1000.0 / n as f64
            };
            run(3);
            println!("{name:<20} {:.2} ms", run(30));
        }
    }
}
