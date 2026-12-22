//! The panel and the GPU. Runs only on the phone, so it holds as little logic as possible.

use std::error::Error;
use std::fs::OpenOptions;
use std::path::Path;

use smithay::backend::allocator::gbm::{GbmAllocator, GbmBufferFlags, GbmDevice};
use smithay::backend::allocator::Fourcc;
use smithay::backend::drm::compositor::{DrmCompositor, FrameFlags};
use smithay::backend::drm::exporter::gbm::GbmFramebufferExporter;
use smithay::backend::drm::{DrmDevice, DrmDeviceFd, DrmDeviceNotifier, DrmNode, DrmSurface, NodeType};
use smithay::backend::egl::{EGLContext, EGLDisplay};
use smithay::backend::renderer::element::surface::{render_elements_from_surface_tree, WaylandSurfaceRenderElement};
use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::backend::renderer::{Color32F, ImportDma};
use smithay::output::Mode as OutputMode;
use smithay::reexports::drm::control::{connector, crtc, Device, Mode, ModeTypeFlags};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::DisplayHandle;
use smithay::utils::DeviceFd;
use smithay::wayland::dmabuf::DmabufFeedbackBuilder;

use crate::clients::{Clients, Panel, SCALE};

/// Shown wherever no window is.
const BACKGROUND: Color32F = Color32F::new(0.05, 0.07, 0.12, 1.0);

/// Pixel formats for the panel, best first. Windows can be see-through, the panel can't.
const PANEL_FORMATS: [Fourcc; 2] = [Fourcc::Xrgb8888, Fourcc::Argb8888];

/// Puts frames on the panel.
type PanelCompositor = DrmCompositor<GbmAllocator<DrmDeviceFd>, GbmFramebufferExporter<DrmDeviceFd>, (), DrmDeviceFd>;

/// The opened display device, before there is anything to show on it.
pub struct Card {
    device: DrmDevice,
    gbm: GbmDevice<DrmDeviceFd>,
    renderer: GlesRenderer,
    surface: DrmSurface,
    /// The panel it found.
    pub panel: Panel,
}

/// The panel with the renderer that draws on it.
pub struct Screen {
    renderer: GlesRenderer,
    compositor: PanelCompositor,
    // Keeps the display device open and under our control.
    _device: DrmDevice,
}

impl Card {
    /// Opens the display device, starts the GPU and finds the panel.
    ///
    /// # Arguments
    ///
    /// * `path` - The display device, such as `/dev/dri/card0`.
    ///
    /// # Returns
    ///
    /// The card, and the event source that reports shown frames.
    ///
    /// # Errors
    ///
    /// Names the step that failed, so the log shows whether the device, the GPU or the panel is missing.
    pub fn open(path: &Path) -> Result<(Self, DrmDeviceNotifier), Box<dyn Error>> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(|error| format!("can't open {}: {error}", path.display()))?;
        let fd = DrmDeviceFd::new(DeviceFd::from(std::os::fd::OwnedFd::from(file)));
        let (mut device, events) =
            DrmDevice::new(fd.clone(), true).map_err(|error| format!("can't use the display device: {error}"))?;

        let gbm = GbmDevice::new(fd).map_err(|error| format!("can't allocate display buffers: {error}"))?;
        let renderer = start_gpu(&gbm).map_err(|error| format!("can't start the GPU: {error}"))?;

        let (connector, crtc, mode) = find_panel(&device)?;
        let surface = device
            .create_surface(crtc, mode, &[connector.handle()])
            .map_err(|error| format!("can't use the panel: {error}"))?;

        let mode = OutputMode::from(mode);
        let (width, height) = connector.size().unwrap_or_default();
        let panel = Panel {
            pixels: mode.size,
            millimetres: (i32::try_from(width)?, i32::try_from(height)?).into(),
            refresh: mode.refresh,
        };

        Ok((
            Self {
                device,
                gbm,
                renderer,
                surface,
                panel,
            },
            events,
        ))
    }

    /// Lets clients share GPU buffers, and gets ready to draw.
    ///
    /// # Arguments
    ///
    /// * `clients` - Gets the buffer formats that the GPU can read.
    /// * `display` - The Wayland display to announce them on.
    ///
    /// # Errors
    ///
    /// If the GPU can't be offered to apps, or the panel accepts none of the formats that it can draw.
    pub fn into_screen(self, clients: &mut Clients, display: &DisplayHandle) -> Result<Screen, Box<dyn Error>> {
        // Apps have to be told which device draws, or Mesa falls back to the CPU. They
        // can't open the display device, so name the GPU's render node.
        let gpu = DrmNode::from_file(&self.gbm)
            .ok()
            .and_then(|card| card.node_with_type(NodeType::Render))
            .ok_or("the GPU has no render node")?
            .map_err(|error| format!("can't find the GPU's render node: {error}"))?;
        let offer = DmabufFeedbackBuilder::new(gpu.dev_id(), self.renderer.dmabuf_formats())
            .build()
            .map_err(|error| format!("can't describe the GPU's buffer formats: {error}"))?;
        clients
            .dmabuf
            .create_global_with_default_feedback::<Clients>(display, &offer);

        let flags = GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT;
        let render_formats = self.renderer.egl_context().dmabuf_render_formats().clone();
        let compositor = DrmCompositor::new(
            &clients.output,
            self.surface,
            None,
            GbmAllocator::new(self.gbm.clone(), flags),
            GbmFramebufferExporter::new(self.gbm, None),
            PANEL_FORMATS,
            render_formats,
            self.device.cursor_size(),
            None,
        )
        .map_err(|error| format!("can't draw on the panel: {error}"))?;

        Ok(Screen {
            renderer: self.renderer,
            compositor,
            _device: self.device,
        })
    }
}

impl Screen {
    /// Checks the GPU buffers that apps offered since the last call, and answers the apps.
    ///
    /// # Arguments
    ///
    /// * `clients` - Holds the unchecked buffers.
    pub fn check_buffers(&mut self, clients: &mut Clients) {
        for (buffer, notifier) in clients.unchecked_buffers.drain(..) {
            if self.renderer.import_dmabuf(&buffer, None).is_ok() {
                // This fails only if the app is already gone.
                let _ = notifier.successful::<Clients>();
            } else {
                notifier.failed();
            }
        }
    }

    /// Draws the window and hands the frame to the panel.
    ///
    /// # Arguments
    ///
    /// * `window` - The surface to show, or nothing for the bare background.
    ///
    /// # Returns
    ///
    /// True if the panel will report the frame as shown; false if nothing changed.
    ///
    /// # Errors
    ///
    /// If the GPU or the panel failed.
    pub fn draw(&mut self, window: Option<&WlSurface>) -> Result<bool, Box<dyn Error>> {
        let elements: Vec<WaylandSurfaceRenderElement<GlesRenderer>> = match window {
            Some(surface) => render_elements_from_surface_tree(
                &mut self.renderer,
                surface,
                (0, 0),
                f64::from(SCALE),
                1.0,
                Kind::Unspecified,
            ),
            None => Vec::new(),
        };

        // Without flags the GPU draws everything and no window goes straight to the display hardware.
        let frame = self
            .compositor
            .render_frame(&mut self.renderer, &elements, BACKGROUND, FrameFlags::empty())
            .map_err(|error| format!("can't draw a frame: {error}"))?;

        if frame.is_empty {
            return Ok(false);
        }

        self.compositor
            .queue_frame(())
            .map_err(|error| format!("can't show a frame: {error}"))?;
        Ok(true)
    }

    /// Frees the previous frame's buffer once the panel shows the new one.
    ///
    /// # Errors
    ///
    /// If the panel failed.
    pub fn frame_shown(&mut self) -> Result<(), Box<dyn Error>> {
        self.compositor
            .frame_submitted()
            .map_err(|error| format!("the panel didn't take a frame: {error}"))?;
        Ok(())
    }
}

/// Starts OpenGL ES on the GPU.
///
/// # Arguments
///
/// * `gbm` - The device that owns the GPU.
///
/// # Errors
///
/// If the firmware or the driver is missing.
fn start_gpu(gbm: &GbmDevice<DrmDeviceFd>) -> Result<GlesRenderer, Box<dyn Error>> {
    // SAFETY: no other code in this process creates EGL displays, so smithay's own
    // bookkeeping decides when this one is closed.
    let display = unsafe { EGLDisplay::new(gbm.clone()) }?;
    let context = EGLContext::new(&display)?;

    // SAFETY: the context was just created and is used only by this renderer, on this thread.
    Ok(unsafe { GlesRenderer::new(context) }?)
}

/// Finds the first connected panel and how to drive it.
///
/// # Arguments
///
/// * `device` - The display device to search.
///
/// # Returns
///
/// The connector, the display engine that can feed it, and its preferred mode.
///
/// # Errors
///
/// If no panel is connected or nothing can drive it.
fn find_panel(device: &DrmDevice) -> Result<(connector::Info, crtc::Handle, Mode), Box<dyn Error>> {
    let resources = device.resource_handles()?;
    let connector = resources
        .connectors()
        .iter()
        .filter_map(|handle| device.get_connector(*handle, true).ok())
        .find(|info| info.state() == connector::State::Connected)
        .ok_or("no panel is connected")?;

    let modes = connector.modes();
    let mode = modes
        .iter()
        .find(|mode| mode.mode_type().contains(ModeTypeFlags::PREFERRED))
        .or(modes.first())
        .ok_or("the panel has no mode")?;

    let crtc = connector
        .encoders()
        .iter()
        .filter_map(|handle| device.get_encoder(*handle).ok())
        .find_map(|encoder| resources.filter_crtcs(encoder.possible_crtcs()).first().copied())
        .ok_or("nothing can drive the panel")?;

    Ok((connector.clone(), crtc, *mode))
}
