//! Video playback for the Trim screen.
//!
//! `windows-reactor` has no media element, so the system `MediaPlayer` runs in frame-server mode
//! and each decoded frame is copied into a composition swap chain shown by a `SwapChainPanel`.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::Duration;

use borncompress_core::TrimVolume;
use windows::Foundation::{Rect, TimeSpan, TypedEventHandler};
use windows::Graphics::DirectX::Direct3D11::IDirect3DSurface;
use windows::Media::Core::MediaSource;
use windows::Media::Playback::MediaPlayer;
use windows::Storage::StorageFile;
use windows::Win32::Foundation::{E_FAIL, HMODULE};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_FLAG, D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
    D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread,
    ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, DXGI_MATRIX_3X2_F, DXGI_PRESENT,
    DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIFactory2, IDXGISurface,
    IDXGISwapChain1, IDXGISwapChain2,
};
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11SurfaceFromDXGISurface;
use windows::core::{Error, HSTRING, IUnknown, Interface, Result};

const OPEN_TIMEOUT: Duration = Duration::from_secs(8);
const TICKS_PER_SECOND: f64 = 10_000_000.0;

struct Surface {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    swap_chain: IDXGISwapChain1,
    width: u32,
    height: u32,
    has_frame: bool,
}

// The device is created with multithread protection and every use goes through `Shared::surface`.
unsafe impl Send for Surface {}

#[derive(Default)]
struct Seek {
    active: bool,
    next: Option<f64>,
}

struct Shared {
    surface: Mutex<Surface>,
    seek: Mutex<Seek>,
    ended: AtomicBool,
}

pub struct Player {
    player: MediaPlayer,
    shared: Arc<Shared>,
}

impl Player {
    /// Opens `path` paused at `position`. Blocks, so call it from a worker thread.
    pub fn open(path: &Path, position: f64) -> Result<Self> {
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
        let source = MediaSource::CreateFromStorageFile(&file)?;

        let shared = Arc::new(Shared {
            surface: Mutex::new(Surface::new()?),
            seek: Mutex::new(Seek::default()),
            ended: AtomicBool::new(false),
        });
        // Built first so `Drop` closes the media player on every early return below.
        let this = Self {
            player: MediaPlayer::new()?,
            shared,
        };
        let player = &this.player;
        player.SetAutoPlay(false)?;
        player.SetIsVideoFrameServerEnabled(true)?;
        // Keeps the preview out of the system media controls.
        player.CommandManager()?.SetIsEnabled(false)?;

        let (sender, opened) = mpsc::channel();
        let failed = sender.clone();
        player.MediaOpened(&TypedEventHandler::new(move |_, _| {
            let _ = sender.send(true);
            Ok(())
        }))?;
        player.MediaFailed(&TypedEventHandler::new(move |_, _| {
            let _ = failed.send(false);
            Ok(())
        }))?;
        let shared = Arc::clone(&this.shared);
        player.VideoFrameAvailable(&TypedEventHandler::new(
            move |sender: windows::core::Ref<MediaPlayer>, _| {
                if let Some(player) = sender.as_ref() {
                    let mut surface = lock(&shared.surface);
                    surface.has_frame = true;
                    let _ = surface.draw(player);
                }
                Ok(())
            },
        ))?;
        let shared = Arc::clone(&this.shared);
        player.MediaEnded(&TypedEventHandler::new(move |_, _| {
            shared.ended.store(true, Ordering::SeqCst);
            Ok(())
        }))?;
        let shared = Arc::clone(&this.shared);
        player.SeekCompleted(&TypedEventHandler::new(
            move |sender: windows::core::Ref<MediaPlayer>, _| {
                let mut seek = lock(&shared.seek);
                seek.active = false;
                if let (Some(next), Some(player)) = (seek.next.take(), sender.as_ref()) {
                    seek.active = set_position(player, next).is_ok();
                }
                Ok(())
            },
        ))?;

        player.SetSource(&source)?;
        if !opened.recv_timeout(OPEN_TIMEOUT).unwrap_or(false) {
            return Err(Error::new(E_FAIL, "Windows can't play this video."));
        }
        if player.PlaybackSession()?.NaturalVideoWidth()? == 0 {
            return Err(Error::new(E_FAIL, "Windows can't decode this video track."));
        }
        if position > 0.0 {
            this.seek(position);
        }
        Ok(this)
    }

    pub fn swap_chain(&self) -> Option<IUnknown> {
        lock(&self.shared.surface).swap_chain.cast().ok()
    }

    /// Matches the swap chain to the panel, given its size in DIPs and its scale.
    pub fn resize(&self, width: f64, height: f64, scale_x: f32, scale_y: f32) {
        let mut surface = lock(&self.shared.surface);
        if surface.resize(width, height, scale_x, scale_y).is_ok() && surface.has_frame {
            let _ = surface.draw(&self.player);
        }
    }

    pub fn play(&self) {
        self.shared.ended.store(false, Ordering::SeqCst);
        let _ = self.player.Play();
    }

    pub fn pause(&self) {
        let _ = self.player.Pause();
    }

    pub fn set_volume(&self, volume: TrimVolume) {
        let _ = self.player.SetVolume(f64::from(volume.percent) / 100.0);
        let _ = self.player.SetIsMuted(volume.muted);
    }

    /// Seeks to `time`. While a seek is running only the latest request is kept.
    pub fn seek(&self, time: f64) {
        self.shared.ended.store(false, Ordering::SeqCst);
        let mut seek = lock(&self.shared.seek);
        if seek.active {
            seek.next = Some(time);
        } else {
            seek.active = set_position(&self.player, time).is_ok();
        }
    }

    /// Current position in seconds, or `None` while a seek is running.
    pub fn position(&self) -> Option<f64> {
        if lock(&self.shared.seek).active {
            return None;
        }
        let position = self.player.PlaybackSession().ok()?.Position().ok()?;
        Some(position.duration as f64 / TICKS_PER_SECOND)
    }

    pub fn ended(&self) -> bool {
        self.shared.ended.load(Ordering::SeqCst)
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.player.Pause();
        let _ = self.player.Close();
    }
}

impl Surface {
    fn new() -> Result<Self> {
        let (device, context) = create_device(
            D3D_DRIVER_TYPE_HARDWARE,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
        )
        .or_else(|_| create_device(D3D_DRIVER_TYPE_WARP, D3D11_CREATE_DEVICE_BGRA_SUPPORT))?;
        let (width, height) = (960, 540);
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width,
            Height: height,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            ..Default::default()
        };
        let swap_chain = unsafe {
            let _ = device
                .cast::<ID3D11Multithread>()?
                .SetMultithreadProtected(true);
            let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            factory.CreateSwapChainForComposition(&device, &desc, None)?
        };
        Ok(Self {
            device,
            context,
            swap_chain,
            width,
            height,
            has_frame: false,
        })
    }

    fn resize(&mut self, width: f64, height: f64, scale_x: f32, scale_y: f32) -> Result<()> {
        if width < 1.0 || height < 1.0 || scale_x <= 0.0 || scale_y <= 0.0 {
            return Ok(());
        }
        let pixel_width = (width * f64::from(scale_x)).round().max(1.0) as u32;
        let pixel_height = (height * f64::from(scale_y)).round().max(1.0) as u32;
        unsafe {
            if (pixel_width, pixel_height) != (self.width, self.height) {
                self.context.ClearState();
                self.context.Flush();
                self.swap_chain.ResizeBuffers(
                    2,
                    pixel_width,
                    pixel_height,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )?;
                self.width = pixel_width;
                self.height = pixel_height;
            }
            // The panel lays the swap chain out in DIPs; undo the scale so pixels map 1:1.
            self.swap_chain
                .cast::<IDXGISwapChain2>()?
                .SetMatrixTransform(&DXGI_MATRIX_3X2_F {
                    _11: 1.0 / scale_x,
                    _22: 1.0 / scale_y,
                    ..Default::default()
                })
        }
    }

    fn draw(&self, player: &MediaPlayer) -> Result<()> {
        let session = player.PlaybackSession()?;
        let target = fit(
            f64::from(session.NaturalVideoWidth()?),
            f64::from(session.NaturalVideoHeight()?),
            f64::from(self.width),
            f64::from(self.height),
        );
        unsafe {
            let buffer: ID3D11Texture2D = self.swap_chain.GetBuffer(0)?;
            let mut view = None;
            self.device
                .CreateRenderTargetView(&buffer, None, Some(&mut view))?;
            if let Some(view) = &view {
                self.context.ClearRenderTargetView(view, &[0.0; 4]);
            }
            let surface: IDirect3DSurface =
                CreateDirect3D11SurfaceFromDXGISurface(&buffer.cast::<IDXGISurface>()?)?.cast()?;
            player.CopyFrameToVideoSurfaceWithTargetRectangle(&surface, target)?;
            self.swap_chain.Present(0, DXGI_PRESENT(0)).ok()
        }
    }
}

fn create_device(
    driver: D3D_DRIVER_TYPE,
    flags: D3D11_CREATE_DEVICE_FLAG,
) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut device, mut context) = (None, None);
    unsafe {
        D3D11CreateDevice(
            None,
            driver,
            HMODULE::default(),
            flags,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
    }
    device
        .zip(context)
        .ok_or_else(|| Error::new(E_FAIL, "Direct3D returned no device."))
}

fn set_position(player: &MediaPlayer, time: f64) -> Result<()> {
    player.PlaybackSession()?.SetPosition(TimeSpan {
        duration: (time.max(0.0) * TICKS_PER_SECOND) as i64,
    })
}

/// Largest centred rectangle with the video's aspect ratio inside the surface.
fn fit(video_width: f64, video_height: f64, width: f64, height: f64) -> Rect {
    if video_width <= 0.0 || video_height <= 0.0 {
        return Rect {
            X: 0.0,
            Y: 0.0,
            Width: width as f32,
            Height: height as f32,
        };
    }
    let scale = (width / video_width).min(height / video_height);
    let (fit_width, fit_height) = (video_width * scale, video_height * scale);
    Rect {
        X: ((width - fit_width) / 2.0) as f32,
        Y: ((height - fit_height) / 2.0) as f32,
        Width: fit_width as f32,
        Height: fit_height as f32,
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn fit_letterboxes_and_pillarboxes() {
        let wide = fit(1920.0, 1080.0, 800.0, 800.0);
        assert_eq!(
            (wide.X, wide.Y, wide.Width, wide.Height),
            (0.0, 175.0, 800.0, 450.0)
        );
        let tall = fit(1080.0, 1920.0, 900.0, 640.0);
        assert_eq!(
            (tall.X, tall.Y, tall.Width, tall.Height),
            (270.0, 0.0, 360.0, 640.0)
        );
    }
}
