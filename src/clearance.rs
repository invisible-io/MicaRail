//! Free space around the horizontal centre of each edge, in logical pixels.
use crate::desktop::Desktop;
use niri_ipc::{Event, WindowLayout};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clearance {
    pub top: u32,
    pub bottom: u32,
    pub covered: bool,
}

#[derive(Default)]
pub struct Tracker {
    tiles: HashMap<u64, (Option<u64>, WindowLayout)>,
    previous: Option<Clearance>,
}

impl Tracker {
    pub fn observe(&mut self, event: &Event) {
        match event {
            Event::WindowsChanged { windows } => {
                self.tiles = windows
                    .iter()
                    .map(|w| (w.id, (w.workspace_id, w.layout.clone())))
                    .collect();
            }
            Event::WindowOpenedOrChanged { window } => {
                self.tiles
                    .insert(window.id, (window.workspace_id, window.layout.clone()));
            }
            Event::WindowClosed { id } => {
                self.tiles.remove(id);
            }
            Event::WindowLayoutsChanged { changes } => {
                for (id, layout) in changes {
                    if let Some(tile) = self.tiles.get_mut(id) {
                        tile.1.clone_from(layout);
                    }
                }
            }
            _ => {}
        }
    }

    pub fn changed(&mut self, desktop: &Desktop, width: u32, height: u32) -> Option<Clearance> {
        let active = desktop.spaces.iter().find(|s| s.active)?.id;
        let mut free = Clearance {
            top: width,
            bottom: width,
            covered: false,
        };
        if !desktop.overview {
            for (space, tile) in self.tiles.values() {
                if *space == Some(active) {
                    free.include(tile, width as f64, height as f64);
                }
            }
        }
        (self.previous.replace(free) != Some(free)).then_some(free)
    }
}

impl Clearance {
    fn include(&mut self, tile: &WindowLayout, width: f64, height: f64) {
        let Some((x, y)) = tile.tile_pos_in_workspace_view else {
            self.top = 0;
            self.bottom = 0;
            return;
        };
        let (w, h) = tile.tile_size;
        if x >= width || x + w <= 0. || y >= height || y + h <= 0. {
            return;
        }
        let span = (2. * (x - width / 2.).max(width / 2. - x - w).max(0.)) as u32;
        if y < 90. {
            self.top = self.top.min(span);
        }
        if y + h > height - 90. {
            self.bottom = self.bottom.min(span);
        }
        self.covered |= x <= 0. && y <= 0. && x + w >= width && y + h >= height;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tracks_edge_intersections_and_workspace_changes() {
        let mut tracker = Tracker::default();
        let mut desktop = Desktop::demo();
        let mut tile = WindowLayout {
            tile_pos_in_workspace_view: Some((700., 550.)),
            tile_size: (300., 250.),
            window_size: (300, 250),
            window_offset_in_tile: (0., 0.),
            pos_in_scrolling_layout: None,
        };
        tracker.tiles.insert(7, (Some(2), tile.clone()));
        let read = |tracker: &mut Tracker, d: &Desktop| tracker.changed(d, 1000, 800);
        assert_eq!(
            read(&mut tracker, &desktop),
            Some(Clearance {
                top: 1000,
                bottom: 400,
                covered: false
            })
        );
        assert_eq!(read(&mut tracker, &desktop), None);
        tile.tile_pos_in_workspace_view = Some((0., 0.));
        tile.tile_size = (1000., 800.);
        tracker.observe(&Event::WindowLayoutsChanged {
            changes: vec![(7, tile)],
        });
        assert!(read(&mut tracker, &desktop).unwrap().covered);
        desktop.apply(
            Event::WorkspaceActivated {
                id: 1,
                focused: true,
            },
            "A",
        );
        assert_eq!(read(&mut tracker, &desktop).unwrap().bottom, 1000);
    }
}
