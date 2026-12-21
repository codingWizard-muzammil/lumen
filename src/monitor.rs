//! The monitors, numbered left to right, and which of them play the video.

/// One monitor, in X11 screen coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct Monitor {
    /// 1, 2, ... from left to right (top to bottom when they line up).
    pub number: usize,
    /// The connector, such as `eDP-1` or `HDMI-1`.
    pub name: String,
    pub x: i16,
    pub y: i16,
    pub width: u16,
    pub height: u16,
}

impl Monitor {
    pub fn same_place(&self, other: &Monitor) -> bool {
        (self.x, self.y, self.width, self.height) == (other.x, other.y, other.width, other.height)
    }
}

/// Number the monitors left to right. The helper extension numbers them the
/// same way, so its reports and Lumen agree on which monitor is which.
pub fn number(mut monitors: Vec<Monitor>) -> Vec<Monitor> {
    monitors.sort_by_key(|m| (m.x, m.y));
    for (i, m) in monitors.iter_mut().enumerate() {
        m.number = i + 1;
    }
    monitors
}

/// The monitors that play the video: the ones numbered in `wanted`, or all of
/// them if it is empty. If none of the wanted monitors is connected, all of
/// them play, so unplugging a monitor never leaves the video nowhere.
pub fn choose(monitors: &[Monitor], wanted: &[usize]) -> Vec<Monitor> {
    let chosen: Vec<Monitor> = monitors
        .iter()
        .filter(|m| wanted.contains(&m.number))
        .cloned()
        .collect();
    if chosen.is_empty() {
        monitors.to_vec()
    } else {
        chosen
    }
}

/// `all`, or the monitor numbers: `1, 2`.
pub fn list(wanted: &[usize]) -> String {
    if wanted.is_empty() {
        "all".into()
    } else {
        wanted
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(name: &str, x: i16, y: i16) -> Monitor {
        Monitor {
            number: 0,
            name: name.into(),
            x,
            y,
            width: 1920,
            height: 1080,
        }
    }

    fn names(monitors: &[Monitor]) -> Vec<(usize, &str)> {
        monitors
            .iter()
            .map(|m| (m.number, m.name.as_str()))
            .collect()
    }

    #[test]
    fn numbers_left_to_right_then_top_to_bottom() {
        let numbered = number(vec![
            monitor("HDMI-1", 1920, 0),
            monitor("DP-1", 0, 1080),
            monitor("eDP-1", 0, 0),
        ]);
        assert_eq!(names(&numbered), [(1, "eDP-1"), (2, "DP-1"), (3, "HDMI-1")]);
    }

    #[test]
    fn chooses_the_wanted_monitors() {
        let all = number(vec![monitor("eDP-1", 0, 0), monitor("HDMI-1", 1920, 0)]);
        assert_eq!(names(&choose(&all, &[])), [(1, "eDP-1"), (2, "HDMI-1")]);
        assert_eq!(names(&choose(&all, &[2])), [(2, "HDMI-1")]);
        assert_eq!(names(&choose(&all, &[2, 5])), [(2, "HDMI-1")]);
        // Monitor 2 is unplugged: play on what is left.
        assert_eq!(names(&choose(&all[..1], &[2])), [(1, "eDP-1")]);
    }

    #[test]
    fn lists_numbers() {
        assert_eq!(list(&[]), "all");
        assert_eq!(list(&[1, 3]), "1, 3");
    }
}
