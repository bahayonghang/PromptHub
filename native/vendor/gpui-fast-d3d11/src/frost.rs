// PromptHub addition to gpui-fast-d3d11 0.1.24, Apache-2.0.
//! The NSH engine owns a lease. GPUI consumes the corresponding scene on its render thread.
use parking_lot::Mutex;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, Ordering},
};

use anyhow::{Context, Result, ensure};
use gpui::Scene;
use std::ops::Range;

use crate::directx_renderer::RENDER_TARGET_FORMAT;
use gpui::{AtlasTextureId, Bounds, ScaledPixels};
use std::collections::HashSet;
use windows::Win32::Graphics::{
    Direct3D11::{
        D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BOX,
        D3D11_RESOURCE_MISC_GENERATE_MIPS, D3D11_TEXTURE2D_DESC, ID3D11Device, ID3D11DeviceContext,
        ID3D11ShaderResourceView, ID3D11Texture2D,
    },
    Dxgi::Common::DXGI_SAMPLE_DESC,
};

// PromptHub hosts one workbench. Only its marked scene can consume this lease.
static CURRENT: Mutex<Option<Arc<Request>>> = Mutex::new(None);
static NEXT: AtomicU32 = AtomicU32::new(0);

type Publish = dyn Fn(&mut dyn FnMut()) -> bool + Send + Sync;

struct Request {
    scrim: u32,
    sheet: u32,
    cache: Mutex<Option<Cache>>,
    missing: AtomicU32,
    failed: AtomicBool,
    on_failure: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    publish: Box<Publish>,
}

/// Dropping the NSH owner invalidates even an in-flight frame.
pub struct Panel(Arc<Request>);

impl Drop for Panel {
    fn drop(&mut self) {
        let mut slot = CURRENT.lock();
        if slot.as_ref().is_some_and(|r| Arc::ptr_eq(r, &self.0)) {
            slot.take();
        }
    }
}

impl Panel {
    /// A one-shot marker in the low bits of the scrim, in RRGGBBAA order.
    pub fn scrim(&self) -> u32 {
        self.0.scrim
    }
}

/// Reserve a new generation. The publisher checks the live authorization
/// and performs the supplied swap atomically with respect to revocation.
pub fn reserve(
    sheet: u32,
    publish: impl Fn(&mut dyn FnMut()) -> bool + Send + Sync + 'static,
    on_failure: impl FnOnce() + Send + 'static,
) -> Panel {
    let n = NEXT.fetch_add(1, Ordering::Relaxed).wrapping_add(1) % 512;
    let scrim = 0x0c223837 + ((n & 7) << 24) + ((n & 56) << 13) + ((n & 448) << 2);
    let request = Arc::new(Request {
        scrim,
        sheet,
        cache: Mutex::default(),
        missing: AtomicU32::new(0),
        failed: AtomicBool::new(false),
        on_failure: Mutex::new(Some(Box::new(on_failure))),
        publish: Box::new(publish),
    });
    *CURRENT.lock() = Some(request.clone());
    Panel(request)
}

fn current() -> Option<Arc<Request>> {
    let panel = CURRENT.lock().clone()?;
    if !panel.failed.load(Ordering::Acquire) && (panel.publish)(&mut || {}) {
        Some(panel)
    } else {
        panel.cache.lock().take();
        None
    }
}

/// Whether the workbench currently has an authorized material request.
pub fn requested() -> bool {
    current().is_some()
}

/// The rounded fill following this generation's full-window scrim. GPUI
/// splits a rounded quad into a masked center and up to four masked strips.
/// Every piece retains the original bounds. Refuse missing or ambiguous
/// candidates instead of sampling an ordinary card or another dialog.
pub fn region(scene: &Scene, size: (u32, u32)) -> Result<Option<Range<usize>>> {
    let Some(panel) = current() else {
        return Ok(None);
    };
    panel.region(scene, size)
}

fn select(panel: &Request, scene: &Scene, size: (u32, u32)) -> Result<Range<usize>> {
    let marker = gpui::rgba(panel.scrim).into();
    let sheet = gpui::rgb(panel.sheet).into();
    let mut hits = scene.quads.iter().enumerate().filter(|(_, q)| {
        q.background.as_solid() == Some(marker)
            && q.bounds.origin == Default::default()
            && q.bounds.size.width.0 == size.0 as f32
            && q.bounds.size.height.0 == size.1 as f32
    });
    let (index, _) = hits.next().context("modal scrim missing")?;
    ensure!(hits.next().is_none(), "ambiguous modal scrim");
    let start = index + 1;
    let first = scene.quads.get(start).context("panel fill missing")?;
    let b = first.bounds;
    ensure!(
        b.left().0 >= 0.
            && b.top().0 >= 0.
            && b.size.width.0 >= 8.
            && b.size.height.0 >= 8.
            && b.right().0 <= size.0 as f32
            && b.bottom().0 <= size.1 as f32,
        "invalid panel bounds"
    );
    let count = scene.quads[start..]
        .iter()
        .take_while(|q| q.bounds == b && q.background.as_solid() == Some(sheet))
        .count();
    let pieces = start..start + count;
    ensure!(
        (1..=5).contains(&count)
            && scene.quads[pieces.clone()]
                .iter()
                .any(|q| q.corner_radii.top_left.0 > 0.),
        "missing rounded panel"
    );
    Ok(pieces)
}

/// The content behind the scrim and the device-pixel footprint, never draft text.
#[derive(PartialEq)]
pub struct Source {
    bounds: Bounds<ScaledPixels>,
    signature: u64,
    radius: ScaledPixels,
}

impl Source {
    /// Keep the ordering from GPUI's sorter. A full-window scrim intersects
    /// everything before it. Later input, caret and button changes are irrelevant.
    pub fn identify(
        scene: &Scene,
        scrim: usize,
        uploads: &HashSet<(AtlasTextureId, u32)>,
    ) -> Option<Self> {
        let order = scene.quads.get(scrim)?.order;
        let panel = scene.quads.get(scrim + 1)?;
        let signature = crate::fast::partial::behind(scene, uploads, order)?;
        Some(Self {
            bounds: panel.bounds,
            signature,
            radius: scene
                .quads
                .get(scrim + 2)
                .filter(|q| q.bounds == panel.bounds)
                .unwrap_or(panel)
                .corner_radii
                .top_left,
        })
    }
}

struct Cache {
    source: Source,
    device: ID3D11Device,
    view: ID3D11ShaderResourceView,
}

fn sample(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    target: &ID3D11Texture2D,
    bounds: Bounds<ScaledPixels>,
) -> Result<ID3D11ShaderResourceView> {
    let area = D3D11_BOX {
        left: bounds.left().0 as u32,
        top: bounds.top().0 as u32,
        front: 0,
        right: bounds.right().0 as u32,
        bottom: bounds.bottom().0 as u32,
        back: 1,
    };
    let desc = D3D11_TEXTURE2D_DESC {
        Width: area.right - area.left,
        Height: area.bottom - area.top,
        MipLevels: 3,
        ArraySize: 1,
        Format: RENDER_TARGET_FORMAT,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
        MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
        ..Default::default()
    };
    let mut texture = None;
    let mut view = None;
    // SAFETY: GPUI snaps bounds to device pixels. The validated region
    // is inside this renderer's BGRA8 target and the copy is 1:1.
    unsafe {
        device.CreateTexture2D(&desc, None, Some(&mut texture))?;
        let texture = texture.context("frost texture")?;
        device.CreateShaderResourceView(&texture, None, Some(&mut view))?;
        let view = view.context("frost view")?;
        context.CopySubresourceRegion(&texture, 0, 0, 0, 0, target, 0, Some(&area));
        context.GenerateMips(&view);
        device.GetDeviceRemovedReason()?;
        Ok(view)
    }
}

pub(crate) struct Frame {
    pub scrim: usize,
    panel: Arc<Request>,
    target: ID3D11Texture2D,
    source: Option<Source>,
    bounds: Bounds<ScaledPixels>,
}

impl Request {
    fn region(&self, scene: &Scene, size: (u32, u32)) -> Result<Option<Range<usize>>> {
        // NSH can reserve the next panel before GPUI consumes the old scene.
        // Give the handoff two frames. A present but malformed marker must
        // still fail immediately. Count consecutive misses on this lease only.
        let marker = gpui::rgba(self.scrim).into();
        if scene
            .quads
            .iter()
            .any(|q| q.background.as_solid() == Some(marker))
        {
            self.missing.store(0, Ordering::Relaxed);
        } else if self.missing.fetch_add(1, Ordering::Relaxed) < 2 {
            return Ok(None);
        }
        select(self, scene, size)
            .inspect_err(|error| self.failed(error))
            .map(Some)
    }

    fn failed(&self, error: &anyhow::Error) {
        self.cache.lock().take();
        if self.failed.swap(true, Ordering::AcqRel) {
            return;
        }
        // A late render must not report the old panel's failure to a new owner.
        let slot = CURRENT.lock();
        if slot
            .as_ref()
            .is_some_and(|p| std::ptr::eq(p.as_ref(), self))
        {
            (self.publish)(&mut || {
                eprintln!("Panel frost failed, using opaque surface: {error}");
                if let Some(report) = self.on_failure.lock().take() {
                    report();
                }
            });
        }
    }
}

impl Frame {
    pub fn failed(&self, error: &anyhow::Error) {
        self.panel.failed(error);
    }

    pub fn begin(renderer: &crate::D3D11Renderer, scene: &Scene) -> Option<Self> {
        let panel = current()?;
        let range = panel
            .region(scene, (renderer.width, renderer.height))
            .ok()??;
        Self::prepare(renderer, scene, panel.clone(), range)
            .inspect_err(|error| panel.failed(error))
            .ok()
    }

    fn prepare(
        renderer: &crate::D3D11Renderer,
        scene: &Scene,
        panel: Arc<Request>,
        range: Range<usize>,
    ) -> Result<Self> {
        let scrim = range.start - 1;
        let source = renderer
            .atlas
            .take_uploads()
            .and_then(|uploads| Source::identify(scene, scrim, &uploads));
        let resources = renderer.resources.as_ref().context("frost resources")?;
        let target = resources.render_target.clone().context("frost target")?;
        let context = &renderer
            .devices
            .as_ref()
            .context("frost device")?
            .device_context;
        // Draw in painter's order, like a clipped group. An opaque prepass
        // would put the editor wells in the source before reaching the scrim.
        let mut globals = crate::fast::frame::scene_globals(&resources.viewport, true);
        globals._pad = [range.end as u32, range.start as u32];
        crate::fast::globals::write_globals(&renderer.globals, context, &[globals])?;
        // SAFETY: retain the existing target and detach only its depth buffer.
        unsafe {
            context.OMSetRenderTargets(
                Some(std::slice::from_ref(&resources.render_target_view)),
                None,
            )
        };
        Ok(Self {
            panel,
            scrim,
            target,
            source,
            bounds: scene.quads[range.start].bounds,
        })
    }

    pub fn bind(&mut self, device: &ID3D11Device, context: &ID3D11DeviceContext) -> Result<()> {
        let Some(panel) = current().filter(|p| Arc::ptr_eq(p, &self.panel)) else {
            return Ok(());
        };
        let cached = panel
            .cache
            .lock()
            .take()
            .filter(|c| &c.device == device && Some(&c.source) == self.source.as_ref());
        let view = match cached {
            Some(c) => c.view,
            None => sample(device, context, &self.target, self.bounds)?,
        };
        let mut prepared = self.source.take().map(|source| Cache {
            source,
            device: device.clone(),
            view: view.clone(),
        });
        // Hold the reservation through publication. All GPU rendering and
        // allocation completed outside the authorization critical section.
        let slot = CURRENT.lock();
        if slot.as_ref().is_some_and(|p| Arc::ptr_eq(p, &panel)) {
            let mut cache = panel.cache.lock();
            let resources = [Some(view)];
            (panel.publish)(&mut || {
                *cache = prepared.take();
                // SAFETY: slot 14 is reserved for this pass and unbound on exit.
                unsafe { context.PSSetShaderResources(14, Some(&resources)) };
            });
        }
        Ok(())
    }
}
