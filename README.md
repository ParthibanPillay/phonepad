# PhonePad

Use an Android phone as a game controller for your computer, over your local network.

- `desktop/`: the PC app (Tauri). Shows a QR code.
- `mobile/`: the Android app (Tauri). Scans it and becomes the controller.
- `core/`: network server and virtual gamepad.

## What each system gets

| Computer | The phone appears as | Game rumble |
|----------|----------------------|-------------|
| Linux    | Xbox 360 gamepad     | yes |
| Windows  | Xbox 360 gamepad     | yes |
| macOS    | keyboard keys (Apple does not allow a virtual gamepad without its approval) | no |

## Setup

**Linux.** The `.deb` and `.rpm` packages install the permission rule; reconnect or reboot once afterwards.
With the AppImage or a source build, if the app reports it cannot create a gamepad:

    sudo cp packaging/70-phonepad.rules /etc/udev/rules.d/
    sudo udevadm control --reload && sudo udevadm trigger

If a firewall is on, allow the port: `sudo ufw allow 8000/tcp`.

**Windows.** Install the [ViGEmBus driver](https://github.com/nefarius/ViGEmBus/releases) once, and allow PhonePad through the firewall when asked.
ViGEmBus is no longer maintained by its author.

**macOS.** Allow PhonePad under System Settings, Privacy & Security, Accessibility. The key mapping is shown in the app.
The build is not notarised, so the first launch needs right-click, Open.

## Bluetooth

Turn on Bluetooth tethering on the phone, pair and connect the computer to it, then pick that network in the PC app.
Expect more delay than on 5 GHz Wi-Fi.

## Security

The QR code carries a random key, new each time the PC app starts. Traffic is not encrypted: use networks you trust.

## Development

    cargo test                                   # unit tests
    cargo test -p phonepad-core -- --ignored     # real gamepad test, Linux
    cd desktop && npx @tauri-apps/cli@2 dev      # run the PC app

Android needs the SDK and NDK:

    cd mobile
    npx @tauri-apps/cli@2 android init
    ./android/setup.sh
    npx @tauri-apps/cli@2 android dev

## Releasing

Push a `v*` tag, or run the `release` workflow by hand; installers and the APK are attached to the run.
For a signed APK set the repository secrets `ANDROID_KEYSTORE_BASE64` and `ANDROID_KEYSTORE_PASSWORD`.
Desktop installers are unsigned; code signing needs your own certificates.

Change the `identifier` in both `tauri.conf.json` files to a name you own before publishing
(and the package path in `mobile/android/`). PhonePad is not affiliated with Sony or Microsoft.
