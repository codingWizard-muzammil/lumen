//! Is the laptop running on battery? Read from `/sys/class/power_supply`.

use std::path::Path;

const POWER_SUPPLY: &str = "/sys/class/power_supply";

pub fn on_battery() -> bool {
    on_battery_in(Path::new(POWER_SUPPLY))
}

/// True when there is a system battery and no charger is plugged in.
/// Desktops (no battery) are never on battery.
fn on_battery_in(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    let (mut battery, mut discharging, mut charger_seen, mut charger_online) =
        (false, false, false, false);
    for entry in entries.flatten() {
        let path = entry.path();
        let read = |name: &str| {
            std::fs::read_to_string(path.join(name))
                .map(|s| s.trim().to_owned())
                .unwrap_or_default()
        };
        if read("type") == "Battery" {
            // Mice, keyboards and headsets report "Device"; skip them.
            if read("scope") == "Device" {
                continue;
            }
            battery = true;
            discharging |= read("status") == "Discharging";
        } else {
            // Mains, USB, USB-C (ucsi-source-psy-*) and so on.
            match read("online").as_str() {
                "1" => (charger_seen, charger_online) = (true, true),
                "0" => charger_seen = true,
                _ => {}
            }
        }
    }
    if !battery {
        false
    } else if charger_seen {
        !charger_online
    } else {
        discharging
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Fake `/sys/class/power_supply` with `list`, check it, then delete it.
    fn on_battery_with(name: &str, list: &[(&str, &[(&str, &str)])]) -> bool {
        let root: PathBuf =
            std::env::temp_dir().join(format!("lumen-power-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (supply, files) in list {
            let dir = root.join(supply);
            std::fs::create_dir_all(&dir).unwrap();
            for (file, value) in *files {
                std::fs::write(dir.join(file), format!("{value}\n")).unwrap();
            }
        }
        let result = on_battery_in(&root);
        std::fs::remove_dir_all(&root).unwrap();
        result
    }

    const BAT: (&str, &[(&str, &str)]) =
        ("BAT0", &[("type", "Battery"), ("status", "Discharging")]);

    #[test]
    fn unplugged_laptop() {
        let usb_c = (
            "ucsi",
            &[("type", "USB"), ("online", "0"), ("scope", "System")][..],
        );
        assert!(on_battery_with(
            "unplugged",
            &[BAT, ("AC", &[("type", "Mains"), ("online", "0")]), usb_c]
        ));
    }

    #[test]
    fn plugged_in_through_usb_c() {
        let usb_c = ("ucsi", &[("type", "USB"), ("online", "1")][..]);
        assert!(!on_battery_with(
            "usb-c",
            &[BAT, ("AC", &[("type", "Mains"), ("online", "0")]), usb_c]
        ));
    }

    #[test]
    fn desktop_with_wireless_mouse() {
        let mouse = (
            "hidpp_battery_0",
            &[
                ("type", "Battery"),
                ("scope", "Device"),
                ("status", "Discharging"),
            ][..],
        );
        assert!(!on_battery_with("desktop", &[mouse]));
    }

    #[test]
    fn no_charger_entry_uses_battery_status() {
        assert!(on_battery_with("status-only", &[BAT]));
        let charging = ("BAT0", &[("type", "Battery"), ("status", "Charging")][..]);
        assert!(!on_battery_with("charging", &[charging]));
    }

    #[test]
    fn no_power_supply_dir() {
        assert!(!on_battery_in(Path::new("/nonexistent/lumen")));
    }
}
