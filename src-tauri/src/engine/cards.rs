use crate::engine::models::DriveInfo;
use crate::engine::platform;

pub fn poll_cards() -> Vec<DriveInfo> {
    retain_cards(platform::list_removable_drives())
}

fn retain_cards(drives: impl IntoIterator<Item = DriveInfo>) -> Vec<DriveInfo> {
    drives.into_iter().filter(|drive| drive.removable && !drive.network).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive(name: &str, removable: bool, network: bool) -> DriveInfo {
        DriveInfo {
            path: name.into(),
            label: name.into(),
            serial: String::new(),
            removable,
            network,
            free: None,
            total: None,
        }
    }

    #[test]
    fn poll_cards_keeps_only_removable_non_network_drives() {
        let kept = retain_cards([
            drive("card", true, false),
            drive("fixed", false, false),
            drive("share", false, true),
            drive("both", true, true),
        ]);
        let paths: Vec<_> = kept.into_iter().map(|drive| drive.path).collect();
        assert_eq!(paths, vec!["card"]);
    }
}
