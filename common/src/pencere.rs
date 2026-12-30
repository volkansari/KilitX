//! Program pencerelerini açar (`eframe::run_native` yerine).
//!
//! Pencereler OpenGL 2.0 ile çizilir. Üreticinin ekran kartı sürücüsü kurulu olmayan Windows'ta ("Microsoft Basic
//! Display Adapter") yalnızca OpenGL 1.1 vardır ve hiçbir pencere, kilit ekranı da, açılamaz. Böyle bir
//! bilgisayarda DirectX 12 kullanılır; ekran kartı yoksa Windows'un yazılımsal çizicisi (WARP) devreye girer.

use eframe::{AppCreator, NativeOptions, Renderer};

pub fn run(name: &str, options: NativeOptions, creator: AppCreator<'_>) -> eframe::Result {
    let options = NativeOptions { renderer: Renderer::Glow, ..options };
    #[cfg(windows)]
    {
        use std::cell::RefCell;
        use std::rc::Rc;

        let creator = Rc::new(RefCell::new(Some(creator)));
        let spare = NativeOptions { renderer: Renderer::Wgpu, wgpu_options: directx(), ..options.clone() };
        let first = creator.clone();
        let res = eframe::run_native(
            name,
            options,
            Box::new(move |cc| match first.borrow_mut().take() {
                Some(f) => f(cc),
                None => Err("pencere zaten açıldı".into()),
            }),
        );
        let Err(e) = res else { return Ok(()) };
        // Program kurulduysa pencere açılmış, sonradan hata vermiştir: ikinci kez açılmaz.
        let Some(f) = creator.borrow_mut().take() else { return Err(e) };
        eprintln!("[kilitx] OpenGL kullanılamıyor ({e}); DirectX 12 deneniyor");
        eframe::run_native(name, spare, f)
    }
    #[cfg(not(windows))]
    eframe::run_native(name, options, creator)
}

#[cfg(windows)]
fn directx() -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetupCreateNew};
    use eframe::wgpu::{Backends, InstanceDescriptor};

    WgpuConfiguration {
        wgpu_setup: WgpuSetupCreateNew {
            instance_descriptor: InstanceDescriptor { backends: Backends::DX12, ..Default::default() },
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::future::Future;
    use std::task::{Context, Poll, Waker};

    use eframe::egui_wgpu::{Renderer, WgpuSetup};
    use eframe::wgpu::{DeviceType, RequestAdapterOptions, TextureFormat};

    /// Masaüstünde wgpu istekleri hemen yanıtlanır.
    fn now<T>(f: impl Future<Output = T>) -> T {
        match std::pin::pin!(f).poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(v) => v,
            Poll::Pending => panic!("yanıt gecikti"),
        }
    }

    /// Ekran kartı olmayan bilgisayar: arayüz Windows'un yazılımsal çizicisiyle (WARP) kurulabilmeli.
    #[test]
    fn draws_without_graphics_card() {
        let setup = super::directx().wgpu_setup;
        let WgpuSetup::CreateNew(new) = &setup else { panic!() };
        let instance = now(setup.new_instance());
        let options = RequestAdapterOptions { force_fallback_adapter: true, ..Default::default() };
        let adapter = now(instance.request_adapter(&options)).expect("yazılımsal çizici yok");
        assert_eq!(adapter.get_info().device_type, DeviceType::Cpu);
        let (device, _queue) = now(adapter.request_device(&(new.device_descriptor)(&adapter), None)).unwrap();
        // Gölgelendiriciler de derlenir; hata olursa wgpu panikler.
        Renderer::new(&device, TextureFormat::Bgra8Unorm, None, 1, false);
    }
}
