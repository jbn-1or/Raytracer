use super::{post::Preview, renderer};
use crate::{config, tools::camera::Camera};
use image::Rgb32FImage;
use std::{path::Path, sync::mpsc};
use wgpu::BufferUsages as Usage;

pub(super) async fn render(cam: &Camera, path: &Path) -> Result<(), String> {
    let cfg = config::get();
    let (w, h) = (cam.image_width, cam.image_height());
    let size = u64::from(w) * u64::from(h) * 16;
    let instance = wgpu::Instance::default();
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        })
        .await
        .ok_or("No compute adapter; omit --gpu to use the CPU renderer")?;
    let info = adapter.get_info();
    eprintln!(
        "wgpu: {} ({:?}, {:?}), Cornell NEE",
        info.name, info.backend, info.device_type
    );
    let limits = adapter.limits();
    if size > u64::from(limits.max_storage_buffer_binding_size).min(limits.max_buffer_size) {
        return Err("Image exceeds adapter storage limits; lower --width".into());
    }
    let (device, queue) = adapter
        .request_device(
            &wgpu::DeviceDescriptor {
                required_limits: wgpu::Limits {
                    max_storage_buffer_binding_size: size as u32,
                    max_buffer_size: size.max(32),
                    ..Default::default()
                },
                ..Default::default()
            },
            None,
        )
        .await
        .map_err(|e| e.to_string())?;
    device.push_error_scope(wgpu::ErrorFilter::Validation);
    let module = device.create_shader_module(wgpu::include_wgsl!("cornell.wgsl"));
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("Cornell"),
        layout: None,
        module: &module,
        entry_point: "main",
        compilation_options: Default::default(),
    });
    if let Some(e) = device.pop_error_scope().await {
        return Err(e.to_string());
    }
    let buffer = |size, usage| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage,
            mapped_at_creation: false,
        })
    };
    let params = buffer(32, Usage::COPY_DST | Usage::UNIFORM);
    let sum = buffer(size, Usage::STORAGE | Usage::COPY_SRC);
    let staging = buffer(size, Usage::COPY_DST | Usage::MAP_READ);
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: params.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: sum.as_entire_binding(),
            },
        ],
    });
    let mut preview = cfg.preview.then(|| Preview::new(w, h)).transpose()?;
    let batch = if cfg.batch == 0 { 8 } else { cfg.batch.min(64) };
    let mut done = 0;
    while done < cam.samples_per_pixel {
        let samples = batch.min(cam.samples_per_pixel - done);
        let words = [
            w,
            h,
            done,
            samples,
            cam.max_depth,
            cfg.seed as u32,
            (cfg.seed >> 32) as u32,
            cfg.rr_depth,
        ];
        queue.write_buffer(&params, 0, bytemuck::cast_slice(&words));
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        done += samples;
        let last = done == cam.samples_per_pixel;
        let readback = last || preview.is_some();
        if readback {
            encoder.copy_buffer_to_buffer(&sum, 0, &staging, 0, size);
        }
        queue.submit([encoder.finish()]);
        if !readback {
            continue;
        }
        let (tx, rx) = mpsc::channel();
        let slice = staging.slice(..);
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let data = slice.get_mapped_range();
        let sums: &[[f32; 4]] = bytemuck::cast_slice(&data);
        let image = Rgb32FImage::from_fn(w, h, |x, y| {
            let [r, g, b, _] = sums[(y * w + x) as usize];
            image::Rgb([r, g, b].map(|v| v / done as f32))
        });
        drop(data);
        staging.unmap();
        if let Some(window) = &mut preview {
            window.show(&renderer::to_display(&image), done)?;
        }
        if last {
            renderer::finish(image, path);
        }
    }
    Ok(())
}
