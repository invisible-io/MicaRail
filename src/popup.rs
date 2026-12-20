use crate::{
    Result,
    config::{Config, Edge, Widget},
};
use slintlu::{Anchors, ExclusiveZone, KeyboardMode, LayerConfig, Margins, SurfaceRole};

pub fn place(window: &slint::Window, c: &Config, origin: Widget, namespace: &str) -> Result<()> {
    let output = slintlu::outputs()
        .into_iter()
        .find(|o| c.output.as_ref().is_none_or(|name| name == &o.name))
        .ok_or("Output unavailable")?;
    let top = c.edge == Edge::Top;
    let space = c.margin + c.height + 8;
    slintlu::window_for(window)
        .ok_or("Popup requires SlintLu")?
        .set_role(SurfaceRole::Layer(LayerConfig {
            namespace: namespace.into(),
            output: Some(output.id),
            anchors: Anchors {
                top,
                bottom: !top,
                left: !c.compact && c.left.contains(&origin),
                right: !c.compact && c.right.contains(&origin),
            },
            margins: Margins {
                left: c.margin,
                right: c.margin,
                top: if top { space } else { 0 },
                bottom: if top { 0 } else { space },
            },
            exclusive_zone: ExclusiveZone::Normal,
            keyboard: KeyboardMode::None,
            ..Default::default()
        }));
    Ok(())
}

/// Only user-opened, dismissible sheets need keyboard input. The bar remains non-interactive.
pub fn flyout(
    window: &slint::Window,
    guide: crate::PlacementGuide<'_>,
    c: &Config,
    origin: Widget,
    namespace: &str,
) -> Result<()> {
    let output = slintlu::outputs()
        .into_iter()
        .find(|o| c.output.as_ref().is_none_or(|name| name == &o.name))
        .ok_or("Output unavailable")?;
    guide.set_bottom(c.edge == Edge::Bottom);
    guide.set_margin(c.margin as f32);
    guide.set_offset((c.margin + c.height + 8) as f32);
    guide.set_side(if !c.compact && c.left.contains(&origin) {
        -1
    } else if !c.compact && c.right.contains(&origin) {
        1
    } else {
        0
    });
    slintlu::window_for(window)
        .ok_or("Flyout requires SlintLu")?
        .set_role(SurfaceRole::Layer(LayerConfig {
            namespace: namespace.into(),
            output: Some(output.id),
            anchors: Anchors::ALL,
            exclusive_zone: ExclusiveZone::Normal,
            keyboard: if namespace == "micarail-dismiss" {
                KeyboardMode::None
            } else {
                KeyboardMode::OnDemand
            },
            layer: slintlu::Layer::Overlay,
            ..Default::default()
        }));
    Ok(())
}

#[cfg(test)]
pub(crate) fn test_window() -> std::rc::Rc<slint::platform::software_renderer::MinimalSoftwareWindow>
{
    use slint::{
        PlatformError,
        platform::{
            Platform, WindowAdapter,
            software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
        },
    };
    use std::rc::Rc;
    struct Offscreen(Rc<MinimalSoftwareWindow>);
    impl Platform for Offscreen {
        fn create_window_adapter(
            &self,
        ) -> std::result::Result<Rc<dyn WindowAdapter>, PlatformError> {
            Ok(self.0.clone())
        }
    }
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(window.clone()))).unwrap();
    window
}

pub fn picker(window: &slint::Window, c: &Config, origin: Widget, namespace: &str) -> Result<bool> {
    place(window, c, origin, namespace)?;
    let adapter = slintlu::window_for(window).ok_or("Picker requires SlintLu")?;
    let SurfaceRole::Layer(mut layer) = adapter.role() else {
        return Err("Missing picker layer".into());
    };
    let wide = slintlu::outputs()
        .iter()
        .any(|o| Some(o.id) == layer.output && o.width >= 590 + 2 * c.margin);
    layer.layer = slintlu::Layer::Overlay;
    layer.keyboard = KeyboardMode::OnDemand;
    adapter.set_role(SurfaceRole::Layer(layer));
    Ok(wide)
}
