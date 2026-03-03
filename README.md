# tap-server

Server component of Atlas Tap. Runs on your desktop and listens for commands from the Atlas Tap mobile app, injecting keypresses into the focused application.

## Overview

Atlas Tap is a phone-as-remote system built for desktop media control. This is the server side — a [Tauri](https://tauri.app/) application with a Rust backend for keypress injection and a React frontend for the local control interface.

When running, the server generates a QR code containing the machine's IP and a session token. Scanning that QR code from the mobile app pairs the phone to the server for the duration of the session.

## Stack

- **Tauri** — desktop application framework
- **Rust** — backend logic and keypress injection
- **Tokio** — async runtime
- **React** — local UI

## How It Works

1. Launch the server on your desktop
2. A QR code is displayed containing the local IP and a session token
3. Scan from the Atlas Tap mobile app to pair
4. Button presses on the phone are sent to the server, which injects the corresponding keypress into the focused window

## Presets

Presets define mappings between UI buttons and keybinds for specific applications. Each preset targets a particular media player and maps common actions — captions, skip intro, playback control — to the appropriate keys. New presets can be added without modifying core logic.

## Security

The session token encoded in the QR code is the primary access control mechanism. The server binds to the local network only. This is a personal tool, not a networked service, and the security model reflects that.

## Related

- [atlas-tap-app](https://github.com/theatlasprojects/tap-app) — the React Native mobile client