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
