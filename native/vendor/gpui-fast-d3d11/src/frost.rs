// PromptHub addition to gpui-fast-d3d11 0.1.24, Apache-2.0.
//! A synchronous, window-thread reservation for one modal backdrop.
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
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

thread_local! {
    static CURRENT: RefCell<Weak<Panel>> = const { RefCell::new(Weak::new()) };
    static NEXT: Cell<u32> = const { Cell::new(0) };
}

/// The application holds the only strong reference between frames.
pub struct Panel {
    scrim: u32,
    sheet: u32,
    cache: RefCell<Option<Cache>>,
    failed: Cell<bool>,
    on_failure: RefCell<Option<Box<dyn FnOnce()>>>,
    authorized: Box<dyn Fn() -> bool>,
}

impl Panel {
    /// Notify the owner once. The renderer never calls the UI runtime directly.
    pub fn on_failure(&self, report: impl FnOnce() + 'static) {
        self.on_failure.replace(Some(Box::new(report)));
    }

    /// A one-shot marker in the low bits of the scrim, in RRGGBBAA order.
    pub fn scrim(&self) -> u32 {
        self.scrim
    }
}

/// Reserve a new generation. Dropping the returned owner releases its GPU data.
pub fn reserve(sheet: u32, authorized: impl Fn() -> bool + 'static) -> Rc<Panel> {
    // Reserve one distinct alpha and vary each color channel within four
    // levels of the usual dim color. The marker carries no security data.
    let n = NEXT.with(|next| {
        let n = (next.get() + 1) % 512;
        next.set(n);
        n
    });
    let scrim = 0x0c223837 + ((n & 7) << 24) + ((n & 56) << 13) + ((n & 448) << 2);
    let panel = Rc::new(Panel {
        scrim,
        sheet,
        cache: RefCell::default(),
        failed: Cell::new(false),
        on_failure: RefCell::default(),
        authorized: Box::new(authorized),
    });
    CURRENT.with_borrow_mut(|weak| *weak = Rc::downgrade(&panel));
    panel
}

fn current() -> Option<Rc<Panel>> {
    let panel = CURRENT.with_borrow(Weak::upgrade)?;
    if (panel.authorized)() {
        Some(panel)
    } else {
        panel.cache.take();
        None
    }
}

/// Whether this window thread currently has an authorized material request.
pub fn requested() -> bool {
    current().is_some_and(|p| !p.failed.get())
}

/// The rounded fill following this generation's full-window scrim. GPUI
/// splits a rounded quad into a masked center and up to four masked strips.
/// Every piece retains the original bounds. Refuse missing or ambiguous
/// candidates instead of sampling an ordinary card or another dialog.
pub fn region(scene: &Scene, size: (u32, u32)) -> Result<Option<Range<usize>>> {
    let Some(panel) = current() else {
        return Ok(None);
    };
    select(&panel, scene, size).inspect_err(failed).map(Some)
}

fn select(panel: &Panel, scene: &Scene, size: (u32, u32)) -> Result<Range<usize>> {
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
    marker: u32,
    target: ID3D11Texture2D,
    source: Option<Source>,
    bounds: Bounds<ScaledPixels>,
}

pub(crate) fn failed(error: &anyhow::Error) {
    if let Some(panel) = current() {
        panel.cache.take();
        if !panel.failed.replace(true) {
            eprintln!("Panel frost failed, using opaque surface: {error}");
            if let Some(report) = panel.on_failure.take() {
                report();
            }
        }
    }
}

impl Frame {
    pub fn begin(renderer: &crate::D3D11Renderer, scene: &Scene) -> Result<Option<Self>> {
        if !requested() {
            return Ok(None);
        }
        let Some(range) = region(scene, (renderer.width, renderer.height))? else {
            return Ok(None);
        };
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
        Ok(Some(Self {
            marker: current().context("frost reservation")?.scrim,
            scrim,
            target,
            source,
            bounds: scene.quads[range.start].bounds,
        }))
    }

    pub fn bind(&mut self, device: &ID3D11Device, context: &ID3D11DeviceContext) -> Result<()> {
        let Some(panel) = current().filter(|p| p.scrim == self.marker) else {
            return Ok(());
        };
        let cached = panel
            .cache
            .take()
            .filter(|c| &c.device == device && Some(&c.source) == self.source.as_ref());
        let view = match cached {
            Some(c) => c.view,
            None => sample(device, context, &self.target, self.bounds)?,
        };
        // No readback or asynchronous publication. Check the live grant
        // again before exposing either a newly generated or a reused view.
        if !(panel.authorized)() {
            return Ok(());
        }
        if let Some(source) = self.source.take() {
            panel.cache.replace(Some(Cache {
                source,
                device: device.clone(),
                view: view.clone(),
            }));
        }
        // SAFETY: slot 14 is reserved for this pass and unbound on exit.
        unsafe { context.PSSetShaderResources(14, Some(&[Some(view)])) };
        Ok(())
    }
}
