# Official marketplace themes

Themes by Domin Studio, published through the
[EmberSync Marketplace](https://github.com/Domin-Studio/EmberSync-Marketplace). Each folder is a
complete theme you can also copy as a starting point.

| Theme | Mode | Look |
|---|---|---|
| Sunset Ember | dark | Warm charcoal with orange, coral and gold |
| Deep Ocean | dark | Navy with cyan and turquoise |
| Forest Night | dark | Pine greens with leaf and moss accents |
| Royal Velvet | dark | Plum and violet trimmed with gold |
| Graphite | dark | Neutral greys, one blue accent, no gradients |
| Terminal | dark | Phosphor green on black, square corners, monospaced numbers |
| Sakura | light | Cherry-blossom pink and lilac |
| Arctic | light | Ice white and glacier blue |

Built into the app (in [`/themes`](..)): Ember Dark, Ember Light, Cyberpunk, Midnight, Minimal,
RGB Neon, and two accessibility themes, **High Contrast** and **Colour-Blind Friendly**
(Okabe–Ito blue/orange instead of red/green).

All themes pass the contrast checks (text ≥ 4.5:1, secondary text and buttons ≥ 3:1). A unit test
validates and packages every theme in this folder.

```sh
ember-dev validate themes/official/sakura/ember-theme.json
ember-dev pack themes/official/sakura -o sakura.embertheme
```
