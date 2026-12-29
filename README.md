# bwliss-wallpaper

native Wayland wallpaper daemon with GPU WGSL transitions for Bwliss and KitWM, licensed under MIT.

## Features

- `zwlr_layer_shell_v1` `Layer::Background` multi-output daemon rendered with `wgpu` on Vulkan
- 30 transitions covering all `awww` effects, all 14 `nandoroid` transitions (including Material 3 Expressive shapes via `libglint`), and 7 extras
- Checkbox pool semantics: selecting one forces it, selecting two or more picks randomly without repeating the previous effect
- Shared WGSL shader reused by `bwliss-shell` during the post-loading reveal animation from black
- Video wallpaper first-frame extraction via `ffmpeg` and automatic output restoration

## Usage

```sh
bwliss-wallpaper daemon [--restore <path>]
bwliss-wallpaper img <path> [--transition <id|csv|random>] [--duration <secs>] [--angle <deg>] [--origin <x,y|center>] [--from-black]
bwliss-wallpaper query [--json]
bwliss-wallpaper transitions
bwliss-wallpaper clear [--color <#rrggbb>]
bwliss-wallpaper stop
```

## License

MIT — see [LICENSE](LICENSE).
