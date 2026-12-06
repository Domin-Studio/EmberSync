# Theme development

The full guide — every field, the contrast rules, packaging, publishing and submitting — lives with
the marketplace repository:
**[EmberSync-Marketplace/themes/README.md](https://github.com/Domin-Studio/EmberSync-Marketplace/blob/main/themes/README.md)**.

Fastest route: *Marketplace → Developer → Theme editor* in EmberSync (live preview, validation as you
edit, export to `.embertheme`).

Reference examples: the eight built-in themes in [`/themes`](../../themes) (including High Contrast and Colour-Blind Friendly) and the eight official marketplace themes in the [EmberSync-Marketplace repository](https://github.com/Domin-Studio/EmberSync-Marketplace/tree/main/themes/official). Package a theme folder with `ember-dev pack <dir>`.

Validate a file from the command line:

```powershell
ember-dev validate my-theme.json        # or my-theme.embertheme
```
