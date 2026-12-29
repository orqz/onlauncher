<p align="center">
  <img src="assets/banner.gif" width="100%" alt="onlauncher, with a cat sitting on the word and playing">
</p>

<p align="center">
  <img src="https://img.shields.io/badge/platform-linux%20%7C%20windows-ff6a3d?style=flat-square&labelColor=2a0f18&color=ff6a3d" alt="Platforms: Linux and Windows">
  <img src="https://img.shields.io/badge/made%20with-rust-ff6a3d?style=flat-square&labelColor=2a0f18&color=ff6a3d" alt="Made with Rust">
</p>

A controller-first home for your PC games, from the sofa or the desk.

<p align="center">
  <img src="assets/app.gif" width="720" alt="The home screen, all games, the page of a game and deals, with made-up games">
</p>

## Features

- Games from your launchers, your own programs and ROMs in one library
- Game pages with your hours, ratings, achievements, screenshots and trailers
- Deals from official stores and key sites, free games and a wishlist
- Shelves, collections, filters, and a picker for when you can't decide
- A menu over the game to close it, record it or type in Discord
- Controller, keyboard or mouse
- Six languages. All but the English still need a check by native speakers

## Where it works

onlauncher is at an early stage. The [releases](https://github.com/orqz/onlauncher/releases) have a download for Windows.

- **Linux:** this is where it is made and used, on one PC with Hyprland and an NVIDIA card. It finds games from Steam, Heroic, Lutris, itch, Prism Launcher and Sober, and games installed as packages or from Flathub. Other desktops have not been tried. The menu over a game needs a Wayland desktop with layer shell, which GNOME does not have.
- **Windows:** new. It was tried on Windows 11 in a virtual machine, without a controller or a real graphics card. It finds games from Steam, Epic, GOG and others. The numbers over a game and the menu over a game are not there yet. The program is not signed, so Windows warns about it.
- **macOS:** the code has parts for it, but it has never been built or started there. Expect it not to work yet.

## Build it

On Windows you need [Rust](https://rustup.rs) and the C++ build tools that its installer offers. On Linux you need Rust, a C compiler, `pkg-config`, and the development packages of ALSA, udev, Wayland and xkbcommon. On Ubuntu and Debian:

```sh
sudo apt install build-essential pkg-config libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev
```

Then, in the folder of onlauncher:

```sh
cargo run --release
```

The first build takes a while. onlauncher opens full screen. Press F11 for a window, or start it with `cargo run --release -- --windowed`.

With [ffmpeg](https://ffmpeg.org) installed, trailers play inside the app. Without it they open in the browser.

## Controls

| | Controller | Keyboard |
|---|---|---|
| Move | D-pad or left stick | Arrow keys |
| Choose, go back | A, B | Enter, Esc |
| Play, options of the game | Menu, hold Menu | Space, O |
| Filter, quick menu | View, hold View | V, M |
| Next shelf, favourite | X, Y | X, F |
| Previous and next screen | LB, RB | Q, E |

Settings shows all of them, and there you can give the buttons other jobs.

## Keys you can add

It works without any key. Free keys of your own add more, in Settings:

- [IGDB](https://dev.twitch.tv/console): how long a game takes
- [IsThereAnyDeal](https://isthereanydeal.com/apps/my/): more stores in your own currency, bundles and the lowest price ever
- [GG.deals](https://gg.deals/api/): the lowest price on key sites
- [Steam](https://steamcommunity.com/dev/apikey): which friends are online and what they play

## Good to know

- Settings and downloaded pictures are in `~/.onlauncher`.
- What leaves your computer: game titles and Steam app ids, what you search for in Deals, your country for prices, your Steam id if you use it, what you play if the Discord status is on, and each key you add, which goes to its own service alone.
- Key sites are resellers, not the makers of a game. Their prices stand in a group of their own, and one switch hides them. onlauncher earns nothing from any link.
- onlauncher does not include or link to games, BIOS files, firmware or keys. Use copies from your own consoles.
- It is not made by or connected to any of the stores or services it names.
- The games, shops and prices in the pictures are made up.
