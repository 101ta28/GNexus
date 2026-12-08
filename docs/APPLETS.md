# Writing LCD applets for the G13

G Nexus can show your own applets on the G13 screen, next to the built-in ones
(clock, stopwatch, timer…). An applet is a small **Lua** script (the
[Luau](https://luau.org) dialect): one file, a few dozen lines.

*Résumé en français : une applet est un fichier `.lua` à déposer dans le dossier des
applets (Paramètres › Clavier G13 › Applets Lua › Ouvrir le dossier), puis « Recharger ».
Elle dessine sur l'écran 160 × 43 et réagit à L1–L4. Exemples dans
[`docs/applets`](applets).*

## Install an applet

1. In G Nexus: *Settings › G13 keyboard › Lua applets › OPEN FOLDER*.
   The folder is `%APPDATA%\g13d\config\applets` on Windows and `~/.config/g13d/applets` on Linux.
2. Copy the `.lua` file into it.
3. Press **RELOAD**. The applet appears in the list above: switch it on and place it
   with ▲▼. The round button next to the screen now shows it too.

If the script has an error, the list shows it in red and the G13 screen shows it
when the applet is selected. Fix the file and press RELOAD again.

## A first applet

```lua
local n = 0

return {
  title = "Counter",
  keys = { "+1", "-1", "", "" },        -- labels of L1–L4 (6 letters fit)

  key = function(k, ctx)                 -- L1–L4 pressed: k = 1..4
    if k == 1 then n = n + 1 elseif k == 2 then n = n - 1 end
  end,

  draw = function(lcd, ctx)              -- 4 times a second, while it is on screen
    lcd:header("COUNTER", ctx.profile)
    lcd:center(12, tostring(n), 3)
  end,
}
```

The file runs once when it is loaded and must end with `return { … }`. Local
variables declared at the top (`n` above) keep their value between calls: that is
the applet's state. It starts over when the scripts are reloaded or G Nexus restarts.

## The table you return

| Field | Type | |
|---|---|---|
| `title` | string, or a table by language | Name in the settings and on the banner when the applet is selected. `{ en = "Counter", fr = "Compteur" }`: the interface language is used, else English, else any. |
| `keys` | table of 4 strings, or `function(ctx)` returning one | Labels drawn at the bottom of the screen above L1–L4. `""` leaves a key unlabeled. 6 letters fit; longer labels are cut. With no labels at all, the whole screen is yours. |
| `key` | `function(k, ctx)` | Called when L1–L4 is pressed while the applet is on screen; `k` is 1 to 4. |
| `draw` | `function(lcd, ctx)` | Called 4 times a second while the applet is on screen, on a blank screen. Draw everything each time. |

Every field is optional.

## Drawing: `lcd`

The screen is **160 × 43 pixels**, monochrome; `x` goes right from 0, `y` down from 0.
Text uses a 5 × 7 font: each character takes 6 pixels (`scale` 1), up to 24 at `scale` 4.
The font supports ASCII, accented letters used in French, German, Italian and Spanish,
and Japanese halfwidth katakana (U+FF61–U+FF9F). Other characters are skipped.

| Method | |
|---|---|
| `lcd:text(x, y, s [, scale])` | Text at (x, y), `scale` 1 to 4. |
| `lcd:center(y, s [, scale])` | Text centered horizontally. |
| `lcd:width(s [, scale])` | Width of `s` in pixels, to place things yourself. |
| `lcd:header(left [, right])` | The inverted 9-pixel bar of the built-in applets, with two labels. |
| `lcd:rect(x, y, w, h [, filled])` | Rectangle outline, or filled when `filled` is `true`. |
| `lcd:erase(x, y, w, h)` | Turn a rectangle off. |
| `lcd:invert(x, y, w, h)` | Invert a rectangle (white on black). |
| `lcd:line(x, y, w)` | Horizontal line. |
| `lcd:bar(x, y, w, h, ratio)` | Progress bar filled from the left, `ratio` from 0 to 1. |
| `lcd:pixel(x, y [, on])` | One pixel, on unless `on` is `false`. |
| `lcd:clear()` | Turn everything off. |

Anything drawn outside the screen is simply not shown. When `keys` has labels, they
cover the 9 bottom rows (from `y` = 34).

## What an applet knows: `ctx`

| Field | |
|---|---|
| `ctx.time.hour`, `.min`, `.sec` | Local time. |
| `ctx.time.day`, `.month`, `.year`, `.weekday` | Local date; `weekday` 1 = Monday … 7 = Sunday. |
| `ctx.ms` | Milliseconds since the applet was loaded (for animations and durations). |
| `ctx.frame` | Increases at every drawn frame. |
| `ctx.lang` | Interface language: `"en"`, `"fr"`, `"de"`, `"it"`, `"es"` or `"ja"`. |
| `ctx.profile` | Name of the active G Nexus profile. |
| `ctx.bank` | Active M-key: `"M1"`, `"M2"` or `"M3"`. |
| `ctx.game` | Executable of the game that selected the profile, or `nil`. |
| `ctx.cpu`, `ctx.ram` | Processor and memory load in percent, measured every second (0 at the very first frame). |
| `ctx.mouse_battery`, `ctx.mouse_charging` | Battery of the G502 X PLUS while it is connected, else `nil`. |

## The rules (sandbox)

An applet runs in a sandbox. It **can**: draw on the screen, react to L1–L4, use the
Lua standard library (`string`, `table`, `math` with `math.random`, `os.time`,
`os.date`, `os.clock`, `utf8`, `bit32`…) and `print`, which writes to the G Nexus log.

It **cannot**: read or write files, reach the network, start programs, type keys or
move the mouse, load other code (`require`, `load`), or see the other applets. The
standard library cannot be changed.

To keep the G13 responsive, each call of `draw` or `key` may run for **30 ms** at most,
loading the file for 250 ms, and an applet may use **4 MB** of memory. A script
that breaks a rule, or raises an error, stops: its error is shown, and RELOAD starts
it again. Files over 256 KB are not loaded; at most 32 scripts are.

Even so, only add scripts from sources you trust, and read what they do: they are
short.

## Examples

In [`docs/applets`](applets):

- [`counter.lua`](applets/counter.lua): a counter on L1–L3, with labels that change.
- [`cpu-graph.lua`](applets/cpu-graph.lua): the processor load of the last 40 seconds, drawn bar by bar.
- [`dice.lua`](applets/dice.lua): dice rolls.

Share your applets with a link to the `.lua` file, or open a pull request adding it
to `docs/applets`.
