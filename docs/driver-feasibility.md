# GoXLR driver feasibility — research notes (2026-12-03)

## Status of the device
- TC-Helicon (part of Music Tribe) has discontinued the GoXLR / GoXLR Mini. Driver and app updates have stopped.
- The official driver installer is no longer hosted by TC-Helicon. The community mirrors the last driver, **v5.57**:
  `https://utility.frostycoolslug.com/update-site/drivers/TC-Helicon_GoXLR_Driver_5.57.zip`
- Firmware files are also rehosted by the community because the official update server is unreliable.

## Existing open-source work (build on this, don't start from zero)
**GoXLR Utility**: https://github.com/GoXLR-on-Linux/goxlr-utility (MIT licence, Rust, latest release v1.2.4)
- A full replacement for the official *control app* on Windows, Linux and macOS: mixer, routing, effects, lighting, profiles, firmware updates.
- It is **not** a driver. It runs on top of whichever USB backend is available.

USB IDs (from `50-goxlr.rules`):

| Device | VID | PID |
|---|---|---|
| GoXLR (full) | `0x1220` | `0x8FE0` |
| GoXLR Mini | `0x1220` | `0x8FE4` |

### How the utility reaches the hardware
| OS | Backend | Code |
|---|---|---|
| Linux / macOS | libusb (`rusb`): vendor control transfers on interface 0 | `usb/src/device/libusb/device.rs` |
| Windows | Loads the TC-Helicon **Thesycon TUSBAudio** API DLL and calls `TUSBAUDIO_ClassVendorRequestOut/In`, `TUSBAUDIO_RegisterDeviceNotification`, etc. | `usb/src/device/tusb/tusbaudio.rs` |

Default DLL path:
`C:/Program Files/TC-HELICON/GoXLR_Audio_Driver/W10_x64/goxlr_audioapi_x64.dll`

The control protocol is small and already reverse-engineered:
- Reset/init: `write_control(req=1)` and `read_control(req=0, len=24)`
- Commands: `write_control(req=2, payload)` then `read_control(req=3, len=1040)`

On Linux, the audio path is handled by the kernel's generic `snd-usb-audio` (USB Audio Class 2). This shows the device's audio streaming is close enough to the UAC2 standard to work without a vendor driver.

## What a "new driver" actually means on Windows
The official Windows driver is a licensed, signed build of Thesycon's commercial TUSBAudio driver. It does two jobs:
1. **Audio streaming** (the multi-channel WDM/ASIO devices: System, Game, Chat, Music, Sample, and so on).
2. **Control channel** (vendor requests used by the app and the utility).

There are three realistic paths:

### Path A: Keep the existing driver alive (lowest effort, works today)
- Archive and checksum driver v5.57 and the firmware. Script a silent install.
- Ship the GoXLR Utility as the control app.
- Risk: future Windows versions could block the old signed driver (for example through driver-signing or HVCI/memory-integrity policy changes). Today it still installs on Windows 10 and 11.

### Path B: Inbox Windows audio driver + WinUSB control (medium effort, most promising)
- Windows 10 1703 and later include `usbaudio2.sys`, Microsoft's own UAC2 class driver. Linux proves the GoXLR streams over standard UAC2, so the inbox driver may be able to bind to the audio interfaces.
- The control interface could be bound to **WinUSB**, with an INF or by using the composite device's other interface. A WinUSB backend in the utility would then reuse the existing **libusb** code path. `rusb`/libusb already supports WinUSB on Windows.
- Work needed:
  1. Capture the full USB descriptors (`lsusb -v` on Linux, or USBView on Windows) and check whether the audio function is UAC2-compliant enough for `usbaudio2.sys`. Linux needed a quirk, so check for one.
  2. Write a signed or test-signed INF that binds the audio function to `usbaudio2.sys` and the control interface to WinUSB.
  3. Add a WinUSB/libusb backend option to the Windows build of the utility. Most of this already exists for Linux.
- Limitations: the inbox driver has no ASIO support, has a fixed channel naming, and may have higher latency than TUSBAudio. Distributing a custom INF needs driver signing, either through Microsoft attestation signing (which requires an EV certificate) or test-signing mode for users.

### Path C: Write a full custom kernel audio driver (high effort, not recommended)
- A from-scratch WDM/AVStream or ACX audio driver plus a signing pipeline. It would take months of kernel work. Path B gives most of the benefit.

## Recommendation
1. Start with **Path A** immediately to preserve the driver and firmware and document the install process.
2. Prototype **Path B**: descriptor capture, an INF that binds `usbaudio2.sys` and WinUSB, and a WinUSB backend in a fork of the GoXLR Utility.
3. Contribute upstream to GoXLR-on-Linux where possible rather than forking permanently.

## Legal / licensing notes
- The GoXLR Utility is MIT-licensed, so it can be forked and extended freely with attribution.
- The TC-Helicon/Thesycon driver binaries are proprietary. Mirroring them in this repo is a licensing grey area, so link to them instead of redistributing them.
- Firmware binaries are also proprietary. The same caution applies.
