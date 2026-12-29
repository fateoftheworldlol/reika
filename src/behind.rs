//! The picture of one window that is behind other windows (Windows.Graphics.Capture). `capture.rs` uses it only while
//! the user is away from the game: the picture of the screen costs less, but it has only what is in front.

use std::sync::Arc;
use windows::core::{factory, IInspectable, Interface, Result};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::{Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11Texture2D};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

/// Says that there is a new picture. The threads of Windows and ours share it, and the last one closes it.
struct Signal(HANDLE);
unsafe impl Send for Signal {}
unsafe impl Sync for Signal {}
impl Drop for Signal {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub struct Behind {
    pub window: isize,
    device: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: SizeInt32,
    new: Arc<Signal>,
    /// There was a picture.
    pub works: bool,
}

impl Behind {
    pub unsafe fn new(device: &ID3D11Device, window: isize, fps: u32) -> Result<Behind> {
        let item: GraphicsCaptureItem = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(HWND(window as *mut _))?;
        let device: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)?.cast()?;
        let size = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
        let new = Arc::new(Signal(CreateEventW(None, false, false, None)?));
        let tell = new.clone();
        pool.FrameArrived(&TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(move |_, _| SetEvent(tell.0)))?;
        let session = pool.CreateCaptureSession(&item)?;
        // Older versions of Windows do not know all of these. The picture is right without them.
        let _ = session.SetIsCursorCaptureEnabled(false);
        let _ = session.SetIsBorderRequired(false);
        // Two for one of ours. The same number would not fit into the steps of the screen, and pictures would be missing.
        let _ = session.SetMinUpdateInterval(TimeSpan { Duration: 10_000_000 / (fps as i64 * 2) });
        session.StartCapture()?;
        Ok(Behind { window, device, pool, session, size, new, works: false })
    }

    /// Give the newest picture to `with`, if there is a new one. Waits up to `wait_ms` for it.
    pub unsafe fn next(&mut self, wait_ms: u32, with: impl FnOnce(&ID3D11Texture2D)) -> bool {
        let mut frame = self.newest();
        if frame.is_none() && wait_ms > 0 {
            WaitForSingleObject(self.new.0, wait_ms);
            frame = self.newest();
        }
        let Some(f) = frame else { return false };
        let size = f.ContentSize().unwrap_or(self.size);
        let tex = f.Surface().and_then(|s| s.cast::<IDirect3DDxgiInterfaceAccess>()).and_then(|a| a.GetInterface::<ID3D11Texture2D>());
        let ok = size == self.size && tex.is_ok();
        if let (true, Ok(t)) = (ok, &tex) {
            with(t);
            self.works = true;
        }
        let _ = f.Close();
        if size != self.size && size.Width > 0 && size.Height > 0 {
            // The window has a new size. The next picture has it too.
            self.size = size;
            let _ = self.pool.Recreate(&self.device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size);
        }
        ok
    }

    fn newest(&self) -> Option<Direct3D11CaptureFrame> {
        let mut last: Option<Direct3D11CaptureFrame> = None;
        while let Ok(f) = self.pool.TryGetNextFrame() {
            if let Some(old) = last.replace(f) {
                let _ = old.Close();
            }
        }
        last
    }
}

impl Drop for Behind {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}