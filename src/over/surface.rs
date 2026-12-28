//! A transparent surface above everything on the screen, even fullscreen games. The game keeps the focus. This needs
//! `wlr-layer-shell`, which Hyprland, Sway, KDE Plasma and others have, but not GNOME.
use super::hand::Hand;
use bevy::window::{RawHandleWrapper, WindowWrapper};
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
    WaylandDisplayHandle, WaylandWindowHandle, WindowHandle,
};
use std::{
    collections::HashMap,
    ffi::{CStr, c_void},
    fs::File,
    io::Write,
    os::fd::{AsFd, FromRawFd},
    ptr::NonNull,
    time::Instant,
};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle,
    backend::ObjectId,
    delegate_noop,
    globals::{GlobalList, GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer, wl_callback, wl_compositor, wl_output, wl_pointer, wl_region, wl_registry, wl_seat, wl_shm,
        wl_shm_pool, wl_surface,
    },
};
use wayland_protocols::wp::{
    fractional_scale::v1::client::{wp_fractional_scale_manager_v1, wp_fractional_scale_v1},
    viewporter::client::{wp_viewport, wp_viewporter},
};
use wayland_protocols_wlr::{
    layer_shell::v1::client::{zwlr_layer_shell_v1, zwlr_layer_surface_v1},
    virtual_pointer::v1::client::{
        zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1, zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
    },
};
use zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1};
use zwlr_layer_surface_v1::{Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1};

/// The desktop gives scales in 120ths.
const WHOLE: f32 = 120.0;

/// The connection to the desktop. It costs nothing while no surface is open.
pub struct Shell {
    connection: Connection,
    queue: EventQueue<Heard>,
    globals: GlobalList,
    compositor: wl_compositor::WlCompositor,
    layers: ZwlrLayerShellV1,
    heard: Heard,
    /// The monitors, by their number in the protocol.
    outputs: HashMap<u32, wl_output::WlOutput>,
}

/// Events about the surfaces, by their id.
#[derive(Default)]
pub struct Heard {
    surfaces: HashMap<ObjectId, Told>,
    outputs: HashMap<ObjectId, String>,
}

#[derive(Default)]
struct Told {
    size: Option<(u32, u32)>,
    scale: Option<f32>,
    closed: bool,
    output: Option<ObjectId>,
    shown: Option<Instant>,
}

/// One surface. The renderer may still use it for a few frames after its end, so keep it that much longer.
pub struct Sheet {
    connection: Connection,
    surface: wl_surface::WlSurface,
    layer: ZwlrLayerSurfaceV1,
    viewport: Option<wp_viewport::WpViewport>,
    fraction: Option<wp_fractional_scale_v1::WpFractionalScaleV1>,
}

impl Drop for Sheet {
    fn drop(&mut self) {
        if let Some(fraction) = &self.fraction {
            fraction.destroy();
        }
        if let Some(viewport) = &self.viewport {
            viewport.destroy();
        }
        self.layer.destroy();
        self.surface.destroy();
        let _ = self.connection.flush();
    }
}

impl HasWindowHandle for Sheet {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let surface = NonNull::new(self.surface.id().as_ptr().cast::<c_void>()).ok_or(HandleError::Unavailable)?;
        let handle = RawWindowHandle::Wayland(WaylandWindowHandle::new(surface));
        // SAFETY: the surface lives as long as `self`.
        Ok(unsafe { WindowHandle::borrow_raw(handle) })
    }
}

impl HasDisplayHandle for Sheet {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        let display = self.connection.backend().display_ptr().cast::<c_void>();
        let handle = RawDisplayHandle::Wayland(WaylandDisplayHandle::new(
            NonNull::new(display).ok_or(HandleError::Unavailable)?,
        ));
        // SAFETY: the connection lives as long as `self`.
        Ok(unsafe { DisplayHandle::borrow_raw(handle) })
    }
}

/// Size in pixels, and how many of them make up one unit of the desktop.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Size {
    pub width: u32,
    pub height: u32,
    pub scale: f32,
}

impl Shell {
    /// None if the desktop has no such surfaces.
    pub fn open() -> Option<Self> {
        let connection = Connection::connect_to_env().ok()?;
        let (globals, mut queue) = registry_queue_init::<Heard>(&connection).ok()?;
        let handle = queue.handle();
        let compositor = globals.bind(&handle, 4..=6, ()).ok()?;
        let layers = globals.bind(&handle, 1..=4, ()).ok()?;
        let mut heard = Heard::default();
        queue.roundtrip(&mut heard).ok()?;
        let mut shell = Self { connection, queue, globals, compositor, layers, heard, outputs: HashMap::new() };
        shell.look();
        Some(shell)
    }

    /// Adds new monitors and removes those that are gone.
    fn look(&mut self) {
        let there = self.globals.contents().with_list(|list| {
            let outputs = list.iter().filter(|global| global.interface == "wl_output" && global.version >= 4);
            outputs.map(|global| global.name).collect::<Vec<_>>()
        });
        self.outputs.retain(|name, output| {
            let stays = there.contains(name);
            if !stays {
                self.heard.outputs.remove(&output.id());
                output.release();
            }
            stays
        });
        let new: Vec<_> = there.into_iter().filter(|name| !self.outputs.contains_key(name)).collect();
        if new.is_empty() {
            return;
        }
        for name in new {
            let output = self.globals.registry().bind(name, 4, &self.queue.handle(), ());
            self.outputs.insert(name, output);
        }
        let _ = self.queue.roundtrip(&mut self.heard);
    }

    /// Creates a surface that covers this monitor, or else the active one. Wait for `size` before drawing on it.
    pub fn cover(&mut self, screen: Option<&str>) -> WindowWrapper<Sheet> {
        self.look();
        let sheet = self.sheet(Anchor::all(), (0, 0), screen);
        sheet.surface.commit();
        let _ = self.connection.flush();
        WindowWrapper::new(sheet)
    }

    fn sheet(&mut self, anchor: Anchor, (width, height): (u32, u32), screen: Option<&str>) -> Sheet {
        let named = |output: &&wl_output::WlOutput| self.heard.outputs.get(&output.id()).map(String::as_str) == screen;
        let output = screen.and_then(|_| self.outputs.values().find(named));
        let handle = self.queue.handle();
        let surface = self.compositor.create_surface(&handle, ());
        let layer =
            self.layers.get_layer_surface(&surface, output, Layer::Overlay, "onlauncher".into(), &handle, surface.id());
        layer.set_anchor(anchor);
        layer.set_size(width, height);
        layer.set_exclusive_zone(-1);
        // The game must not lose the focus, as many would minimise themselves or stop.
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        let nothing = self.compositor.create_region(&handle, ());
        surface.set_input_region(Some(&nothing));
        nothing.destroy();
        let viewporter: Option<wp_viewporter::WpViewporter> = self.globals.bind(&handle, 1..=1, ()).ok();
        let fractions: Option<wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1> =
            self.globals.bind(&handle, 1..=1, ()).ok();
        // Both are needed together.
        let (viewport, fraction) = match viewporter.zip(fractions) {
            Some((viewporter, fractions)) => (
                Some(viewporter.get_viewport(&surface, &handle, ())),
                Some(fractions.get_fractional_scale(&surface, &handle, surface.id())),
            ),
            None => (None, None),
        };
        self.heard.surfaces.insert(surface.id(), Told::default());
        Sheet { connection: self.connection.clone(), surface, layer, viewport, fraction }
    }

    /// Reads new events without waiting. False once the desktop is gone.
    pub fn listen(&mut self) -> bool {
        // The renderer reads from the same connection on its own thread.
        if let Some(guard) = self.queue.prepare_read() {
            match guard.read() {
                Ok(_) => {}
                Err(wayland_client::backend::WaylandError::Io(error))
                    if error.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(_) => return false,
            }
        }
        self.queue.dispatch_pending(&mut self.heard).is_ok() && self.connection.flush().is_ok()
    }

    /// None until the desktop has sent the size.
    pub fn size(&self, sheet: &Sheet) -> Option<Size> {
        let told = self.heard.surfaces.get(&sheet.surface.id())?;
        let (width, height) = told.size?;
        let scale = told.scale.unwrap_or(1.0);
        if let Some(viewport) = &sheet.viewport {
            viewport.set_destination(width.max(1) as i32, height.max(1) as i32);
        }
        let pixels = |length: u32| (length as f32 * scale).round().max(1.0) as u32;
        Some(Size { width: pixels(width), height: pixels(height), scale })
    }

    /// Waits for the size of a new surface.
    pub fn wait(&mut self, sheet: &Sheet) -> Option<Size> {
        for _ in 0..10 {
            self.queue.roundtrip(&mut self.heard).ok()?;
            if let Some(size) = self.size(sheet) {
                return Some(size);
            }
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        None
    }

    pub fn is_closed(&self, sheet: &Sheet) -> bool {
        self.heard.surfaces.get(&sheet.surface.id()).is_none_or(|told| told.closed)
    }

    /// Requests the time at which the next frame on this surface reaches the screen, for `shown`.
    pub fn time(&self, sheet: &Sheet) {
        sheet.surface.frame(&self.queue.handle(), sheet.surface.id());
    }

    pub fn shown(&self, sheet: &Sheet) -> Option<Instant> {
        self.heard.surfaces.get(&sheet.surface.id())?.shown
    }

    /// The name of its monitor, such as "DP-1".
    pub fn screen(&self, sheet: &Sheet) -> Option<&str> {
        let output = self.heard.surfaces.get(&sheet.surface.id())?.output.as_ref()?;
        self.heard.outputs.get(output).map(String::as_str)
    }

    /// Call this once a surface is no longer used.
    pub fn forget(&mut self, sheet: &Sheet) {
        self.heard.surfaces.remove(&sheet.surface.id());
    }

    pub fn hand(&mut self) -> Option<Hand> {
        Hand::new(&self.connection, &self.globals, &self.queue.handle())
    }

    /// A virtual mouse. None if the desktop does not allow it.
    pub fn mouse(&mut self) -> Option<Mouse> {
        let handle = self.queue.handle();
        let seat: wl_seat::WlSeat = self.globals.bind(&handle, 1..=1, ()).ok()?;
        let mice: ZwlrVirtualPointerManagerV1 = self.globals.bind(&handle, 1..=2, ()).ok()?;
        let device = mice.create_virtual_pointer(Some(&seat), &handle, ());
        Some(Mouse { connection: self.connection.clone(), device, begun: Instant::now(), down: None })
    }

    /// A small red dot in the corner that stays until it is dropped. It is drawn once and then costs nothing.
    pub fn dot(&mut self, screen: Option<&str>) -> Option<Dot> {
        const SIDE: i32 = 18;
        const EDGE: i32 = 22;
        let handle = self.queue.handle();
        let shm: wl_shm::WlShm = self.globals.bind(&handle, 1..=1, ()).ok()?;
        let sheet = self.sheet(Anchor::Top | Anchor::Right, (SIDE as u32, SIDE as u32), screen);
        sheet.layer.set_margin(EDGE, EDGE, 0, 0);
        sheet.surface.commit();
        self.wait(&sheet)?;
        let pixels = dot_pixels(SIDE);
        let file = shared(c"onlauncher-dot", &pixels)?;
        let pool = shm.create_pool(file.as_fd(), pixels.len() as i32, &handle, ());
        let buffer = pool.create_buffer(0, SIDE, SIDE, SIDE * 4, wl_shm::Format::Argb8888, &handle, ());
        pool.destroy();
        sheet.surface.attach(Some(&buffer), 0, 0);
        sheet.surface.damage_buffer(0, 0, SIDE, SIDE);
        sheet.surface.commit();
        let _ = self.connection.flush();
        Some(Dot { buffer, _sheet: sheet })
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Click {
    Left,
    Right,
}

pub struct Mouse {
    connection: Connection,
    device: ZwlrVirtualPointerV1,
    begun: Instant,
    down: Option<Click>,
}

impl Mouse {
    fn now(&self) -> u32 {
        self.begun.elapsed().as_millis() as u32
    }

    /// In the desktop's own units.
    pub fn go(&self, by: bevy::math::Vec2) {
        self.device.motion(self.now(), by.x.into(), by.y.into());
        self.done();
    }

    /// None releases the button.
    pub fn press(&mut self, click: Option<Click>) {
        let before = std::mem::replace(&mut self.down, click);
        if before == click {
            return;
        }
        for (click, state) in [(before, wl_pointer::ButtonState::Released), (click, wl_pointer::ButtonState::Pressed)] {
            if let Some(click) = click {
                // BTN_LEFT and BTN_RIGHT.
                self.device.button(self.now(), if click == Click::Left { 0x110 } else { 0x111 }, state);
            }
        }
        self.done();
    }

    pub fn scroll(&self, down: f64) {
        self.device.axis_source(wl_pointer::AxisSource::Finger);
        self.device.axis(self.now(), wl_pointer::Axis::VerticalScroll, down);
        self.done();
    }

    fn done(&self) {
        self.device.frame();
        let _ = self.connection.flush();
    }
}

impl Drop for Mouse {
    fn drop(&mut self) {
        // A button that stays down would keep dragging whatever is below.
        self.press(None);
        self.device.destroy();
        let _ = self.connection.flush();
    }
}

pub struct Dot {
    buffer: wl_buffer::WlBuffer,
    _sheet: Sheet,
}

impl Drop for Dot {
    fn drop(&mut self) {
        self.buffer.destroy();
    }
}

/// A file in memory that the desktop can read.
pub(super) fn shared(name: &CStr, bytes: &[u8]) -> Option<File> {
    // SAFETY: the name is a valid text, and the new file belongs to nobody else.
    let mut file = unsafe {
        let file = libc::memfd_create(name.as_ptr(), libc::MFD_CLOEXEC);
        (file >= 0).then(|| File::from_raw_fd(file))?
    };
    file.write_all(bytes).ok()?;
    Some(file)
}

/// Red with a thin dark edge, so that it is visible on anything. Blue, green, red and alpha, premultiplied.
fn dot_pixels(side: i32) -> Vec<u8> {
    let middle = side as f32 / 2.0;
    let mut pixels = vec![];
    for at in 0..side * side {
        let (x, y) = ((at % side) as f32 + 0.5 - middle, (at / side) as f32 + 0.5 - middle);
        let far = x.hypot(y);
        let edge = (middle - far).clamp(0.0, 1.0) * 0.55;
        let red = (middle - 2.0 - far).clamp(0.0, 1.0);
        let solid = red + edge * (1.0 - red);
        pixels.extend([0.24 * red, 0.23 * red, 0.96 * red, solid].map(|part| (part * 255.0).round() as u8));
    }
    pixels
}

/// For the renderer.
pub fn handle(sheet: &WindowWrapper<Sheet>) -> Option<RawHandleWrapper> {
    RawHandleWrapper::new(sheet).ok()
}

impl Heard {
    fn told(&mut self, surface: &ObjectId) -> Option<&mut Told> {
        self.surfaces.get_mut(surface)
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, ObjectId> for Heard {
    fn event(
        heard: &mut Self,
        layer: &ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        surface: &ObjectId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, width, height } => {
                layer.ack_configure(serial);
                if let Some(told) = heard.told(surface) {
                    told.size = Some((width, height));
                }
            }
            zwlr_layer_surface_v1::Event::Closed => {
                if let Some(told) = heard.told(surface) {
                    told.closed = true;
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wp_fractional_scale_v1::WpFractionalScaleV1, ObjectId> for Heard {
    fn event(
        heard: &mut Self,
        _: &wp_fractional_scale_v1::WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        surface: &ObjectId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let (wp_fractional_scale_v1::Event::PreferredScale { scale }, Some(told)) = (event, heard.told(surface)) {
            told.scale = Some((scale as f32 / WHOLE).clamp(0.5, 8.0));
        }
    }
}

impl Dispatch<wl_surface::WlSurface, ()> for Heard {
    fn event(
        heard: &mut Self,
        surface: &wl_surface::WlSurface,
        event: wl_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let (wl_surface::Event::Enter { output }, Some(told)) = (event, heard.told(&surface.id())) {
            told.output = Some(output.id());
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ObjectId> for Heard {
    fn event(
        heard: &mut Self,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        surface: &ObjectId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let (wl_callback::Event::Done { .. }, Some(told)) = (event, heard.told(surface)) {
            told.shown = Some(Instant::now());
        }
    }
}

impl Dispatch<wl_output::WlOutput, ()> for Heard {
    fn event(
        heard: &mut Self,
        output: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = event {
            heard.outputs.insert(output.id(), name);
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Heard {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Heard: ignore wl_compositor::WlCompositor);
delegate_noop!(Heard: ignore wl_region::WlRegion);
delegate_noop!(Heard: ignore wl_seat::WlSeat);
delegate_noop!(Heard: ignore ZwlrVirtualPointerManagerV1);
delegate_noop!(Heard: ignore ZwlrVirtualPointerV1);
delegate_noop!(Heard: ignore wl_shm::WlShm);
delegate_noop!(Heard: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Heard: ignore wl_buffer::WlBuffer);
delegate_noop!(Heard: ignore ZwlrLayerShellV1);
delegate_noop!(Heard: ignore wp_viewporter::WpViewporter);
delegate_noop!(Heard: ignore wp_viewport::WpViewport);
delegate_noop!(Heard: ignore wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dot_is_round_and_red() {
        let pixels = dot_pixels(18);
        let at = |x: usize, y: usize| &pixels[(y * 18 + x) * 4..][..4];
        assert_eq!(at(0, 0), [0, 0, 0, 0]);
        assert_eq!(at(9, 9)[3], 255);
        assert!(at(9, 9)[2] > 200);
        // No colour is above its alpha, or the edge would glow.
        assert!(pixels.chunks(4).all(|pixel| pixel[..3].iter().all(|part| *part <= pixel[3])));
    }
}
