use niri_ipc::Event;

#[derive(Clone, Debug, PartialEq)]
pub struct Space {
    pub id: u64,
    pub index: u8,
    pub active: bool,
}

#[derive(Default)]
pub struct Desktop {
    pub spaces: Vec<Space>,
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
                    })
                    .collect();
                self.spaces.sort_by_key(|s| s.index);
            }
            Event::WorkspaceActivated { id, .. } if self.spaces.iter().any(|s| s.id == id) => {
                for s in &mut self.spaces {
                    s.active = s.id == id;
                }
            }
            _ => return false,
        }
        true
    }

    pub fn demo() -> Self {
        Self {
            spaces: (1..=5)
                .map(|index| Space {
                    id: index.into(),
                    index,
                    active: index == 2,
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use niri_ipc::Workspace;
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
                active: true
            }]
        );
    }
}
