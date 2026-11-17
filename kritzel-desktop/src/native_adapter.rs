//! Graphics adapter on Windows: the GPU driving the panel, preferably with the DXGI flip model.
use eframe::wgpu;

fn rank(adapter: &wgpu::Adapter, preference: wgpu::PowerPreference) -> u32 {
    let info = adapter.get_info();
    let wanted = match preference {
        wgpu::PowerPreference::HighPerformance => wgpu::DeviceType::DiscreteGpu,
        _ => wgpu::DeviceType::IntegratedGpu,
    };
    // The GPU driving the panel weighs more than the API: otherwise a copy between the GPUs would be added.
    let mut score = 0;
    if info.device_type == wanted {
        score += 4;
    } else if matches!(
        info.device_type,
        wgpu::DeviceType::DiscreteGpu | wgpu::DeviceType::IntegratedGpu
    ) {
        score += 2;
    }
    if info.backend == wgpu::Backend::Dx12 {
        score += 1;
    }
    score
}

pub fn select(
    adapters: &[wgpu::Adapter],
    surface: Option<&wgpu::Surface<'_>>,
    preference: wgpu::PowerPreference,
) -> Result<wgpu::Adapter, String> {
    adapters
        .iter()
        .filter(|adapter| surface.is_none_or(|surface| adapter.is_surface_supported(surface)))
        .max_by_key(|adapter| rank(adapter, preference))
        .cloned()
        .ok_or_else(|| "Kein Grafikadapter für dieses Fenster.".to_owned())
}
