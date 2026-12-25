# Shelf design

The logo is two cream books and a red dot on a cream shelf, on a dark tile. It looks the same in both themes, and its red is used nowhere else, because red in the app means something failed. The drawing is [`assets/shelf.svg`](assets/shelf.svg); `shelf.ico` has separate versions for 16, 24 and 32px, so redraw those too if it changes.

The colours live in [`src/ui/theme.rs`](src/ui/theme.rs); this file says what each one is for.

## Colour

| Token | Light | Dark | Use |
|---|---|---|---|
| `BG_PAGE` | `#F3F5F3` | `#0D100F` | Window background, sidebar, bottom bar |
| `BG_CANVAS` | `#FFFFFF` | `#1A1F1D` | Cards, dialogs, menus, inputs |
| `BG_SURFACE_SOFT` | `#EEF1EE` | `#232A27` | Hover, tracks, quiet panels |
| `BG_SURFACE_STRONG` | `#E2E7E3` | `#303834` | Pressed, stronger hover |
| `BG_SELECTED` | `#FFFFFF` | `#3A443F` | Current page, selected segment |
| `TEXT_INK` | `#161A18` | `#F2F5F3` | Names, titles |
| `TEXT_BODY` | `#38403B` | `#D0D7D3` | Descriptions |
| `TEXT_MUTED` | `#5D6660` | `#9CA6A0` | Secondary details |
| `PRIMARY` | `#157A49` | `#45C98A` | Install, focus ring, current page icon |
| `UPDATE` | `#8F5600` | `#F5B642` | Text and icons about updates, unverified notice |
| `UPDATE_FILL` | `#F2A922` | `#F2A922` | Update buttons and count badges |
| `SEMANTIC_NEGATIVE` | `#C13515` | `#F26D5B` | Errors and removal only |

Rules:

- Green means go, amber means an update is waiting, red means something failed or will be removed. Never swap them.
- In dark mode a surface gets lighter as it gets closer to you: page, card, selected.
- Muted text, green, amber and red all reach at least 4.5:1 on the page, on cards and on soft fills. A test checks this.
- An app's own accent colour appears only on its icon and on the featured shelf. Text on it turns black or white, whichever reads better.

## Type

Geist for everything, Geist Mono for versions, sizes, counts and shortcuts.

| Size | Weight | Use |
|---|---|---|
| 30 | Bold | Featured app name, app page title |
| 18–20 | Semibold | Section and dialog titles |
| 14–15 | Medium or semibold | App names, buttons, body |
| 13 | Regular | Secondary details |
| 12 | Regular | Versions, badges, bottom bar |

## Shape and depth

- Corners: 8 for controls, 14 for cards and the featured shelf, 20 for dialogs. Full circles only for count badges and switches.
- Every surface has a 1px border. Shadows appear on hover, on menus and on dialogs.

## Home screen

- Sidebar: 212px wide, 64px icons only when the window is under 900px. Categories move above the list when that happens.
- Search is always visible in the top bar and takes the space the other buttons leave.
- The featured shelf shows the newest release. It hides in searches and filters, and in windows shorter than 600px.
- Waiting updates get their own strip above the list.
- Cards stay about 270px to 420px wide; `grid_columns` in [`src/ui/home.rs`](src/ui/home.rs) decides how many fit.

## App page

- Opening an app replaces the list; the sidebar, search and bottom bar stay. Escape, Alt+Left, the mouse back button or typing a search leaves it.
- Order: name and actions, progress while a job runs, screenshots, then the README next to the facts. Under 800px of space the facts move above the README.
- Screenshots come from images in the README that GitHub hosts. Badges, logos and very small images are skipped. No screenshots means no empty frame.

## Finding and following things

- Ctrl+K opens the command menu for any app or action. Ctrl+F goes to the search box.
- The command menu starts with opening an installed app, so pressing Enter by accident never installs or updates anything.
- Ctrl+J opens Downloads: running jobs first, then what finished since Shelf opened. A red dot means something failed while the panel was closed.

## Motion

- Every animation takes its timing from [`src/ui/motion.rs`](src/ui/motion.rs). Never call `Animation::new` elsewhere, or it will ignore the Motion setting.
- Motion follows the system unless Settings says Full or Reduced. Reduced jumps straight to the end state.
- The command menu only fades, and quickly, because it is opened often.

## Words

- Say only what Shelf has checked. "Up to date" needs a successful check for every installed app.
- An empty screen says why it is empty and has one button that leads out.
- If a download has no checksum, say it is not verified.
- Offer Cancel only while something can still be cancelled.
