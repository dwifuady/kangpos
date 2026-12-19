# Icon assets

Both files come from `AppIcon.svg` (1024 px, the source of truth), designed as a
direct sibling of Larik SQL Studio's icon.

| File | Frames | Consumer |
| --- | --- | --- |
| `app_icon.png` | 88×88 | `studio.rs` `APP_ICON_PNG` — title-bar & settings mark |
| `AppIcon.ico` | 16, 24, 32, 48, 256 | `build.rs` resource ID 1 for `kangpos.exe` |

## Regenerate

Render each frame at its own size so the 16 px frame stays sharp:

```powershell
$svg = 'crates/kangpos-ui/assets/AppIcon.svg'
$dir = 'crates/kangpos-ui/assets'

magick -background none $svg -depth 8 -resize 88x88 `
       -define png:exclude-chunks=date,time PNG32:"$dir/app_icon.png"

foreach ($s in 16,24,32,48,256) {
  magick -background none $svg -depth 8 -resize "${s}x${s}" `
         -define png:exclude-chunks=date,time PNG32:"$dir/_frame-$s.png"
}
python "$dir/pack_ico.py"
Remove-Item "$dir/_frame-*.png"
```

## Palette

Warm coral-orange ramp, matched in perceptual lightness to Larik's emerald tile so
the `#F7F7FB` glyph holds identical contrast:

| Stop | Coral-Orange |
| --- | --- |
| 0 % | `#F06D32` |
| 55 % | `#DF571C` |
| 100 % | `#B83E0E` |
| glyph / pills | `#F7F7FB` (100% plane; 92 / 62 / 36% pills) |
