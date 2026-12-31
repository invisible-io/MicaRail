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
    // Compositor keyboard focus is global; active windows are local to workspaces.
    pub focused_window: Option<u64>,
    active_windows: HashMap<u64, u64>,
    urgent: std::collections::HashSet<u64>,
    pub titles: std::collections::BTreeMap<u64, String>,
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
                let old_window = self.active_windows.get(&workspace_id).copied();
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
                    return old_occupied != Some(space.occupied) || old_window != active_window_id;
                }
                return false;
            }
            Event::WindowsChanged { windows } => {
                let focused = windows.iter().find(|w| w.is_focused).map(|w| w.id);
                let urgent = windows
                    .iter()
                    .filter(|w| w.is_urgent)
                    .map(|w| w.id)
                    .collect();
                let next = windows
                    .into_iter()
                    .map(|w| (w.id, (w.workspace_id, w.app_id)))
                    .collect();
                if self.windows == next && self.urgent == urgent && self.focused_window == focused {
                    return false;
                }
                self.windows = next;
                self.urgent = urgent;
                self.focused_window = focused;
            }
            Event::WindowFocusChanged { id } => {
                if self.focused_window == id {
                    return false;
                }
                self.focused_window = id;
            }
            Event::WindowUrgencyChanged { id, urgent } => {
                return self.set_urgent(id, urgent);
            }
            Event::WindowOpenedOrChanged { window } => {
                let focused = self.focused_window;
                if window.is_focused {
                    self.focused_window = Some(window.id);
                } else if focused == Some(window.id) {
                    self.focused_window = None;
                }
                let focus_changed = focused != self.focused_window;
                let changed = self.set_urgent(window.id, window.is_urgent);
                let next = (window.workspace_id, window.app_id);
                if !changed && self.windows.get(&window.id) == Some(&next) {
                    return focus_changed;
                }
                let old = self.windows.insert(window.id, next);
                return focus_changed
                    || self.spaces.iter().any(|space| {
                        Some(space.id) == window.workspace_id
                            || old.as_ref().is_some_and(|(ws, _)| *ws == Some(space.id))
                    });
            }
            Event::WindowClosed { id } => {
                self.urgent.remove(&id);
                let focus_changed = self.focused_window == Some(id);
                if focus_changed {
                    self.focused_window = None;
                }
                let visible = self
                    .windows
                    .remove(&id)
                    .is_some_and(|(ws, _)| self.spaces.iter().any(|s| Some(s.id) == ws));
                return focus_changed || visible;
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

    // Retain display titles only when the Dock subscribes to window changes.
    pub fn track_titles(&mut self, event: &Event) -> bool {
        let title = |w: &niri_ipc::Window| {
            w.title
                .as_deref()
                .unwrap_or_default()
                .chars()
                .filter(|c| !c.is_control())
                .take(256)
                .collect::<String>()
        };
        match event {
            Event::WindowsChanged { windows } => {
                let next = windows.iter().map(|w| (w.id, title(w))).collect();
                if self.titles == next {
                    return false;
                }
                self.titles = next;
                true
            }
            Event::WindowOpenedOrChanged { window } => {
                let text = title(window);
                if self.titles.get(&window.id) == Some(&text) {
                    return false;
                }
                self.titles.insert(window.id, text);
                true
            }
            Event::WindowClosed { id } => self.titles.remove(id).is_some(),
            _ => false,
        }
    }

    // Only send windows on the selected output.
    pub fn visible_snapshot(&self) -> Self {
        let visible = |id| self.spaces.iter().any(|s| s.id == id);
        Self {
            spaces: self.spaces.clone(),
            titles: self
                .titles
                .iter()
                .filter(|(id, _)| {
                    self.windows
                        .get(id)
                        .is_some_and(|(ws, _)| ws.is_some_and(visible))
                })
                .map(|(id, title)| (*id, title.clone()))
                .collect(),
            urgent: self
                .urgent
                .iter()
                .copied()
                .filter(|id| {
                    self.windows
                        .get(id)
                        .is_some_and(|(ws, _)| ws.is_some_and(visible))
                })
                .collect(),
            layouts: self.layouts.clone(),
            overview: self.overview,
            focused_window: self.focused_window.filter(|id| {
                self.windows
                    .get(id)
                    .is_some_and(|(ws, _)| ws.is_some_and(visible))
            }),
            active_windows: self
                .active_windows
                .iter()
                .filter(|(ws, _)| visible(**ws))
                .map(|(&ws, &id)| (ws, id))
                .collect(),
            windows: self
                .windows
                .iter()
                .filter(|(_, (ws, _))| ws.is_some_and(visible))
                .map(|(&id, entry)| (id, entry.clone()))
                .collect(),
        }
    }

    pub fn urgent(&self, id: u64) -> bool {
        self.urgent.contains(&id)
    }
    fn set_urgent(&mut self, id: u64, urgent: bool) -> bool {
        if urgent {
            self.urgent.insert(id)
        } else {
            self.urgent.remove(&id)
        }
    }

    pub fn targets(&self, workspace: u64) -> Vec<(u64, &str, bool)> {
        let mut items: Vec<_> = self
            .windows
            .iter()
            .filter(|(_, (ws, _))| *ws == Some(workspace))
            .map(|(&id, (_, app))| {
                (
                    id,
                    app.as_deref().filter(|s| !s.is_empty()).unwrap_or("Window"),
                    self.active_windows.get(&workspace) == Some(&id),
                )
            })
            .collect();
        items.sort_unstable_by_key(|item| item.0);
        items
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
            focused_window: None,
            active_windows: HashMap::new(),
            urgent: Default::default(),
            titles: Default::default(),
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
        assert!(d.apply(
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
        assert!(d.apply(
            Event::WindowUrgencyChanged {
                id: 11,
                urgent: true
            },
            "A"
        ));
        assert!(d.visible_snapshot().urgent(11));
        assert!(d.apply(
            Event::WindowUrgencyChanged {
                id: 11,
                urgent: false
            },
            "A"
        ));
        d.windows.insert(42, (Some(1), Some("hidden".into())));
        let snapshot = d.visible_snapshot();
        assert_eq!(snapshot.app_id(1), Some("foot"));
        assert_eq!(
            snapshot.targets(1),
            [(11, "foot", true), (42, "hidden", false)]
        );
        assert!(d.apply(
            Event::WorkspaceActiveWindowChanged {
                workspace_id: 1,
                active_window_id: Some(42)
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
        assert!(d.apply(Event::WindowClosed { id: 11 }, "A"));
        assert!(!d.apply(Event::WindowClosed { id: 11 }, "A"));
    }

    #[test]
    fn focused_window_is_global_and_not_the_local_active_window() {
        let mut d = Desktop::demo();
        let mut local = window(11, 2, "foot", "local");
        local.is_focused = true;
        d.apply(
            Event::WindowsChanged {
                windows: vec![local, window(12, 99, "foot", "elsewhere")],
            },
            "A",
        );
        d.apply(
            Event::WorkspaceActiveWindowChanged {
                workspace_id: 2,
                active_window_id: Some(11),
            },
            "A",
        );
        assert_eq!(d.visible_snapshot().focused_window, Some(11));
        assert!(d.apply(Event::WindowFocusChanged { id: Some(12) }, "A"));
        assert_eq!(d.visible_snapshot().focused_window, None);
        assert_eq!(d.targets(2), [(11, "foot", true)]);
        assert!(d.apply(Event::WindowFocusChanged { id: Some(11) }, "A"));
        assert_eq!(d.visible_snapshot().focused_window, Some(11));
        d.apply(Event::WindowClosed { id: 11 }, "A");
        assert_eq!(d.visible_snapshot().focused_window, None);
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
