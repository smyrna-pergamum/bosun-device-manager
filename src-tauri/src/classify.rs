//! Device class tables shared by all platforms: PCI class codes, USB class codes,
//! Windows setup-class names and Windows Configuration Manager problem codes.
//!
//! Everything here is written from the public PCI-SIG / USB-IF class code lists and
//! Microsoft's documented CM_PROB_* values. No code was taken from other device managers.

/// (class label, UI icon kind)
pub type ClassInfo = (&'static str, &'static str);

/// Maps a 24-bit PCI class code (`0xCCSSPP`) to a device class.
pub fn pci_class(code: u32) -> ClassInfo {
    let base = (code >> 16) & 0xff;
    let sub = (code >> 8) & 0xff;
    match (base, sub) {
        (0x01, 0x08) => ("Storage controllers", "storage"),
        (0x01, 0x06) => ("IDE ATA/ATAPI controllers", "storage"),
        (0x01, _) => ("Storage controllers", "storage"),
        (0x02, _) => ("Network adapters", "net"),
        (0x03, _) => ("Display adapters", "display"),
        (0x04, 0x03) => ("Sound, video and game controllers", "audio"),
        (0x04, _) => ("Sound, video and game controllers", "audio"),
        (0x05, _) => ("Memory controllers", "memory"),
        (0x06, _) => ("System devices", "bridge"),
        (0x07, _) => ("Ports (COM & LPT)", "serial"),
        (0x08, _) => ("System devices", "system"),
        (0x09, _) => ("Human Interface Devices", "hid"),
        (0x0b, _) => ("Processors", "cpu"),
        (0x0c, 0x03) => ("Universal Serial Bus controllers", "usb"),
        (0x0c, 0x05) => ("System devices", "system"),
        (0x0c, 0x0a) => ("Universal Serial Bus controllers", "usb"),
        (0x0c, _) => ("System devices", "system"),
        (0x0d, 0x11) => ("Bluetooth", "bluetooth"),
        (0x0d, _) => ("Network adapters", "net"),
        (0x10, _) => ("Security devices", "security"),
        (0x11, _) => ("Sensors", "sensor"),
        (0x12, _) => ("Processing accelerators", "cpu"),
        _ => ("Other devices", "unknown"),
    }
}

/// Maps a USB device or interface class byte to a device class.
pub fn usb_class(class: u8) -> ClassInfo {
    match class {
        0x01 => ("Audio inputs and outputs", "audio"),
        0x02 | 0x0a => ("Network adapters", "net"),
        0x03 => ("Human Interface Devices", "hid"),
        0x05 => ("Human Interface Devices", "hid"),
        0x06 => ("Imaging devices", "camera"),
        0x07 => ("Print queues", "printer"),
        0x08 => ("Disk drives", "disk"),
        0x09 => ("Universal Serial Bus controllers", "usb"),
        0x0b => ("Smart card readers", "security"),
        0x0d => ("Security devices", "security"),
        0x0e => ("Cameras", "camera"),
        0x0f => ("Health devices", "sensor"),
        0x10 => ("Sound, video and game controllers", "audio"),
        0x11 => ("Universal Serial Bus devices", "usb"),
        0xdc => ("Universal Serial Bus devices", "usb"),
        0xe0 => ("Bluetooth", "bluetooth"),
        0xef => ("Universal Serial Bus devices", "usb"),
        0xfe => ("Universal Serial Bus devices", "usb"),
        _ => ("Universal Serial Bus devices", "usb"),
    }
}

/// Icon kind for a Windows setup class name (the `Class` value, e.g. "Display", "Net").
pub fn windows_kind(class: &str) -> &'static str {
    match class.to_ascii_lowercase().as_str() {
        "computer" => "computer",
        "display" => "display",
        "net" | "netservice" | "nettrans" | "netclient" => "net",
        "hdc" | "scsiadapter" | "storagecontroller" | "storagecontrollers" => "storage",
        "diskdrive" | "cdrom" | "floppydisk" | "volume" | "wpd" | "volumesnapshot" => "disk",
        "usb" | "usbdevice" => "usb",
        "hidclass" => "hid",
        "mouse" => "mouse",
        "keyboard" => "keyboard",
        "media" | "audioendpoint" | "audioprocessingobject" => "audio",
        "bluetooth" | "bthledevice" => "bluetooth",
        "camera" | "image" => "camera",
        "battery" => "battery",
        "processor" => "cpu",
        "monitor" => "monitor",
        "printer" | "printqueue" => "printer",
        "firmware" => "firmware",
        "sensor" | "biometric" => "sensor",
        "ports" | "multiportserial" | "modem" => "serial",
        "securitydevices" | "smartcardreader" | "smartcard" => "security",
        "softwaredevice" | "softwarecomponent" | "legacydriver" => "software",
        "system" => "system",
        "memorytechnologydriver" | "memory" => "memory",
        "" => "unknown",
        _ => "system",
    }
}

/// Plural, human-readable label for Windows setup classes that SetupAPI could not describe.
pub fn windows_class_label(class: &str) -> String {
    let l = match class.to_ascii_lowercase().as_str() {
        "display" => "Display adapters",
        "net" => "Network adapters",
        "hdc" => "IDE ATA/ATAPI controllers",
        "scsiadapter" => "Storage controllers",
        "diskdrive" => "Disk drives",
        "usb" => "Universal Serial Bus controllers",
        "hidclass" => "Human Interface Devices",
        "mouse" => "Mice and other pointing devices",
        "keyboard" => "Keyboards",
        "media" => "Sound, video and game controllers",
        "audioendpoint" => "Audio inputs and outputs",
        "bluetooth" => "Bluetooth",
        "camera" => "Cameras",
        "processor" => "Processors",
        "monitor" => "Monitors",
        "system" => "System devices",
        "softwaredevice" => "Software devices",
        "softwarecomponent" => "Software components",
        "" => "Other devices",
        _ => return class.to_string(),
    };
    l.to_string()
}

/// Windows Configuration Manager problem codes (CM_PROB_*), with the text Windows shows
/// and a short suggested remedy. Source: Microsoft Learn, "Device Manager error messages".
pub fn problem(code: u32) -> (&'static str, &'static str) {
    match code {
        1 => ("This device is not configured correctly. (Code 1)", "Update the driver for this device."),
        3 => ("The driver for this device might be corrupted, or the system may be low on memory. (Code 3)", "Close some applications or reinstall the driver."),
        9 => ("Windows cannot identify this hardware because it does not have a valid hardware identification number. (Code 9)", "Contact the hardware manufacturer."),
        10 => ("This device cannot start. (Code 10)", "Update the driver; check the device's event log for the failure reason."),
        12 => ("This device cannot find enough free resources that it can use. (Code 12)", "Disable a conflicting device or change resource settings in firmware."),
        14 => ("This device cannot work properly until you restart your computer. (Code 14)", "Restart the computer."),
        16 => ("Windows cannot identify all the resources this device uses. (Code 16)", "Assign resources manually or update the driver."),
        18 => ("Reinstall the drivers for this device. (Code 18)", "Uninstall and reinstall the driver, or run Update driver."),
        19 => ("Windows cannot start this hardware device because its configuration information in the registry is incomplete or damaged. (Code 19)", "Uninstall the device and scan for hardware changes."),
        21 => ("Windows is removing this device. (Code 21)", "Wait a few seconds, then refresh. Restart if it persists."),
        22 => ("This device is disabled. (Code 22)", "Enable the device."),
        24 => ("This device is not present, is not working properly, or does not have all its drivers installed. (Code 24)", "Check the connection and update the driver."),
        28 => ("The drivers for this device are not installed. (Code 28)", "Install a driver: Windows Update, the vendor's site, or search by hardware ID."),
        29 => ("This device is disabled because the firmware of the device did not give it the required resources. (Code 29)", "Enable the device in the BIOS / UEFI setup."),
        31 => ("This device is not working properly because Windows cannot load the drivers required for this device. (Code 31)", "Update or reinstall the driver."),
        32 => ("A driver (service) for this device has been disabled. (Code 32)", "Set the driver service's start type back to its default."),
        33 => ("Windows cannot determine which resources are required for this device. (Code 33)", "The hardware may be faulty; contact the vendor."),
        34 => ("Windows cannot determine the settings for this device. (Code 34)", "Configure the device manually using its documentation."),
        35 => ("Your computer's system firmware does not include enough information to properly configure and use this device. (Code 35)", "Update the BIOS / UEFI firmware."),
        36 => ("This device is requesting a PCI interrupt but is configured for an ISA interrupt. (Code 36)", "Change the IRQ reservation in firmware setup."),
        37 => ("Windows cannot initialize the device driver for this hardware. (Code 37)", "Reinstall the driver."),
        38 => ("Windows cannot load the device driver because a previous instance is still in memory. (Code 38)", "Restart the computer."),
        39 => ("Windows cannot load the device driver for this hardware. The driver may be corrupted or missing. (Code 39)", "Reinstall the driver."),
        40 => ("Windows cannot access this hardware because its service key information in the registry is missing or recorded incorrectly. (Code 40)", "Reinstall the driver."),
        41 => ("Windows successfully loaded the device driver but cannot find the hardware device. (Code 41)", "Scan for hardware changes or reinstall the driver."),
        42 => ("Windows cannot load the device driver because there is a duplicate device already running in the system. (Code 42)", "Restart the computer."),
        43 => ("Windows has stopped this device because it has reported problems. (Code 43)", "Unplug and reconnect the device, update the driver, or check the hardware."),
        44 => ("An application or service has shut down this hardware device. (Code 44)", "Restart the computer."),
        45 => ("Currently, this hardware device is not connected to the computer. (Code 45)", "Reconnect the device. Phantom entries can be removed safely."),
        46 => ("Windows cannot gain access to this hardware device because the operating system is in the process of shutting down. (Code 46)", "Restart the computer."),
        47 => ("Windows cannot use this hardware device because it has been prepared for safe removal. (Code 47)", "Unplug and reconnect the device."),
        48 => ("The software for this device has been blocked from starting because it is known to have problems with Windows. (Code 48)", "Get an updated driver from the vendor."),
        49 => ("Windows cannot start new hardware devices because the system hive is too large. (Code 49)", "Remove unused (hidden) devices."),
        50 => ("Windows cannot apply all of the properties for this device. (Code 50)", "Reinstall the driver."),
        51 => ("This device is currently waiting on another device or set of devices to start. (Code 51)", "Resolve problems on the devices it depends on."),
        52 => ("Windows cannot verify the digital signature for the drivers required for this device. (Code 52)", "Install a signed driver from the vendor."),
        53 => ("This device has been reserved for use by the Windows kernel debugger. (Code 53)", "Disable kernel debugging if not needed."),
        54 => ("This device has failed and is undergoing a reset. (Code 54)", "Wait, then refresh."),
        56 => ("Windows is still setting up the class configuration for this device. (Code 56)", "Wait, then refresh."),
        57 => ("This device is not working properly because the system could not complete its setup. (Code 57)", "Restart the computer."),
        _ => ("The device reports a problem.", "Check the driver and the device's event history."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pci_classes() {
        assert_eq!(pci_class(0x030000), ("Display adapters", "display"));
        assert_eq!(pci_class(0x0c0330).1, "usb");
        assert_eq!(pci_class(0x010802).0, "Storage controllers");
        assert_eq!(pci_class(0x028000).1, "net");
        assert_eq!(pci_class(0xff0000).1, "unknown");
    }

    #[test]
    fn usb_classes() {
        assert_eq!(usb_class(0x03).1, "hid");
        assert_eq!(usb_class(0x08).0, "Disk drives");
        assert_eq!(usb_class(0xe0).1, "bluetooth");
    }

    #[test]
    fn windows_classes() {
        assert_eq!(windows_kind("Display"), "display");
        assert_eq!(windows_kind("HIDClass"), "hid");
        assert_eq!(windows_class_label("Net"), "Network adapters");
        assert_eq!(windows_class_label("Firmware"), "Firmware");
    }

    #[test]
    fn problem_codes() {
        assert!(problem(28).0.contains("Code 28"));
        assert!(problem(22).1.contains("Enable"));
        assert!(problem(9999).0.contains("problem"));
    }
}
