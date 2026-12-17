use std::collections::HashMap;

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
    active_windows: HashMap<u64, u64>,
    windows: HashMap<u64, (Option<u64>, Option<String>)>,
}

impl Desktop {
    pub fn apply(&mut self, event: Event, output: &str) -> bool {
        match event {
            Event::WorkspacesChanged { workspaces } => {
                self.active_windows = workspaces
                    .iter()
                    .filter_map(|w| w.active_window_id.map(|id| (w.id, id)))
                    .collect();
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
                if self.spaces.iter().any(|s| s.id == id && s.active) {
                    return false;
                }
                for s in &mut self.spaces {
                    s.active = s.id == id;
                }
            }
            Event::WorkspaceActiveWindowChanged {
                workspace_id,
                active_window_id,
            } => {
                let old_app = self.app_id(workspace_id).map(str::to_owned);
                let old_occupied = self
                    .spaces
                    .iter()
                    .find(|s| s.id == workspace_id)
                    .map(|s| s.occupied);
                match active_window_id {
                    Some(id) => {
                        self.active_windows.insert(workspace_id, id);
                    }
                    None => {
                        self.active_windows.remove(&workspace_id);
                    }
                }
                if let Some(space) = self.spaces.iter_mut().find(|s| s.id == workspace_id) {
                    space.occupied = active_window_id.is_some();
                    return old_occupied != Some(space.occupied)
                        || old_app.as_deref() != self.app_id(workspace_id);
                }
                return false;
            }
            Event::WindowsChanged { windows } => {
                let before: Vec<_> = self
                    .spaces
                    .iter()
                    .map(|s| self.app_id(s.id).map(str::to_owned))
                    .collect();
                self.windows = windows
                    .into_iter()
                    .map(|w| (w.id, (w.workspace_id, w.app_id)))
                    .collect();
                return before
                    != self
                        .spaces
                        .iter()
                        .map(|s| self.app_id(s.id).map(str::to_owned))
                        .collect::<Vec<_>>();
            }
            Event::WindowOpenedOrChanged { window } => {
                let next = (window.workspace_id, window.app_id);
                if self.windows.get(&window.id) == Some(&next) {
                    return false;
                }
                let old = self.windows.insert(window.id, next);
                return self.spaces.iter().any(|space| {
                    let previous = old
                        .as_ref()
                        .filter(|(ws, _)| *ws == Some(space.id))
                        .and_then(|(_, app)| app.as_deref())
                        .filter(|app| !app.is_empty());
                    self.active_windows.get(&space.id) == Some(&window.id)
                        && previous != self.app_id(space.id)
                });
            }
            Event::WindowClosed { id } => {
                let visible = self.spaces.iter().any(|s| {
                    self.active_windows.get(&s.id) == Some(&id) && self.app_id(s.id).is_some()
                });
                self.windows.remove(&id);
                return visible;
            }
            Event::WorkspaceUrgencyChanged { id, urgent } => {
                let Some(space) = self.spaces.iter_mut().find(|s| s.id == id) else {
                    return false;
                };
                if space.urgent == urgent {
                    return false;
                }
                space.urgent = urgent;
            }
            Event::KeyboardLayoutsChanged { keyboard_layouts } => {
                if self.layouts.as_ref() == Some(&keyboard_layouts) {
                    return false;
                }
                self.layouts = Some(keyboard_layouts)
            }
            Event::KeyboardLayoutSwitched { idx } => {
                let Some(layouts) = &mut self.layouts else {
                    return false;
                };
                if idx as usize >= layouts.names.len() {
                    return false;
                }
                if layouts.current_idx == idx {
                    return false;
                }
                layouts.current_idx = idx;
            }
            Event::OverviewOpenedOrClosed { is_open } => {
                if self.overview == is_open {
                    return false;
                }
                self.overview = is_open;
            }
            _ => return false,
        }
        true
    }

    // Send only the active application on each visible workspace to the UI thread.
    pub fn visible_snapshot(&self) -> Self {
        let mut snapshot = Self {
            spaces: self.spaces.clone(),
            layouts: self.layouts.clone(),
            overview: self.overview,
            ..Self::default()
        };
        for space in &self.spaces {
            if let Some(&id) = self.active_windows.get(&space.id)
                && let Some(app) = self.app_id(space.id)
            {
                snapshot.active_windows.insert(space.id, id);
                snapshot
                    .windows
                    .insert(id, (Some(space.id), Some(app.to_owned())));
            }
        }
        snapshot
    }

    pub fn app_id(&self, workspace_id: u64) -> Option<&str> {
        let id = self.active_windows.get(&workspace_id)?;
        let (window_workspace, app_id) = self.windows.get(id)?;
        if *window_workspace != Some(workspace_id) {
            return None;
        }
        app_id.as_deref().filter(|id| !id.is_empty())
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
            active_windows: HashMap::new(),
            windows: HashMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use niri_ipc::Workspace;
    fn window(id: u64, workspace_id: u64, app: &str, title: &str) -> niri_ipc::Window {
        niri_ipc::Window {
            id,
            title: Some(title.into()),
            app_id: Some(app.into()),
            pid: None,
            workspace_id: Some(workspace_id),
            is_focused: false,
            is_floating: false,
            is_urgent: false,
            focus_timestamp: None,
            layout: niri_ipc::WindowLayout {
                pos_in_scrolling_layout: None,
                tile_size: (0.0, 0.0),
                window_size: (0, 0),
                tile_pos_in_workspace_view: None,
                window_offset_in_tile: (0.0, 0.0),
            },
        }
    }

    #[test]
    fn active_window_identity_tracks_events_without_title_updates() {
        let mut d = Desktop::demo();
        assert!(!d.apply(
            Event::WindowsChanged {
                windows: vec![window(11, 1, "foot", "one")]
            },
            "A"
        ));
        assert!(d.apply(
            Event::WorkspaceActiveWindowChanged {
                workspace_id: 1,
                active_window_id: Some(11)
            },
            "A"
        ));
        assert_eq!(d.app_id(1), Some("foot"));
        d.windows.insert(42, (Some(1), Some("hidden".into())));
        let snapshot = d.visible_snapshot();
        assert_eq!(snapshot.app_id(1), Some("foot"));
        assert!(!snapshot.windows.contains_key(&42));
        assert!(!d.apply(
            Event::WindowOpenedOrChanged {
                window: window(11, 1, "foot", "changed")
            },
            "A"
        ));
        assert!(d.apply(
            Event::WindowOpenedOrChanged {
                window: window(11, 1, "firefox", "changed")
            },
            "A"
        ));
        assert_eq!(d.app_id(1), Some("firefox"));
        assert!(d.apply(
            Event::WindowOpenedOrChanged {
                window: window(11, 2, "firefox", "changed")
            },
            "A"
        ));
        assert_eq!(d.app_id(1), None);
        assert!(!d.apply(Event::WindowClosed { id: 11 }, "A"));
        assert!(!d.apply(Event::WindowClosed { id: 11 }, "A"));
    }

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
