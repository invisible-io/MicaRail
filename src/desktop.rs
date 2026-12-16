use niri_ipc::{Event, KeyboardLayouts};

#[derive(Clone, Debug, PartialEq)]
pub struct Space {
    pub id: u64,
    pub index: u8,
    pub active: bool,
    pub name: Option<String>,
    pub occupied: bool,
    pub urgent: bool,
}

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Desktop {
    pub spaces: Vec<Space>,
    pub layouts: Option<KeyboardLayouts>,
    pub overview: bool,
}

impl Desktop {
    pub fn apply(&mut self, event: Event, output: &str) -> bool {
        match event {
            Event::WorkspacesChanged { workspaces } => {
                self.spaces = workspaces
                    .into_iter()
                    .filter(|w| w.output.as_deref() == Some(output))
                    .map(|w| Space {
                        id: w.id,
                        index: w.idx,
                        active: w.is_active,
                        name: w.name,
                        occupied: w.active_window_id.is_some(),
                        urgent: w.is_urgent,
                    })
                    .collect();
                self.spaces.sort_by_key(|s| s.index);
            }
            Event::WorkspaceActivated { id, .. } if self.spaces.iter().any(|s| s.id == id) => {
                for s in &mut self.spaces {
                    s.active = s.id == id;
                }
            }
            Event::WorkspaceActiveWindowChanged {
                workspace_id,
                active_window_id,
            } => {
                let Some(space) = self.spaces.iter_mut().find(|s| s.id == workspace_id) else {
                    return false;
                };
                if space.occupied == active_window_id.is_some() {
                    return false;
                }
                space.occupied = active_window_id.is_some();
            }
            Event::WorkspaceUrgencyChanged { id, urgent } => {
                let Some(space) = self.spaces.iter_mut().find(|s| s.id == id) else {
                    return false;
                };
                space.urgent = urgent;
            }
            Event::KeyboardLayoutsChanged { keyboard_layouts } => {
                self.layouts = Some(keyboard_layouts)
            }
            Event::KeyboardLayoutSwitched { idx } => {
                let Some(layouts) = &mut self.layouts else {
                    return false;
                };
                if idx as usize >= layouts.names.len() {
                    return false;
                }
                layouts.current_idx = idx;
            }
            Event::OverviewOpenedOrClosed { is_open } => self.overview = is_open,
            _ => return false,
        }
        true
    }

    pub fn layout_label(&self) -> String {
        self.layouts
            .as_ref()
            .and_then(|l| l.names.get(l.current_idx as usize))
            .map(|name| name.chars().take(2).collect::<String>().to_uppercase())
            .unwrap_or_else(|| "–".into())
    }

    pub fn demo() -> Self {
        Self {
            spaces: (1..=5)
                .map(|index| Space {
                    id: index.into(),
                    index,
                    active: index == 2,
                    name: match index {
                        1 => Some("Code".into()),
                        2 => Some("Web".into()),
                        _ => None,
                    },
                    occupied: index < 5,
                    urgent: index == 4,
                })
                .collect(),
            layouts: Some(KeyboardLayouts {
                names: vec!["English".into(), "Russian".into()],
                current_idx: 0,
            }),
            overview: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use niri_ipc::Workspace;
    #[test]
    fn layout_overview_and_workspace_details() {
        let mut d = Desktop::demo();
        assert_eq!(d.layout_label(), "EN");
        assert!(d.apply(Event::KeyboardLayoutSwitched { idx: 1 }, "A"));
        assert!(!d.apply(Event::KeyboardLayoutSwitched { idx: 8 }, "A"));
        assert_eq!(d.layout_label(), "RU");
        d.apply(Event::OverviewOpenedOrClosed { is_open: true }, "A");
        d.apply(
            Event::WorkspaceUrgencyChanged {
                id: 1,
                urgent: true,
            },
            "A",
        );
        d.apply(
            Event::WorkspaceActiveWindowChanged {
                workspace_id: 1,
                active_window_id: None,
            },
            "A",
        );
        assert!(d.overview && d.spaces[0].urgent && !d.spaces[0].occupied);
    }
    #[test]
    fn snapshot_activation_and_reorder() {
        let w = |id, idx, output: &str| Workspace {
            id,
            idx,
            output: Some(output.into()),
            name: None,
            is_urgent: false,
            is_active: idx == 1,
            is_focused: false,
            active_window_id: None,
        };
        let mut d = Desktop::default();
        d.apply(
            Event::WorkspacesChanged {
                workspaces: vec![w(42, 2, "A"), w(3, 1, "B"), w(19, 1, "A")],
            },
            "A",
        );
        assert_eq!(d.spaces[0].id, 19);
        assert!(d.apply(
            Event::WorkspaceActivated {
                id: 42,
                focused: true
            },
            "A"
        ));
        assert!(!d.apply(
            Event::WorkspaceActivated {
                id: 3,
                focused: true
            },
            "A"
        ));
        assert!(!d.spaces[0].active && d.spaces[1].active);
        d.apply(
            Event::WorkspacesChanged {
                workspaces: vec![w(42, 1, "A")],
            },
            "A",
        );
        assert_eq!(
            d.spaces,
            [Space {
                id: 42,
                index: 1,
                active: true,
                name: None,
                occupied: false,
                urgent: false,
            }]
        );
    }
}
