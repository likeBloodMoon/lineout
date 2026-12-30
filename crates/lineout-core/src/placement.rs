//! Where the flyout goes: next to the tray icon, inside the work area, whichever edge the
//! taskbar is on.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Px {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Px {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
}

/// Top-left corner for a `width` x `height` flyout. `anchor` is the tray icon's rectangle
/// when Windows will tell us, `work` is the monitor's area without the taskbar.
pub fn place(anchor: Option<Px>, work: Px, width: i32, height: i32, margin: i32) -> (i32, i32) {
    let max_x = (work.right - margin - width).max(work.left);
    let max_y = (work.bottom - margin - height).max(work.top);
    let min_x = (work.left + margin).min(max_x);
    let min_y = (work.top + margin).min(max_y);
    let (x, y) = match anchor {
        None => (max_x, max_y),
        Some(a) => {
            let cx = (a.left + a.right) / 2;
            let cy = (a.top + a.bottom) / 2;
            if a.top >= work.bottom || a.bottom <= work.top {
                // Taskbar along the bottom or top: centre on the icon horizontally.
                (
                    cx - width / 2,
                    if a.top >= work.bottom { max_y } else { min_y },
                )
            } else if a.left >= work.right || a.right <= work.left {
                (
                    if a.left >= work.right { max_x } else { min_x },
                    cy - height / 2,
                )
            } else {
                // Icon inside the work area (auto-hidden taskbar, overflow panel): sit above it.
                (cx - width / 2, a.top - margin - height)
            }
        }
    };
    (x.clamp(min_x, max_x), y.clamp(min_y, max_y))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Px = Px {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };

    #[test]
    fn no_anchor_goes_bottom_right() {
        assert_eq!(place(None, WORK, 360, 400, 12), (1548, 628));
    }

    #[test]
    fn bottom_taskbar_centres_on_icon_and_stays_inside() {
        let icon = Px {
            left: 1700,
            top: 1048,
            right: 1724,
            bottom: 1072,
        };
        assert_eq!(place(Some(icon), WORK, 360, 400, 12), (1532, 628));
        let far_right = Px {
            left: 1890,
            top: 1048,
            right: 1914,
            bottom: 1072,
        };
        assert_eq!(place(Some(far_right), WORK, 360, 400, 12), (1548, 628));
    }

    #[test]
    fn top_taskbar() {
        let work = Px {
            left: 0,
            top: 40,
            right: 1920,
            bottom: 1080,
        };
        let icon = Px {
            left: 1700,
            top: 8,
            right: 1724,
            bottom: 32,
        };
        assert_eq!(place(Some(icon), work, 360, 400, 12), (1532, 52));
    }

    #[test]
    fn side_taskbars() {
        let work = Px {
            left: 60,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let icon = Px {
            left: 18,
            top: 900,
            right: 42,
            bottom: 924,
        };
        assert_eq!(place(Some(icon), work, 360, 400, 12), (72, 668));
        let work = Px {
            left: 0,
            top: 0,
            right: 1860,
            bottom: 1080,
        };
        let icon = Px {
            left: 1878,
            top: 900,
            right: 1902,
            bottom: 924,
        };
        assert_eq!(place(Some(icon), work, 360, 400, 12), (1488, 668));
    }

    #[test]
    fn second_monitor_with_negative_coordinates() {
        let work = Px {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1040,
        };
        let icon = Px {
            left: -200,
            top: 1048,
            right: -176,
            bottom: 1072,
        };
        let (x, y) = place(Some(icon), work, 360, 400, 12);
        assert!(x >= work.left && x + 360 <= work.right);
        assert_eq!(y, 628);
    }

    #[test]
    fn flyout_larger_than_screen_pins_to_top_left() {
        let work = Px {
            left: 0,
            top: 0,
            right: 300,
            bottom: 200,
        };
        assert_eq!(place(None, work, 360, 400, 12), (0, 0));
    }

    #[test]
    fn always_inside_work_area_when_it_fits() {
        let mut seed = 7u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 8) as i32
        };
        for _ in 0..5000 {
            let left = next() % 4000 - 2000;
            let top = next() % 2000 - 1000;
            let work = Px {
                left,
                top,
                right: left + 800 + next() % 3000,
                bottom: top + 600 + next() % 1500,
            };
            let (w, h) = (360, 100 + next() % 400);
            let ax = left - 100 + next() % (work.width() + 200);
            let ay = top - 100 + next() % (work.height() + 200);
            let anchor = Px {
                left: ax,
                top: ay,
                right: ax + 24,
                bottom: ay + 24,
            };
            let (x, y) = place(Some(anchor), work, w, h, 12);
            assert!(
                x >= work.left && x + w <= work.right,
                "{work:?} {anchor:?} {x}"
            );
            assert!(
                y >= work.top && y + h <= work.bottom,
                "{work:?} {anchor:?} {y}"
            );
        }
    }
}
