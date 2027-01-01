# Application artwork

`apps/` contains the first-party PNG icons embedded by `jiuxiao-ui` when an
installed desktop entry asks for these application identities:

| File | Application | Used for |
|---|---|---|
| `org.jiuxiao.launchpad.png` | Launchpad | First button in the centered taskbar group |
| `org.jiuxiao.taskview.png` | Task View | Second button after Launchpad |
| `org.jiuxiao.files.png` | File Manager | Pinned app button and `Icon=org.jiuxiao.files` desktop entry |
| `org.jiuxiao.browser.png` | Browser | Browser app button and desktop entry |

The artwork was extracted from the icons supplied by the project owner in the
visual reference material, for use as this project's own application artwork.
The crops preserve the outer tile rim and remove detached corner fragments,
then are stored as 256 x 256 RGBA PNGs. They are not sourced from Huawei
proprietary source code or branding assets.

The supplied references carry no separate license grant. See the "Design
reference images" and "First-party application artwork" sections of
[`../../THIRD_PARTY.md`](../../THIRD_PARTY.md): replace these images if the
project owner does not have redistribution rights for them.

The launcher ring and avatar are drawn in code, not copied from these files.
Every other system/navigation symbol is an official glyph from the embedded
`HMSymbolVF.ttf` font.

`places/` holds the empty and full Trash icons supplied by the project owner,
cropped to the white tile without its grey rim, embedded by the compositor.
